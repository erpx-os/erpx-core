//! Pure domain facts for the native Work summary read (R3).
//!
//! Mirrors the retained TypeScript route
//! `platform/workplace/.../work/summary/route.ts` branch selection, the
//! `getWorkCapabilities` probe-settlement labels (`application/
//! work-capabilities.ts`), the flow-enrichment pass of
//! `application/work-items.ts` (`enrichFlowWork` via
//! `modules/workflow/server/src/application/flow-work.ts`) and
//! `workspaceBase(publicScope(actor))`
//! (`modules/work-projection/ui/src/lib/workspace.ts`). No SQL, no
//! session, no authority: callers supply probe outcomes and resolved
//! flow views.

use crate::domain::work_capabilities::{CapabilityProbe, work_capabilities};
use crate::domain::work_card_availability::{WorkCapabilitiesFact, WorkItemFact};
use crate::domain::work_summary::WorkPageQuery;
use serde_json::Value;

/// One `URLSearchParams.get` lookup: first value wins, `+` decodes to a
/// space, `%XX` sequences decode as UTF-8 with replacement (the retained
/// `query_param` semantics of `adapters/work_intake_review_http.rs`).
fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = |b: u8| -> Option<u8> {
                    match b {
                        b'0'..=b'9' => Some(b - b'0'),
                        b'a'..=b'f' => Some(b - b'a' + 10),
                        b'A'..=b'F' => Some(b - b'A' + 10),
                        _ => None,
                    }
                };
                match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    (Some(hi), Some(lo)) => {
                        out.push(hi * 16 + lo);
                        i += 3;
                    }
                    _ => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(query: Option<&str>, name: &str) -> Option<String> {
    let query = query?;
    for pair in query.split('&') {
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        if percent_decode(key) == name {
            return Some(percent_decode(value));
        }
    }
    None
}

/// JavaScript `Number(raw)` narrowed to the `projectWorkPage` offset rule
/// (`Number.isSafeInteger(offset) && offset > 0`): non-numeric, fractional
/// and unsafe values collapse to `0`; a sign on a hex literal is `NaN` in
/// JavaScript and also collapses to `0`.
fn offset_from(raw: Option<String>) -> i64 {
    const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
    let Some(raw) = raw else {
        return 0;
    };
    let trimmed = raw.trim_matches(|c: char| c.is_whitespace());
    if trimmed.is_empty() {
        return 0;
    }
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        return u64::from_str_radix(hex, 16)
            .ok()
            .filter(|value| *value as f64 <= MAX_SAFE)
            .map_or(0, |value| value as i64);
    }
    trimmed
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && value.fract() == 0.0 && value.abs() <= MAX_SAFE)
        .map_or(0, |value| value as i64)
}

/// The retained paged branch: only the exact first `paged=1` value selects
/// `getWorkPage`; every other request is the full `getWorkSummary`. Each
/// parameter defaults exactly as the route literal: view `actions`,
/// queue `todo`, type `all`, search ``, responsibility `all`, offset
/// `Number(offset ?? 0)`, tracking `all`.
pub fn paged_query(query: Option<&str>) -> Option<WorkPageQuery> {
    if query_param(query, "paged").as_deref() != Some("1") {
        return None;
    }
    let param =
        |name: &str, default: &str| query_param(query, name).unwrap_or_else(|| default.to_owned());
    Some(WorkPageQuery {
        view: param("view", "actions"),
        queue: param("queue", "todo"),
        kind: param("type", "all"),
        q: param("q", ""),
        responsibility: param("responsibility", "all"),
        offset: offset_from(query_param(query, "offset")),
        tracking: param("tracking", "all"),
    })
}

/// Reproduce `encodeURIComponent` exactly (the retained `workspaceBase`).
fn encode_uri_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            encoded.push(*byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// `workspaceBase(publicScope(actor))` for a Holding scope: the Holding
/// segment always renders; branch/department segments append only when
/// the selected workspace carries their slug (a department scope without
/// a branch renders no branch segment).
pub fn workspace_base(
    holding_slug: &str,
    branch_slug: Option<&str>,
    department_slug: Option<&str>,
) -> String {
    let holding = format!("/holdings/{}", encode_uri_component(holding_slug));
    match (branch_slug, department_slug) {
        (_, Some(department)) => {
            let branch = branch_slug
                .map(|branch| format!("/branches/{}", encode_uri_component(branch)))
                .unwrap_or_default();
            format!(
                "{holding}{branch}/departments/{}",
                encode_uri_component(department)
            )
        }
        (Some(branch), None) => {
            format!("{holding}/branches/{}", encode_uri_component(branch))
        }
        (None, None) => holding,
    }
}

/// The `getWorkCapabilities` settlement plus the adapter Expense gate:
/// staff/team probe outcomes arrive already settled by the caller (a
/// rejected active-staff probe is `Unavailable`; the retained 409 arm is
/// `Value(None)`), creation kinds and unavailable labels follow
/// `work_capabilities`, and an unavailable Expense purchase decision
/// drops exactly the `expense` creation kind, like
/// `creation.filter(entry => entry.kind !== 'expense')`.
pub fn work_summary_capabilities(
    beta: bool,
    active_staff: CapabilityProbe<Option<bool>>,
    covered_team: CapabilityProbe<bool>,
    can_prepare_counts: bool,
    can_prepare_transfers: bool,
    expense_available: bool,
) -> WorkCapabilitiesFact {
    let mut facts = work_capabilities(&crate::domain::work_capabilities::WorkCapabilityFacts {
        beta,
        active_staff,
        covered_team,
        can_prepare_counts,
        can_prepare_transfers,
    });
    if !expense_available {
        facts.creation.retain(|kind| kind != "expense");
    }
    facts
}

/// One snapshot item flow enrichment must resolve: its index in the
/// unmerged snapshot order, the retained `workFlowKind(item.type)` and
/// the record id (`resolveFlow(actor, kind, item.id)` arguments).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowAttachRef {
    pub index: usize,
    pub kind: String,
    pub id: String,
}

pub fn flow_attach_refs(
    items: &[WorkItemFact],
    resolve: &dyn Fn(&str) -> Option<String>,
) -> Vec<FlowAttachRef> {
    items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            resolve(&item.kind).map(|kind| FlowAttachRef {
                index,
                kind,
                id: item.id.clone(),
            })
        })
        .collect()
}

/// Attaches each resolved full `FlowView` JSON value as the item `flow`
/// field, aligned with `refs` by index. `None` views (a refused or
/// unbound resolution) leave the item untouched; surplus views are
/// ignored.
pub fn attach_flow_views(items: &mut [Value], refs: &[FlowAttachRef], views: &[Option<Value>]) {
    for (reference, view) in refs.iter().zip(views.iter()) {
        let Some(view) = view else {
            continue;
        };
        if let Some(item) = items
            .get_mut(reference.index)
            .and_then(Value::as_object_mut)
        {
            item.insert("flow".to_owned(), view.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::work_card_availability::WorkQueue;
    use serde_json::json;

    #[test]
    fn only_exact_paged_one_selects_the_page_branch() {
        assert!(paged_query(Some("paged=1")).is_some());
        assert!(paged_query(Some("paged=1&paged=0")).is_some());
        assert!(paged_query(Some("paged=0&paged=1")).is_none());
        assert!(paged_query(Some("paged=%31")).is_some());
        assert!(paged_query(Some("paged=true")).is_none());
        assert!(paged_query(None).is_none());
        assert!(paged_query(Some("")).is_none());
    }

    #[test]
    fn paged_defaults_match_the_route_literal() {
        let query = paged_query(Some("paged=1")).unwrap();
        assert_eq!(query.view, "actions");
        assert_eq!(query.queue, "todo");
        assert_eq!(query.kind, "all");
        assert_eq!(query.q, "");
        assert_eq!(query.responsibility, "all");
        assert_eq!(query.offset, 0);
        assert_eq!(query.tracking, "all");
        let query = paged_query(Some(
            "paged=1&view=team&queue=all&type=expense&q=lu+nch&responsibility=approval&offset=30&tracking=waiting",
        ))
        .unwrap();
        assert_eq!(query.view, "team");
        assert_eq!(query.queue, "all");
        assert_eq!(query.kind, "expense");
        assert_eq!(query.q, "lu nch");
        assert_eq!(query.responsibility, "approval");
        assert_eq!(query.offset, 30);
        assert_eq!(query.tracking, "waiting");
    }

    #[test]
    fn offset_follows_number_safe_integer_semantics() {
        let offset = |raw: &str| {
            paged_query(Some(&format!("paged=1&offset={raw}")))
                .unwrap()
                .offset
        };
        assert_eq!(offset("30"), 30);
        assert_eq!(offset("%2030%20"), 30);
        assert_eq!(offset("2.5"), 0);
        assert_eq!(offset("abc"), 0);
        assert_eq!(offset(""), 0);
        assert_eq!(offset("1e3"), 1000);
        assert_eq!(offset("0x1e"), 30);
        assert_eq!(offset("-0x1e"), 0);
        assert_eq!(offset("-5"), -5);
        assert_eq!(offset("9007199254740993"), 0);
    }

    #[test]
    fn workspace_base_renders_the_three_scope_shapes() {
        assert_eq!(workspace_base("acme", None, None), "/holdings/acme");
        assert_eq!(
            workspace_base("acme", Some("hq"), None),
            "/holdings/acme/branches/hq"
        );
        assert_eq!(
            workspace_base("acme", Some("hq"), Some("ops")),
            "/holdings/acme/branches/hq/departments/ops"
        );
        assert_eq!(
            workspace_base("acme", None, Some("ops")),
            "/holdings/acme/departments/ops"
        );
        assert_eq!(workspace_base("a b", None, None), "/holdings/a%20b");
    }

    #[test]
    fn capabilities_settle_probes_and_gate_expense() {
        let facts = work_summary_capabilities(
            false,
            CapabilityProbe::Unavailable,
            CapabilityProbe::Unavailable,
            false,
            false,
            false,
        );
        assert_eq!(facts.unavailable, ["Employee setup", "Team coverage"]);
        assert!(!facts.creation.iter().any(|kind| kind == "expense"));
        assert!(!facts.team_queue && !facts.roster_access);
        let facts = work_summary_capabilities(
            false,
            CapabilityProbe::Value(Some(true)),
            CapabilityProbe::Value(true),
            true,
            true,
            true,
        );
        assert!(facts.creation.iter().any(|kind| kind == "expense"));
        assert!(facts.team_queue && facts.roster_access && facts.unavailable.is_empty());
    }

    fn fact(kind: &str, id: &str) -> WorkItemFact {
        WorkItemFact {
            id: id.into(),
            kind: kind.into(),
            queue: WorkQueue::Todo,
            can_act: None,
            action_kind: None,
            category: None,
            setup_reason: None,
            relationships: Vec::new(),
            updated_at: 0,
            source_id: None,
            presentation: None,
            href: "/x".into(),
        }
    }

    #[test]
    fn flow_refs_skip_exempt_kinds_and_route_requests() {
        let resolve = |kind: &str| match kind {
            "quality_hold" | "crm_lead" => None,
            "service_request" => Some("request".to_owned()),
            other => Some(other.to_owned()),
        };
        let refs = flow_attach_refs(
            &[
                fact("expense", "e1"),
                fact("quality_hold", "h1"),
                fact("service_request", "r1"),
                fact("crm_lead", "c1"),
            ],
            &resolve,
        );
        assert_eq!(
            refs,
            vec![
                FlowAttachRef {
                    index: 0,
                    kind: "expense".into(),
                    id: "e1".into()
                },
                FlowAttachRef {
                    index: 2,
                    kind: "request".into(),
                    id: "r1".into()
                },
            ]
        );
        let mut items = vec![
            json!({"id": "e1"}),
            json!({"id": "h1"}),
            json!({"id": "r1"}),
        ];
        attach_flow_views(
            &mut items,
            &refs,
            &[Some(json!({"recordVersion": 3})), None],
        );
        assert_eq!(items[0]["flow"]["recordVersion"], 3);
        assert!(items[1].get("flow").is_none());
        assert!(items[2].get("flow").is_none());
    }
}
