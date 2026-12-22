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
    pub order: Vec<String>,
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
    Overflow(String),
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
            GridError::Overflow(id) => write!(f, "widget {id} overflows the grid"),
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
    for widget in &ordered {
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
        order: ordered.iter().map(|w| w.id.clone()).collect(),
    };
    validate(&layout.placed, cols)?;
    Ok(layout)
}

pub fn remap_layout(widgets: &[Widget], cols: u32, max_rows: u32) -> Result<Layout, GridError> {
    let layout = compact_layout(widgets, cols, max_rows)?;
    if let Some(id) = layout.overflow.first() {
        return Err(GridError::Overflow(id.clone()));
    }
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
    let ids: BTreeSet<&str> = layout
        .placed
        .iter()
        .map(|p| p.id.as_str())
        .chain(layout.overflow.iter().map(String::as_str))
        .collect();
    let total = layout.placed.len() + layout.overflow.len();
    if layout.order.len() == total
        && total == ids.len()
        && layout.order.iter().map(String::as_str).collect::<BTreeSet<_>>() == ids
    {
        return layout.order.clone();
    }
    let mut order: Vec<String> = layout.placed.iter().map(|p| p.id.clone()).collect();
    order.extend(layout.overflow.iter().cloned());
    order
}

pub fn keyboard_reachable(layout: &Layout, id: &str) -> bool {
    layout.placed.iter().any(|p| p.id == id) || layout.overflow.iter().any(|o| o == id)
}

fn tile_styles(layout: &Layout) -> Vec<(String, String)> {
    keyboard_order(layout)
        .into_iter()
        .map(|id| {
            let style = if let Some(placed) = layout.placed.iter().find(|p| p.id == id) {
                format!(
                    "grid-column:{} / span {};grid-row:{} / span {};min-width:0;overflow:hidden;",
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
                format!("grid-column:1 / -1;grid-row:{row};min-width:0;overflow:hidden;")
            };
            (id, style)
        })
        .collect()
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
            let tiles = tile_styles(&layout);
            let last = tiles.len().saturating_sub(1);
            rsx! {
                div {
                div {
                    class: "workspace-grid",
                    style: format!(
                        "display:grid;grid-template-columns:repeat({cols},minmax(0,1fr));gap:0.75rem;min-width:0;max-width:100%;"
                    ),
                    for (position, tile) in tiles.iter().enumerate() {
                        {
                            let wid = tile.0.clone();
                            let style = tile.1.clone();
                            let early_id = wid.clone();
                            let late_id = wid.clone();
                            let label = format!("Move {wid} earlier");
                            let earlier = on_move.clone();
                            let later_label = format!("Move {wid} later");
                            let later = on_move.clone();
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
    fn desktop_reorder_then_narrow_placement_has_no_overlap_or_overflow() {
        let mut widgets = vec![
            widget("a", 3, 1, 0),
            widget("b", 2, 1, 1),
            widget("c", 1, 1, 2),
            widget("d", 3, 1, 3),
        ];
        let wide_before = compact_layout(&widgets, WIDE_COLS, 1).unwrap();
        assert!(wide_before.overflow.is_empty());
        assert_eq!(
            (placed_at(&wide_before, "d").col, placed_at(&wide_before, "d").row),
            (6, 0)
        );
        move_widget(&mut widgets, "d", MoveDir::Earlier).unwrap();
        assert_eq!(sorted_ids(&widgets), vec!["a", "b", "d", "c"]);
        let wide_after = compact_layout(&widgets, WIDE_COLS, 1).unwrap();
        assert!(wide_after.overflow.is_empty());
        assert_eq!(validate(&wide_after.placed, WIDE_COLS), Ok(()));
        assert_eq!(
            (placed_at(&wide_after, "d").col, placed_at(&wide_after, "d").row),
            (5, 0)
        );
        assert_eq!(
            (placed_at(&wide_after, "c").col, placed_at(&wide_after, "c").row),
            (8, 0)
        );
        let cols = columns_for_width(360);
        assert_eq!(cols, COMPACT_COLS);
        let narrow = remap_layout(&widgets, cols, 0).unwrap();
        assert!(narrow.overflow.is_empty());
        assert_eq!(validate(&narrow.placed, cols), Ok(()));
        assert_eq!(narrow.rows, 3);
        assert_eq!(
            (placed_at(&narrow, "a").col, placed_at(&narrow, "a").row),
            (0, 0)
        );
        assert_eq!(
            (placed_at(&narrow, "b").col, placed_at(&narrow, "b").row),
            (0, 1)
        );
        assert_eq!(
            (
                placed_at(&narrow, "d").col,
                placed_at(&narrow, "d").row,
                placed_at(&narrow, "d").col_span
            ),
            (0, 2, 3)
        );
        assert_eq!(
            (placed_at(&narrow, "c").col, placed_at(&narrow, "c").row),
            (3, 0)
        );
        for p in &narrow.placed {
            assert!((p.col as u64) + (p.col_span as u64) <= cols as u64);
        }
        assert_eq!(keyboard_order(&narrow), keyboard_order(&wide_after));
        assert_eq!(
            keyboard_order(&narrow),
            vec![
                "a".to_string(),
                "b".to_string(),
                "d".to_string(),
                "c".to_string()
            ]
        );
        for w in &widgets {
            assert!(keyboard_reachable(&narrow, &w.id));
        }
        assert_eq!(
            widgets.iter().map(|w| w.col_span).collect::<Vec<_>>(),
            vec![3, 2, 1, 3]
        );
        let denied = compact_layout(&widgets, cols, 2).unwrap();
        assert_eq!(denied.overflow, vec!["d".to_string()]);
        assert_eq!(validate(&denied.placed, cols), Ok(()));
        assert_eq!(
            (placed_at(&denied, "c").col, placed_at(&denied, "c").row),
            (3, 0)
        );
        assert_eq!(
            remap_layout(&widgets, cols, 2),
            Err(GridError::Overflow("d".to_string()))
        );
    }

    #[test]
    fn keyboard_order_keeps_suffix_overflow_reachable() {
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
    fn keyboard_order_preserves_logical_order() {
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
    fn narrow_breakpoint_collapse_keeps_stable_tab_order() {
        let cols = columns_for_width(360);
        assert_eq!(cols, COMPACT_COLS);
        let widgets = vec![
            widget("a", 2, 1, 0),
            widget("b", 3, 1, 1),
            widget("c", 1, 1, 2),
        ];
        let narrow = compact_layout(&widgets, cols, 0).unwrap();
        assert_eq!(
            (placed_at(&narrow, "a").col, placed_at(&narrow, "a").row),
            (0, 0)
        );
        assert_eq!(
            (placed_at(&narrow, "b").col, placed_at(&narrow, "b").row),
            (0, 1)
        );
        assert_eq!(
            (placed_at(&narrow, "c").col, placed_at(&narrow, "c").row),
            (2, 0)
        );
        assert_eq!(validate(&narrow.placed, cols), Ok(()));
        assert!(narrow.overflow.is_empty());
        for p in &narrow.placed {
            assert!((p.col as u64) + (p.col_span as u64) <= cols as u64);
        }
        assert_eq!(
            keyboard_order(&narrow),
            vec!["a".to_string(), "b".to_string(), "c".to_string()]
        );
        let wide = compact_layout(&widgets, WIDE_COLS, 0).unwrap();
        assert_eq!(keyboard_order(&wide), keyboard_order(&narrow));
        for w in &widgets {
            assert!(keyboard_reachable(&narrow, &w.id));
        }
    }

    #[test]
    fn narrowing_keeps_keyboard_order_when_middle_widget_overflows() {
        let widgets = vec![
            widget("a", 3, 1, 0),
            widget("b", 2, 1, 1),
            widget("c", 1, 1, 2),
        ];
        let wide = compact_layout(&widgets, WIDE_COLS, 1).unwrap();
        assert!(wide.overflow.is_empty());
        assert_eq!(validate(&wide.placed, WIDE_COLS), Ok(()));
        let cols = columns_for_width(360);
        let narrow = compact_layout(&widgets, cols, 1).unwrap();
        assert_eq!(narrow.overflow, vec!["b".to_string()]);
        assert_eq!(validate(&narrow.placed, cols), Ok(()));
        assert_eq!(
            (placed_at(&narrow, "a").col, placed_at(&narrow, "a").row),
            (0, 0)
        );
        assert_eq!(
            (placed_at(&narrow, "c").col, placed_at(&narrow, "c").row),
            (3, 0)
        );
        assert!(keyboard_reachable(&narrow, "b"));
        assert_eq!(
            keyboard_order(&wide),
            vec!["a".to_string(), "b".to_string(), "c".to_string()]
        );
        assert_eq!(keyboard_order(&narrow), keyboard_order(&wide));
    }

    #[test]
    fn keyboard_order_falls_back_when_stored_order_has_wrong_ids() {
        let placed = |id: &str, col: u32| Placed {
            id: id.into(),
            col,
            row: 0,
            col_span: 1,
            row_span: 1,
        };
        let mut layout = Layout {
            placed: vec![placed("a", 0), placed("c", 1)],
            overflow: vec!["b".to_string()],
            cols: COMPACT_COLS,
            rows: 1,
            order: vec!["a".to_string(), "a".to_string(), "c".to_string()],
        };
        assert_eq!(validate(&layout.placed, COMPACT_COLS), Ok(()));
        assert!(keyboard_reachable(&layout, "b"));
        assert_eq!(
            keyboard_order(&layout),
            vec!["a".to_string(), "c".to_string(), "b".to_string()]
        );
        layout.order = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(
            keyboard_order(&layout),
            vec!["a".to_string(), "b".to_string(), "c".to_string()]
        );
    }

    #[test]
    fn narrow_compaction_after_revoked_tile_removal_keeps_survivor_order() {
        let wide_widgets = vec![
            widget("a", 3, 1, 0),
            widget("revoked", 2, 1, 1),
            widget("c", 1, 1, 2),
            widget("d", 2, 1, 3),
        ];
        let wide = compact_layout(&wide_widgets, WIDE_COLS, 0).unwrap();
        assert!(wide.overflow.is_empty());
        assert_eq!(validate(&wide.placed, WIDE_COLS), Ok(()));
        let mut survivors: Vec<Widget> = wide_widgets
            .iter()
            .filter(|widget| widget.id != "revoked")
            .cloned()
            .collect();
        survivors.reverse();
        let cols = columns_for_width(360);
        assert_eq!(cols, COMPACT_COLS);
        let narrow = compact_layout(&survivors, cols, 0).unwrap();
        assert!(narrow.overflow.is_empty());
        assert_eq!(validate(&narrow.placed, cols), Ok(()));
        assert_eq!(
            (placed_at(&narrow, "a").col, placed_at(&narrow, "a").row),
            (0, 0)
        );
        assert_eq!(
            (placed_at(&narrow, "c").col, placed_at(&narrow, "c").row),
            (3, 0)
        );
        assert_eq!(
            (
                placed_at(&narrow, "d").col,
                placed_at(&narrow, "d").row,
                placed_at(&narrow, "d").col_span
            ),
            (0, 1, 2)
        );
        assert_eq!(
            keyboard_order(&narrow),
            keyboard_order(&wide)
                .iter()
                .filter(|id| id.as_str() != "revoked")
                .cloned()
                .collect::<Vec<_>>()
        );
        assert_eq!(
            keyboard_order(&narrow),
            vec![
                "a".to_string(),
                "c".to_string(),
                "d".to_string()
            ]
        );
        assert!(!keyboard_reachable(&narrow, "revoked"));
        for widget in &survivors {
            assert!(keyboard_reachable(&narrow, &widget.id));
        }
        assert_eq!(
            survivors.iter().map(|widget| widget.order).collect::<Vec<_>>(),
            vec![3, 2, 0]
        );
        assert_eq!(
            survivors
                .iter()
                .map(|widget| widget.col_span)
                .collect::<Vec<_>>(),
            vec![2, 1, 3]
        );
        move_widget(&mut survivors, "d", MoveDir::Earlier).unwrap();
        let moved = compact_layout(&survivors, cols, 0).unwrap();
        assert!(moved.overflow.is_empty());
        assert_eq!(validate(&moved.placed, cols), Ok(()));
        assert_eq!(
            (placed_at(&moved, "d").col, placed_at(&moved, "d").row),
            (0, 1)
        );
        assert_eq!(
            (placed_at(&moved, "c").col, placed_at(&moved, "c").row),
            (3, 0)
        );
        assert_eq!(
            keyboard_order(&moved),
            vec![
                "a".to_string(),
                "d".to_string(),
                "c".to_string()
            ]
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
                rows: 0,
                order: vec![]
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

    #[test]
    fn move_widget_rejects_invalid_spans_without_mutating() {
        let mut zero_col = vec![widget("a", 1, 1, 10), widget("b", 0, 1, 20)];
        assert_eq!(
            move_widget(&mut zero_col, "b", MoveDir::Earlier),
            Err(GridError::ZeroSpan("b".to_string()))
        );
        assert_eq!(
            zero_col.iter().map(|w| w.order).collect::<Vec<_>>(),
            vec![10, 20]
        );
        let mut zero_row = vec![widget("a", 1, 0, 0), widget("b", 1, 1, 1)];
        assert_eq!(
            move_widget(&mut zero_row, "b", MoveDir::Earlier),
            Err(GridError::ZeroSpan("a".to_string()))
        );
        let mut huge_col = vec![widget("a", MAX_SPAN + 1, 1, 0), widget("b", 1, 1, 1)];
        assert_eq!(
            move_widget(&mut huge_col, "b", MoveDir::Earlier),
            Err(GridError::SpanTooLarge("a".to_string()))
        );
        assert_eq!(
            huge_col.iter().map(|w| w.order).collect::<Vec<_>>(),
            vec![0, 1]
        );
        let mut huge_row = vec![widget("a", 1, u32::MAX, 0), widget("b", 1, 1, 1)];
        assert_eq!(
            move_widget(&mut huge_row, "b", MoveDir::Earlier),
            Err(GridError::SpanTooLarge("a".to_string()))
        );
        let mut hidden = vec![widget("hero", MAX_SPAN, MAX_SPAN, 0), widget("a", 1, 1, 1)];
        move_widget(&mut hidden, "hero", MoveDir::Later).unwrap();
        assert_eq!(sorted_ids(&hidden), vec!["a".to_string(), "hero".to_string()]);
    }

    #[test]
    fn narrowing_to_compact_clamps_extreme_spans_without_collision() {
        let widgets = vec![
            widget("hero", WIDE_COLS, 2, 0),
            widget("banner", MAX_SPAN, MAX_SPAN, 1),
            widget("side", 6, 1, 2),
            widget("tiny", 1, 1, 3),
        ];
        let layout = compact_layout(&widgets, COMPACT_COLS, 0).unwrap();
        assert!(layout.overflow.is_empty());
        assert_eq!(validate(&layout.placed, COMPACT_COLS), Ok(()));
        assert_eq!(
            (
                placed_at(&layout, "hero").col,
                placed_at(&layout, "hero").row,
                placed_at(&layout, "hero").col_span
            ),
            (0, 0, COMPACT_COLS)
        );
        assert_eq!(
            (
                placed_at(&layout, "banner").col,
                placed_at(&layout, "banner").row,
                placed_at(&layout, "banner").col_span,
                placed_at(&layout, "banner").row_span
            ),
            (0, 2, COMPACT_COLS, MAX_SPAN)
        );
        assert_eq!(
            (
                placed_at(&layout, "side").col,
                placed_at(&layout, "side").row,
                placed_at(&layout, "side").col_span
            ),
            (0, 66, COMPACT_COLS)
        );
        assert_eq!(
            (placed_at(&layout, "tiny").col, placed_at(&layout, "tiny").row),
            (0, 67)
        );
        assert_eq!(layout.rows, 68);
        for p in &layout.placed {
            assert!((p.col as u64) + (p.col_span as u64) <= COMPACT_COLS as u64);
        }
        assert_eq!(compact_layout(&widgets, COMPACT_COLS, 0).unwrap(), layout);
        let mut reversed = widgets.clone();
        reversed.reverse();
        assert_eq!(
            compact_layout(&reversed, COMPACT_COLS, 0).unwrap(),
            layout
        );
    }

    #[test]
    fn overflow_widgets_do_not_capture_visible_slots_at_compact_width() {
        let widgets = vec![
            widget("tall", MAX_SPAN, MAX_SPAN, 0),
            widget("a", 1, 1, 1),
            widget("b", 2, 1, 2),
            widget("c", 1, 1, 3),
            widget("d", 1, 1, 4),
        ];
        let layout = compact_layout(&widgets, COMPACT_COLS, 1).unwrap();
        assert_eq!(
            layout.overflow,
            vec!["tall".to_string(), "d".to_string()]
        );
        assert_eq!(validate(&layout.placed, COMPACT_COLS), Ok(()));
        assert_eq!(
            (placed_at(&layout, "a").col, placed_at(&layout, "a").row),
            (0, 0)
        );
        assert_eq!(
            (placed_at(&layout, "b").col, placed_at(&layout, "b").row),
            (1, 0)
        );
        assert_eq!(
            (placed_at(&layout, "c").col, placed_at(&layout, "c").row),
            (3, 0)
        );
        assert!(!layout.placed.iter().any(|p| p.id == "tall" || p.id == "d"));
        assert_eq!(
            keyboard_order(&layout),
            vec![
                "tall".to_string(),
                "a".to_string(),
                "b".to_string(),
                "c".to_string(),
                "d".to_string()
            ]
        );
        assert!(keyboard_reachable(&layout, "tall"));
        assert_eq!(layout.rows, 1);
    }

    #[test]
    fn single_column_narrowing_stacks_extreme_spans_without_overlap() {
        let widgets = vec![
            widget("x", MAX_SPAN, 1, 0),
            widget("y", 1, MAX_SPAN, 1),
            widget("z", 1, 1, 2),
        ];
        let layout = compact_layout(&widgets, 1, 0).unwrap();
        assert!(layout.overflow.is_empty());
        assert_eq!(validate(&layout.placed, 1), Ok(()));
        assert_eq!(
            (
                placed_at(&layout, "x").col,
                placed_at(&layout, "x").row,
                placed_at(&layout, "x").col_span
            ),
            (0, 0, 1)
        );
        assert_eq!(
            (
                placed_at(&layout, "y").col,
                placed_at(&layout, "y").row,
                placed_at(&layout, "y").row_span
            ),
            (0, 1, MAX_SPAN)
        );
        assert_eq!(
            (placed_at(&layout, "z").col, placed_at(&layout, "z").row),
            (0, 65)
        );
        assert_eq!(layout.rows, 66);
        assert_eq!(compact_layout(&widgets, 1, 0).unwrap(), layout);
    }

    #[test]
    fn remap_rejects_overflow_without_mutating_widgets() {
        let widgets = vec![widget("a", 6, 1, 0), widget("b", 6, 1, 1)];
        let before = widgets.clone();
        let wide = remap_layout(&widgets, WIDE_COLS, 1).unwrap();
        assert!(wide.overflow.is_empty());
        assert_eq!(validate(&wide.placed, WIDE_COLS), Ok(()));
        assert_eq!(
            validate(&wide.placed, COMPACT_COLS),
            Err(GridError::OutOfBounds("a".to_string()))
        );
        assert_eq!(
            remap_layout(&widgets, COMPACT_COLS, 1),
            Err(GridError::Overflow("b".to_string()))
        );
        assert_eq!(widgets, before);
        assert_eq!(remap_layout(&widgets, WIDE_COLS, 1).unwrap(), wide);
    }

    #[test]
    fn remap_accepts_valid_narrowing_and_preserves_stored_spans() {
        let widgets = vec![widget("a", 6, 1, 0), widget("b", 2, 1, 1)];
        let layout = remap_layout(&widgets, COMPACT_COLS, 0).unwrap();
        assert!(layout.overflow.is_empty());
        assert_eq!(validate(&layout.placed, COMPACT_COLS), Ok(()));
        assert_eq!(placed_at(&layout, "a").col_span, COMPACT_COLS);
        assert_eq!(
            (placed_at(&layout, "b").col, placed_at(&layout, "b").row),
            (0, 1)
        );
        assert_eq!(widgets[0].col_span, 6);
        let dup = vec![widget("a", 1, 1, 0), widget("a", 1, 1, 1)];
        assert_eq!(
            remap_layout(&dup, COMPACT_COLS, 0),
            Err(GridError::Duplicate("a".to_string()))
        );
    }

    #[test]
    fn breakpoint_sweep_keeps_min_and_max_spans_within_bounds() {
        let widgets = vec![
            widget("min", 1, 1, 0),
            widget("maxcol", MAX_SPAN, 1, 1),
            widget("maxrow", 1, MAX_SPAN, 2),
            widget("maxboth", MAX_SPAN, MAX_SPAN, 3),
        ];
        let expected: Vec<String> = ["min", "maxcol", "maxrow", "maxboth"]
            .iter()
            .map(|id| id.to_string())
            .collect();
        for cols in [WIDE_COLS, MEDIUM_COLS, COMPACT_COLS, 1] {
            let layout = compact_layout(&widgets, cols, 0).unwrap();
            assert!(layout.overflow.is_empty());
            assert_eq!(validate(&layout.placed, cols), Ok(()));
            assert_eq!(keyboard_order(&layout), expected);
            for p in &layout.placed {
                assert!((p.col as u64) + (p.col_span as u64) <= cols as u64);
                assert!((p.row as u64) + (p.row_span as u64) <= MAX_ROWS as u64);
                assert!(p.col_span >= 1 && p.col_span <= cols);
                assert!(p.row_span >= 1 && p.row_span <= MAX_SPAN);
            }
            assert_eq!(compact_layout(&widgets, cols, 0).unwrap(), layout);
        }
    }

    #[test]
    fn remap_exact_fit_at_max_span_and_min_span_bounds() {
        let maxboth = vec![widget("maxboth", MAX_SPAN, MAX_SPAN, 0)];
        let layout = remap_layout(&maxboth, COMPACT_COLS, MAX_SPAN).unwrap();
        assert_eq!(
            (
                placed_at(&layout, "maxboth").col,
                placed_at(&layout, "maxboth").row,
                placed_at(&layout, "maxboth").col_span,
                placed_at(&layout, "maxboth").row_span
            ),
            (0, 0, COMPACT_COLS, MAX_SPAN)
        );
        assert_eq!(layout.rows, MAX_SPAN);
        assert_eq!(
            remap_layout(&maxboth, COMPACT_COLS, MAX_SPAN - 1),
            Err(GridError::Overflow("maxboth".to_string()))
        );
        let mins = vec![widget("a", 1, 1, 0), widget("b", 1, 1, 1)];
        let single = remap_layout(&mins[..1], 1, 1).unwrap();
        assert_eq!(
            (
                placed_at(&single, "a").col,
                placed_at(&single, "a").row,
                placed_at(&single, "a").col_span,
                placed_at(&single, "a").row_span
            ),
            (0, 0, 1, 1)
        );
        assert_eq!(
            remap_layout(&mins, 1, 1),
            Err(GridError::Overflow("b".to_string()))
        );
        assert_eq!(mins[0].col_span, 1);
        assert_eq!(maxboth[0].col_span, MAX_SPAN);
    }

    #[test]
    fn overflow_first_widget_at_narrow_width_stays_reachable_and_movable() {
        let mut widgets = vec![
            widget("hero", MAX_SPAN, MAX_SPAN, 0),
            widget("a", 1, 1, 1),
            widget("b", 2, 1, 2),
            widget("c", 1, 1, 3),
        ];
        let layout = compact_layout(&widgets, COMPACT_COLS, 1).unwrap();
        assert_eq!(layout.overflow, vec!["hero".to_string()]);
        assert_eq!(validate(&layout.placed, COMPACT_COLS), Ok(()));
        assert_eq!(
            (placed_at(&layout, "a").col, placed_at(&layout, "a").row),
            (0, 0)
        );
        assert_eq!(
            (placed_at(&layout, "b").col, placed_at(&layout, "b").row),
            (1, 0)
        );
        assert_eq!(
            (placed_at(&layout, "c").col, placed_at(&layout, "c").row),
            (3, 0)
        );
        assert!(keyboard_reachable(&layout, "hero"));
        assert_eq!(
            keyboard_order(&layout),
            vec![
                "hero".to_string(),
                "a".to_string(),
                "b".to_string(),
                "c".to_string()
            ]
        );
        move_widget(&mut widgets, "hero", MoveDir::Earlier).unwrap();
        assert_eq!(
            sorted_ids(&widgets),
            vec!["hero".to_string(), "a".to_string(), "b".to_string(), "c".to_string()]
        );
        move_widget(&mut widgets, "hero", MoveDir::Later).unwrap();
        assert_eq!(
            sorted_ids(&widgets),
            vec!["a".to_string(), "hero".to_string(), "b".to_string(), "c".to_string()]
        );
        let after = compact_layout(&widgets, COMPACT_COLS, 1).unwrap();
        assert_eq!(after.overflow, vec!["hero".to_string()]);
        assert_eq!(validate(&after.placed, COMPACT_COLS), Ok(()));
        assert_eq!(
            keyboard_order(&after),
            vec![
                "a".to_string(),
                "hero".to_string(),
                "b".to_string(),
                "c".to_string()
            ]
        );
        assert_eq!(
            sorted_ids(&widgets)
                .iter()
                .filter(|id| keyboard_reachable(&after, id))
                .count(),
            widgets.len()
        );
    }

    #[test]
    fn final_column_widgets_wrap_to_new_rows_at_compact_breakpoint() {
        let widgets = vec![
            widget("a", 3, 1, 0),
            widget("b", 1, 1, 1),
            widget("c", COMPACT_COLS, 1, 2),
            widget("d", COMPACT_COLS, 1, 3),
        ];
        let wide = compact_layout(&widgets, WIDE_COLS, 0).unwrap();
        assert!(wide.overflow.is_empty());
        assert_eq!(validate(&wide.placed, WIDE_COLS), Ok(()));
        assert_eq!(
            (placed_at(&wide, "b").col, placed_at(&wide, "b").row),
            (3, 0)
        );
        assert_eq!(
            (placed_at(&wide, "d").col, placed_at(&wide, "d").row),
            (8, 0)
        );
        let cols = columns_for_width(360);
        assert_eq!(cols, COMPACT_COLS);
        let narrow = compact_layout(&widgets, cols, 0).unwrap();
        assert!(narrow.overflow.is_empty());
        assert_eq!(validate(&narrow.placed, cols), Ok(()));
        assert_eq!(
            (placed_at(&narrow, "a").col, placed_at(&narrow, "a").row),
            (0, 0)
        );
        assert_eq!(
            (placed_at(&narrow, "b").col, placed_at(&narrow, "b").row),
            (3, 0)
        );
        assert_eq!(
            (
                placed_at(&narrow, "c").col,
                placed_at(&narrow, "c").row,
                placed_at(&narrow, "c").col_span
            ),
            (0, 1, COMPACT_COLS)
        );
        assert_eq!(
            (
                placed_at(&narrow, "d").col,
                placed_at(&narrow, "d").row,
                placed_at(&narrow, "d").col_span
            ),
            (0, 2, COMPACT_COLS)
        );
        assert_eq!(narrow.rows, 3);
        assert_eq!(keyboard_order(&narrow), keyboard_order(&wide));
        for w in &widgets {
            assert!(keyboard_reachable(&narrow, &w.id));
        }
        let denied = compact_layout(&widgets, cols, 2).unwrap();
        assert_eq!(denied.overflow, vec!["d".to_string()]);
        assert_eq!(denied.rows, 2);
        assert_eq!(validate(&denied.placed, cols), Ok(()));
        assert!(keyboard_reachable(&denied, "d"));
        assert_eq!(keyboard_order(&denied), keyboard_order(&wide));
        assert_eq!(
            remap_layout(&widgets, cols, 2),
            Err(GridError::Overflow("d".to_string()))
        );
        assert_eq!(remap_layout(&widgets, cols, 0).unwrap(), narrow);
    }

    #[test]
    fn breakpoint_switch_sequence_with_max_spans_fits_exactly_at_compact() {
        let widgets = vec![
            widget("hero", WIDE_COLS, 2, 0),
            widget("banner", MAX_SPAN, 1, 1),
            widget("side", 6, 1, 2),
            widget("tiny", 1, 1, 3),
        ];
        let wide = remap_layout(&widgets, WIDE_COLS, 5).unwrap();
        assert!(wide.overflow.is_empty());
        assert_eq!(validate(&wide.placed, WIDE_COLS), Ok(()));
        assert_eq!(
            (
                placed_at(&wide, "side").col,
                placed_at(&wide, "side").row,
                placed_at(&wide, "tiny").col,
                placed_at(&wide, "tiny").row
            ),
            (0, 3, 6, 3)
        );
        assert_eq!(wide.rows, 4);
        let medium = remap_layout(&widgets, MEDIUM_COLS, 5).unwrap();
        assert!(medium.overflow.is_empty());
        assert_eq!(validate(&medium.placed, MEDIUM_COLS), Ok(()));
        assert_eq!(medium.rows, 4);
        assert_eq!(placed_at(&medium, "banner").col_span, MEDIUM_COLS);
        let cols = columns_for_width(360);
        assert_eq!(cols, COMPACT_COLS);
        let narrow = remap_layout(&widgets, cols, 5).unwrap();
        assert!(narrow.overflow.is_empty());
        assert_eq!(validate(&narrow.placed, cols), Ok(()));
        assert_eq!(narrow.rows, 5);
        assert_eq!(
            (
                placed_at(&narrow, "hero").col,
                placed_at(&narrow, "hero").row,
                placed_at(&narrow, "hero").col_span,
                placed_at(&narrow, "banner").col_span,
                placed_at(&narrow, "side").col_span,
                placed_at(&narrow, "tiny").col,
                placed_at(&narrow, "tiny").row
            ),
            (0, 0, COMPACT_COLS, COMPACT_COLS, COMPACT_COLS, 0, 4)
        );
        for layout in [&wide, &medium, &narrow] {
            assert_eq!(keyboard_order(layout), keyboard_order(&wide));
            for p in &layout.placed {
                assert!((p.col as u64) + (p.col_span as u64) <= layout.cols as u64);
            }
        }
        assert_eq!(
            remap_layout(&widgets, cols, 4),
            Err(GridError::Overflow("tiny".to_string()))
        );
        assert_eq!(remap_layout(&widgets, WIDE_COLS, 5).unwrap(), wide);
        assert_eq!(
            widgets.iter().map(|w| w.col_span).collect::<Vec<_>>(),
            vec![WIDE_COLS, MAX_SPAN, 6, 1]
        );
        assert_eq!(
            widgets.iter().map(|w| w.row_span).collect::<Vec<_>>(),
            vec![2, 1, 1, 1]
        );
    }

    #[test]
    fn narrowing_with_equal_orders_breaks_ties_by_id_without_overlap() {
        let widgets = vec![
            widget("c", 1, 1, 5),
            widget("b", 2, 1, 5),
            widget("a", 2, 2, 5),
        ];
        let wide = compact_layout(&widgets, WIDE_COLS, 0).unwrap();
        assert!(wide.overflow.is_empty());
        assert_eq!(validate(&wide.placed, WIDE_COLS), Ok(()));
        assert_eq!(
            (placed_at(&wide, "c").col, placed_at(&wide, "c").row),
            (4, 0)
        );
        let cols = columns_for_width(360);
        assert_eq!(cols, COMPACT_COLS);
        let narrow = compact_layout(&widgets, cols, 0).unwrap();
        assert!(narrow.overflow.is_empty());
        assert_eq!(validate(&narrow.placed, cols), Ok(()));
        assert_eq!(
            (placed_at(&narrow, "a").col, placed_at(&narrow, "a").row),
            (0, 0)
        );
        assert_eq!(
            (placed_at(&narrow, "b").col, placed_at(&narrow, "b").row),
            (2, 0)
        );
        assert_eq!(
            (placed_at(&narrow, "c").col, placed_at(&narrow, "c").row),
            (2, 1)
        );
        assert_eq!(narrow.rows, 2);
        let expected = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(keyboard_order(&wide), expected);
        assert_eq!(keyboard_order(&narrow), expected);
        let mut permuted = widgets.clone();
        permuted.reverse();
        assert_eq!(compact_layout(&permuted, cols, 0).unwrap(), narrow);
        for p in &narrow.placed {
            assert!((p.col as u64) + (p.col_span as u64) <= cols as u64);
            assert!((p.row as u64) + (p.row_span as u64) <= MAX_ROWS as u64);
        }
    }

    #[test]
    fn tile_styles_follow_keyboard_order_when_overflow_interleaves() {
        let widgets = vec![
            widget("a", 3, 1, 0),
            widget("b", 2, 1, 1),
            widget("c", 1, 1, 2),
        ];
        let layout = compact_layout(&widgets, 4, 1).unwrap();
        assert_eq!(layout.overflow, vec!["b".to_string()]);
        assert_eq!(keyboard_order(&layout), vec!["a", "b", "c"]);
        let tiles = tile_styles(&layout);
        assert_eq!(
            tiles.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
            vec!["a".to_string(), "b".to_string(), "c".to_string()]
        );
        assert_eq!(
            tiles[0].1,
            "grid-column:1 / span 3;grid-row:1 / span 1;min-width:0;overflow:hidden;"
        );
        assert_eq!(
            tiles[1].1,
            "grid-column:1 / -1;grid-row:2;min-width:0;overflow:hidden;"
        );
        assert_eq!(
            tiles[2].1,
            "grid-column:4 / span 1;grid-row:1 / span 1;min-width:0;overflow:hidden;"
        );
    }
}
