use super::LINK_PAGE_LIMIT;
use super::company_selector::{
    Confirmed, confirmed_live, context_live, now_millis,
};
use super::inbox::{Filter, Row};

pub(super) fn needs_recovery(work: Option<&erpx_client::WorkContext>) -> bool {
    work.is_some_and(|work| !context_live(work))
}

pub(super) fn join_display(parts: [Option<&str>; 3]) -> Option<String> {
    let parts: Vec<&str> = parts
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

pub(super) fn snapshot_label(confirmed: &Confirmed) -> Option<String> {
    let company = confirmed
        .company_name
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            confirmed
                .company_slug
                .as_deref()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or(confirmed.company.as_str());
    join_display([
        Some(company),
        confirmed.role.as_deref(),
        confirmed.branch_slug.as_deref(),
    ])
}

pub(super) fn workspace_label(work: Option<&erpx_client::WorkContext>) -> Option<String> {
    let work = work.filter(|work| context_live(work))?;
    let company = work
        .company_name()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| work.company_slug().filter(|value| !value.trim().is_empty()))
        .or_else(|| work.company_id());
    join_display([company, work.role(), work.branch_slug()])
}

pub(super) fn workspace_label_from(
    work: Option<&erpx_client::WorkContext>,
    snapshot: Option<&Confirmed>,
) -> Option<String> {
    workspace_label(work).or_else(|| {
        snapshot
            .filter(|confirmed| confirmed_live(confirmed, now_millis()).is_some())
            .and_then(snapshot_label)
    })
}

pub(super) fn last_checked_line(checked: Option<i64>) -> Option<String> {
    checked.map(|ms| format!("Last checked {} UTC", format_ms(ms)))
}

pub(super) fn format_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (hour, minute, second) = (tod / 3600, (tod % 3600) / 60, tod % 60);
    let shifted = days + 719468;
    let era = shifted.div_euclid(146097);
    let doe = shifted.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

pub(super) fn visible(rows: &[Row], filter: Filter, query: &str) -> Vec<Row> {
    let needle = query.trim().to_lowercase();
    rows.iter()
        .filter(|row| match filter {
            Filter::All => true,
            Filter::Open => !row.done,
            Filter::Done => row.done,
        })
        .filter(|row| {
            needle.is_empty()
                || row.title.to_lowercase().contains(&needle)
                || row.context.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

pub(super) fn filter_name(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "all",
        Filter::Open => "open",
        Filter::Done => "done",
    }
}

pub(super) fn filter_from(value: &str) -> Filter {
    match value.trim().to_ascii_lowercase().as_str() {
        "all" => Filter::All,
        "done" => Filter::Done,
        _ => Filter::Open,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct UrlQuery {
    pub(super) filter: Filter,
    pub(super) q: String,
    pub(super) task: Option<String>,
    pub(super) area: Option<String>,
    pub(super) tiles: bool,
}

pub(super) fn decode_part(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push(high * 16 + low);
                        index += 3;
                    }
                    _ => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(super) fn encode_part(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub(super) fn parse_query(search: &str) -> UrlQuery {
    let mut query = UrlQuery {
        filter: Filter::Open,
        q: String::new(),
        task: None,
        area: None,
        tiles: false,
    };
    let mut seen_filter = false;
    let mut seen_q = false;
    let mut seen_task = false;
    let mut seen_area = false;
    let mut seen_tiles = false;
    for pair in search.trim_start_matches('?').split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        match key {
            "filter" if !seen_filter => {
                seen_filter = true;
                query.filter = filter_from(&decode_part(value));
            }
            "q" if !seen_q => {
                seen_q = true;
                query.q = decode_part(value);
            }
            "task" if !seen_task => {
                seen_task = true;
                let task = decode_part(value);
                let task = task.trim();
                query.task = (!task.is_empty()).then(|| task.to_owned());
            }
            "area" if !seen_area => {
                seen_area = true;
                let area = decode_part(value);
                let area = area.trim();
                query.area = (!area.is_empty()).then(|| area.to_owned());
            }
            "tiles" if !seen_tiles => {
                seen_tiles = true;
                query.tiles = decode_part(value) == "1";
            }
            _ => {}
        }
    }
    query
}

pub(super) fn build_query(
    filter: Filter,
    q: &str,
    task: Option<&str>,
    area: Option<&str>,
    tiles: bool,
) -> String {
    let mut parts = Vec::new();
    if filter != Filter::Open {
        parts.push(format!("filter={}", filter_name(filter)));
    }
    if !q.is_empty() {
        parts.push(format!("q={}", encode_part(q)));
    }
    if let Some(task) = task.filter(|task| !task.trim().is_empty()) {
        parts.push(format!("task={}", encode_part(task.trim())));
    }
    if let Some(area) = area.filter(|area| !area.trim().is_empty()) {
        parts.push(format!("area={}", encode_part(area.trim())));
    }
    if tiles {
        parts.push("tiles=1".to_owned());
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}

pub(super) fn needs_replace(
    current: &str,
    filter: Filter,
    q: &str,
    task: Option<&str>,
    area: Option<&str>,
    tiles: bool,
) -> Option<String> {
    let next = build_query(filter, q, task, area, tiles);
    (next != current).then_some(next)
}

pub(super) fn pick(rows: &[Row], want: &str) -> Option<u64> {
    rows.iter().find(|row| row.wire == want).map(|row| row.id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Link {
    Wait,
    Pick(u64),
    Continue,
    Gone(String),
}

pub(super) fn link(rows: &[Row], want: Option<&str>, expired: bool, failed: bool, more: bool) -> Link {
    let Some(want) = want else {
        return Link::Wait;
    };
    if expired || failed {
        return Link::Wait;
    }
    match pick(rows, want) {
        Some(id) => Link::Pick(id),
        None if more => Link::Continue,
        None => Link::Gone(want.to_owned()),
    }
}

pub(super) fn url_area(area: Option<&str>, land: Option<&str>) -> Option<String> {
    area.filter(|term| Some(*term) != land).map(str::to_owned)
}

pub(super) fn task_param(rows: &[Row], selected: Option<u64>, want: Option<&str>) -> Option<String> {
    selected
        .and_then(|id| rows.iter().find(|row| row.id == id))
        .map(|row| row.wire.clone())
        .or_else(|| want.map(str::to_owned))
}

pub(super) type LinkStamp = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

pub(super) fn stamp_of(work: Option<&erpx_client::WorkContext>) -> Option<LinkStamp> {
    let work = work.filter(|work| context_live(work))?;
    Some((
        work.company_id().map(str::to_owned),
        work.company_slug().map(str::to_owned),
        work.role().map(str::to_owned),
        work.branch_slug().map(str::to_owned),
        work.department_slug().map(str::to_owned),
        work.user_id().map(str::to_owned),
    ))
}

pub(super) fn link_stale(bound: Option<&LinkStamp>, now: Option<&LinkStamp>) -> bool {
    matches!((bound, now), (Some(bound), Some(now)) if bound != now)
}

pub(super) fn rows_visible(bound: Option<&LinkStamp>, now: Option<&LinkStamp>) -> bool {
    bound == now
}

pub(super) fn visible_rows(
    rows: Vec<Row>,
    bound: Option<&LinkStamp>,
    now: Option<&LinkStamp>,
) -> Vec<Row> {
    if rows_visible(bound, now) {
        rows
    } else {
        Vec::new()
    }
}

pub(super) fn ports_stale(bound: Option<&str>, now: Option<&str>) -> bool {
    bound != now
}

pub(super) fn people_context_stale(
    bound: Option<&erpx_client::Context>,
    now: Option<&erpx_client::Context>,
) -> bool {
    bound != now
}

pub(super) fn people_held_context(
    live: Option<erpx_client::Context>,
    held: Option<erpx_client::Context>,
) -> Option<erpx_client::Context> {
    live.or(held)
}

pub(super) fn people_key(held: &Option<erpx_client::Context>) -> String {
    held.as_ref().map_or_else(String::new, |c| {
        format!(
            "{}/{}/{}/{}/{}/{}",
            c.company(),
            c.assignment(),
            c.revision(),
            c.assignment_version(),
            c.branch().unwrap_or_default(),
            c.department().unwrap_or_default()
        )
    })
}

pub(super) fn identity_stamp(held: &Option<erpx_client::Context>, user: Option<&str>) -> String {
    format!("{}|{}", people_key(held), user.unwrap_or_default())
}

pub(super) fn work_stamp(work: Option<&erpx_client::WorkContext>) -> String {
    stamp_of(work).map_or_else(String::new, |stamp| {
        format!(
            "{}/{}/{}/{}/{}/{}",
            stamp.0.as_deref().unwrap_or_default(),
            stamp.1.as_deref().unwrap_or_default(),
            stamp.2.as_deref().unwrap_or_default(),
            stamp.3.as_deref().unwrap_or_default(),
            stamp.4.as_deref().unwrap_or_default(),
            stamp.5.as_deref().unwrap_or_default()
        )
    })
}

pub(super) fn link_exhausted(pages: usize) -> bool {
    pages >= LINK_PAGE_LIMIT
}

pub(super) fn commit_input(query: &str, composing: bool, value: &str) -> String {
    if composing {
        query.to_owned()
    } else {
        value.to_owned()
    }
}

pub(super) fn commit_composed(query: &str, pending: Option<&str>) -> String {
    match pending {
        Some(value) => value.to_owned(),
        None => query.to_owned(),
    }
}

pub(super) fn finish_on_blur(query: &str, composing: bool, pending: Option<&str>) -> Option<String> {
    if composing {
        Some(commit_composed(query, pending))
    } else {
        None
    }
}

pub(super) fn meta_line(open: usize, done: usize, loaded: usize, partial: bool) -> String {
    if partial {
        format!("{open} open · {done} read · {loaded} loaded, more available")
    } else {
        format!("{open} open · {done} read")
    }
}

pub(super) fn partial_caption(pct: usize, partial: bool) -> String {
    if partial {
        format!("{pct}% of loaded")
    } else {
        format!("{pct}% read")
    }
}

pub(super) fn progress_line(done: usize, total: usize, pct: usize, partial: bool) -> String {
    if partial {
        format!("{done} of {total} loaded read ({pct}%).")
    } else {
        format!("{done} of {total} tasks read ({pct}%).")
    }
}
