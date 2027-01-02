use crate::port::{CAP_ASSIGNMENTS, CAP_RESULTS, EvidenceCursor, EvidenceQuery, EvidenceRow, EvidenceSearchQuery, ExecutiveMetricKind, ExecutiveMetricQuery, MetricBreakdown, MetricPage, PurchaseControls, PurchasePurpose, purchased};
use crate::assignments::{day_ms, due_ok, state_label};
use crate::shared::{View, join_bits};

pub fn plan_metric(
    current: &Option<ExecutiveMetricQuery>,
    kind: ExecutiveMetricKind,
    breakdown: MetricBreakdown,
    from_date: &str,
    to_date: &str,
) -> Option<ExecutiveMetricQuery> {
    let query = match kind {
        ExecutiveMetricKind::Completions => {
            if breakdown == MetricBreakdown::Status {
                return None;
            }
            let from_ms = day_ms(from_date)?;
            let to_ms = day_ms(to_date)?;
            if from_ms >= to_ms {
                return None;
            }
            ExecutiveMetricQuery {
                kind,
                breakdown,
                from_ms: Some(from_ms),
                to_ms: Some(to_ms),
            }
        }
        ExecutiveMetricKind::OverdueRequired => {
            if breakdown == MetricBreakdown::Month {
                return None;
            }
            ExecutiveMetricQuery {
                kind,
                breakdown,
                from_ms: None,
                to_ms: None,
            }
        }
    };
    if let Some(held) = current {
        if held == &query {
            return Some(held.clone());
        }
    }
    Some(query)
}

pub fn metric_allowed(kind: ExecutiveMetricKind, controls: Option<&PurchaseControls>) -> bool {
    match kind {
        ExecutiveMetricKind::Completions => {
            purchased(controls, CAP_ASSIGNMENTS, PurchasePurpose::History)
                && purchased(controls, CAP_RESULTS, PurchasePurpose::History)
        }
        ExecutiveMetricKind::OverdueRequired => {
            purchased(controls, CAP_ASSIGNMENTS, PurchasePurpose::History)
        }
    }
}

pub fn metric_breakdowns_for(kind: ExecutiveMetricKind) -> Vec<MetricBreakdown> {
    match kind {
        ExecutiveMetricKind::Completions => vec![
            MetricBreakdown::Default,
            MetricBreakdown::Month,
            MetricBreakdown::Branch,
            MetricBreakdown::Department,
        ],
        ExecutiveMetricKind::OverdueRequired => vec![
            MetricBreakdown::Default,
            MetricBreakdown::Status,
            MetricBreakdown::Branch,
            MetricBreakdown::Department,
        ],
    }
}

pub fn breakdown_label(breakdown: MetricBreakdown) -> &'static str {
    match breakdown {
        MetricBreakdown::Default => "Overall",
        MetricBreakdown::Month => "Month",
        MetricBreakdown::Branch => "Branch",
        MetricBreakdown::Department => "Department",
        MetricBreakdown::Status => "Status",
    }
}

pub fn effective_breakdown(kind: ExecutiveMetricKind, pick: MetricBreakdown) -> MetricBreakdown {
    let allowed = metric_breakdowns_for(kind);
    if allowed.contains(&pick) {
        pick
    } else {
        allowed.first().copied().unwrap_or(MetricBreakdown::Default)
    }
}

pub fn metric_title(kind: ExecutiveMetricKind, breakdown: MetricBreakdown) -> String {
    match kind {
        ExecutiveMetricKind::Completions => match breakdown {
            MetricBreakdown::Month => "Completions by month".to_owned(),
            MetricBreakdown::Branch => "Completions by branch".to_owned(),
            MetricBreakdown::Department => "Completions by department".to_owned(),
            MetricBreakdown::Default | MetricBreakdown::Status => "Completions".to_owned(),
        },
        ExecutiveMetricKind::OverdueRequired => match breakdown {
            MetricBreakdown::Status => "Overdue required learning by status".to_owned(),
            MetricBreakdown::Branch => "Overdue required learning by branch".to_owned(),
            MetricBreakdown::Department => "Overdue required learning by department".to_owned(),
            MetricBreakdown::Default | MetricBreakdown::Month => {
                "Overdue required learning".to_owned()
            }
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub fn plan_metric_purchased(
    current: &Option<ExecutiveMetricQuery>,
    controls: Option<&PurchaseControls>,
    kind: ExecutiveMetricKind,
    breakdown: MetricBreakdown,
    from_date: &str,
    to_date: &str,
) -> Option<ExecutiveMetricQuery> {
    if !metric_allowed(kind, controls) {
        return None;
    }
    plan_metric(current, kind, breakdown, from_date, to_date)
}

pub(crate) fn purchases_state(
    got: View<Option<PurchaseControls>>,
) -> (Option<PurchaseControls>, bool) {
    match got {
        View::Ready(Some(controls)) => (Some(controls.clone()), true),
        View::Ready(None) => (None, true),
        _ => (Some(PurchaseControls::new()), false),
    }
}

pub fn metric_lines(page: &MetricPage) -> Vec<String> {
    page.rows
        .iter()
        .map(|row| format!("{}: {}", row.label, row.value))
        .collect()
}

pub const EVIDENCE_LIMIT: i64 = 25;

pub fn can_read_evidence(
    kind: ExecutiveMetricKind,
    controls: Option<&PurchaseControls>,
) -> bool {
    metric_allowed(kind, controls)
}

fn evidence_range_ms(
    kind: ExecutiveMetricKind,
    from_date: &str,
    to_date: &str,
) -> Option<(Option<i64>, Option<i64>)> {
    match kind {
        ExecutiveMetricKind::Completions => {
            let from_ms = day_ms(from_date)?;
            let to_ms = day_ms(to_date)?;
            if from_ms >= to_ms {
                return None;
            }
            Some((Some(from_ms), Some(to_ms)))
        }
        ExecutiveMetricKind::OverdueRequired => Some((None, None)),
    }
}

pub fn plan_evidence_search(
    current: &Option<EvidenceSearchQuery>,
    kind: ExecutiveMetricKind,
    controls: Option<&PurchaseControls>,
    query_text: &str,
    from_date: &str,
    to_date: &str,
    cursor: Option<EvidenceCursor>,
) -> Option<EvidenceSearchQuery> {
    if !can_read_evidence(kind, controls) {
        return None;
    }
    let text = query_text.trim();
    if text.chars().count() > 100 {
        return None;
    }
    let (from_ms, to_ms) = evidence_range_ms(kind, from_date, to_date)?;
    let query = EvidenceSearchQuery {
        kind,
        query: text.to_owned(),
        from_ms,
        to_ms,
        limit: EVIDENCE_LIMIT,
        cursor,
    };
    if let Some(held) = current {
        if held == &query {
            return Some(held.clone());
        }
    }
    Some(query)
}

pub fn plan_evidence_detail(
    kind: ExecutiveMetricKind,
    controls: Option<&PurchaseControls>,
    id: &str,
    from_date: &str,
    to_date: &str,
) -> Option<EvidenceQuery> {
    if !can_read_evidence(kind, controls) {
        return None;
    }
    let id = id.trim();
    if id.is_empty() || id.chars().count() > 200 {
        return None;
    }
    let (from_ms, to_ms) = evidence_range_ms(kind, from_date, to_date)?;
    Some(EvidenceQuery {
        kind,
        id: id.to_owned(),
        from_ms,
        to_ms,
    })
}

pub fn evidence_cursor_for(kind: ExecutiveMetricKind, row: &EvidenceRow) -> Option<EvidenceCursor> {
    if row.id.is_empty() || row.id.chars().count() > 200 {
        return None;
    }
    match kind {
        ExecutiveMetricKind::Completions => row.created_at.map(|created_at| EvidenceCursor {
            created_at: Some(created_at),
            due_date: None,
            id: row.id.clone(),
        }),
        ExecutiveMetricKind::OverdueRequired => row
            .due_date
            .as_deref()
            .filter(|due| due_ok(due))
            .map(|due| EvidenceCursor {
                created_at: None,
                due_date: Some(due.to_owned()),
                id: row.id.clone(),
            }),
    }
}

pub fn next_evidence_cursor(
    kind: ExecutiveMetricKind,
    rows: &[EvidenceRow],
) -> Option<EvidenceCursor> {
    rows.last()
        .and_then(|row| evidence_cursor_for(kind, row))
}

pub fn evidence_page_rows(rows: &[EvidenceRow]) -> Vec<EvidenceRow> {
    rows.iter().take(EVIDENCE_LIMIT as usize).cloned().collect()
}

pub fn evidence_has_more(rows: &[EvidenceRow]) -> bool {
    rows.len() > EVIDENCE_LIMIT as usize
}

pub fn evidence_line(row: &EvidenceRow) -> String {
    let state = state_label(&row.status);
    let due = match &row.due_date {
        Some(due) if !due.is_empty() => format!("Due {due}"),
        _ => String::new(),
    };
    let required = row.required_for.as_deref().unwrap_or("");
    join_bits(&[&row.course_title, &state, &due, required])
}

pub fn evidence_lines(rows: &[EvidenceRow]) -> Vec<String> {
    rows.iter().map(evidence_line).collect()
}
