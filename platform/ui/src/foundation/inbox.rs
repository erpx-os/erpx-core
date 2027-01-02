use super::{
    LinkStamp, last_checked_line, meta_line, partial_caption, probe_line, progress_line,
    rows_visible, stamp_of, visible, visible_rows,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Filter {
    All,
    Open,
    Done,
}

#[derive(Clone)]
pub(super) struct Row {
    pub(super) id: u64,
    pub(super) wire: String,
    pub(super) title: String,
    pub(super) context: String,
    pub(super) done: bool,
    pub(super) pending: bool,
    pub(super) href: Option<String>,
    pub(super) source_id: Option<String>,
}

pub(super) fn safe_link(href: &str) -> Option<&str> {
    let href = href.trim();
    if href.is_empty()
        || href.starts_with("//")
        || href.contains('\\')
        || href.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    if href.starts_with('/') || href.starts_with('?') || href.starts_with('#') {
        return Some(href);
    }
    let lower = href.to_ascii_lowercase();
    if let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        return (!host.is_empty()).then_some(href);
    }
    let first = href.split(['/', '?', '#']).next().unwrap_or(href);
    (!first.contains(':')).then_some(href)
}

pub(super) fn snapshot(items: &[erpx_client::Item]) -> Vec<Row> {
    snapshot_with_pending(items, &[])
}

pub(super) fn row_of(item: &erpx_client::Item, pending: &[u64], wire: String) -> Row {
    Row {
        id: item.id,
        wire,
        title: item.title.clone(),
        context: item.context.clone(),
        done: item.done,
        pending: pending.contains(&item.id),
        href: item.href.as_deref().and_then(safe_link).map(str::to_owned),
        source_id: item.source_id.clone(),
    }
}

pub(super) fn snapshot_with_pending(items: &[erpx_client::Item], pending: &[u64]) -> Vec<Row> {
    items
        .iter()
        .map(|item| row_of(item, pending, item.id.to_string()))
        .collect()
}

pub(super) fn wire_rows<P: erpx_client::InboxPort>(
    inbox: &erpx_client::Inbox<P>,
    pending: &[u64],
) -> Vec<Row> {
    inbox
        .items()
        .iter()
        .map(|item| {
            row_of(
                item,
                pending,
                inbox
                    .wire_id(item.id)
                    .map(str::to_owned)
                    .unwrap_or_else(|| item.id.to_string()),
            )
        })
        .collect()
}

#[derive(Clone)]
pub(super) struct InboxView {
    pub(super) rows: Vec<Row>,
    pub(super) filtered: Vec<Row>,
    pub(super) rows_ok: bool,
    pub(super) total: usize,
    pub(super) open: usize,
    pub(super) done: usize,
    pub(super) pct: usize,
    pub(super) partial: bool,
    pub(super) meta: String,
    pub(super) all_caption: String,
    pub(super) progress: String,
    pub(super) checked_line: Option<String>,
    pub(super) probe_text: Option<String>,
}

pub(super) fn inbox_view<P: erpx_client::InboxPort>(
    inbox: &erpx_client::Inbox<P>,
    bound: Option<&LinkStamp>,
    filter: Filter,
    query: &str,
) -> InboxView {
    let pending = inbox.pending_completions();
    let now = stamp_of(inbox.work_context());
    let rows_ok = rows_visible(bound, now.as_ref());
    let rows = visible_rows(wire_rows(inbox, &pending), bound, now.as_ref());
    let total = rows.len();
    let done = rows.iter().filter(|row| row.done).count();
    let open = total - done;
    let pct = (done * 100).checked_div(total).unwrap_or_default();
    let loaded = if rows_ok {
        inbox.counts().loaded
    } else {
        0
    };
    let partial = rows_ok && inbox.has_more();
    let filtered = visible(&rows, filter, query);
    InboxView {
        rows,
        filtered,
        rows_ok,
        total,
        open,
        done,
        pct,
        partial,
        meta: meta_line(open, done, loaded, partial),
        all_caption: partial_caption(pct, partial),
        progress: progress_line(done, total, pct, partial),
        checked_line: last_checked_line(inbox.last_checked()),
        probe_text: probe_line(inbox.probe()),
    }
}
