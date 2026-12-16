//! Pure Work Projection summary assembly.
//!
//! Mirrors `application/work-summary.ts`, `domain/work-cards.ts`,
//! `domain/work-items.ts` (`mergeWorkItems`, `nextWorkSteps`) and the UI
//! `work-page.ts` projection (`projectWorkPage`, `work-item.ts` filters)
//! operating on rich `WorkItem` JSON values. The caller supplies the
//! already-authorized snapshot items, capability facts, card preferences
//! and visible navigation destinations; this module opens no transaction,
//! reads no session and grants nothing.

use crate::domain::navigation_destinations::SHORTCUT_DESTINATIONS;
use crate::domain::work_card_availability::WorkCapabilitiesFact;
use crate::domain::work_card_preferences::WorkCardPreferences;
use crate::domain::work_intake_review::source_record_label;
use serde_json::{Map, Value, json};
use std::cmp::Ordering;

/// Paged rows per page in the retained `projectWorkPage` literal.
pub const WORK_PAGE_SIZE: usize = 30;

/// One visible navigation destination fact (composition-resolved).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WorkDestinationFact {
    pub id: String,
    pub label: String,
    pub href: String,
    pub objective: Option<String>,
}

/// The `paged=1` query of the retained summary route.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkPageQuery {
    pub view: String,
    pub queue: String,
    pub kind: String,
    pub q: String,
    pub responsibility: String,
    pub offset: i64,
    pub tracking: String,
}

fn text<'a>(item: &'a Value, key: &str) -> Option<&'a str> {
    item.get(key).and_then(Value::as_str)
}

fn integer(item: &Value, key: &str) -> Option<i64> {
    item.get(key).and_then(|value| {
        value
            .as_i64()
            .or_else(|| value.as_f64().map(|number| number as i64))
    })
}

/// `isMyAction`: todo queue and not explicitly unable to act.
pub fn is_my_action(item: &Value) -> bool {
    text(item, "queue") == Some("todo")
        && !matches!(item.get("canAct"), Some(Value::Bool(false)))
}

/// `isApprovalAction` from the retained UI contract.
pub fn is_approval_action(item: &Value) -> bool {
    if !is_my_action(item) {
        return false;
    }
    match text(item, "actionKind") {
        Some("approval") | Some("override") => true,
        Some(_) => false,
        None => item
            .get("relationships")
            .and_then(Value::as_array)
            .is_some_and(|values| values.iter().any(|value| value == "approval")),
    }
}

fn compare_key(item: &Value) -> String {
    format!(
        "{}:{}:{}",
        text(item, "type").unwrap_or_default(),
        text(item, "id").unwrap_or_default(),
        text(item, "actionKind").unwrap_or("work")
    )
}

/// `compareWork`: due ascending (missing last), updated descending, then
/// the `${type}:${id}:${actionKind}` key.
pub fn compare_work(a: &Value, b: &Value) -> Ordering {
    let due_a = integer(a, "dueAt").unwrap_or(i64::MAX);
    let due_b = integer(b, "dueAt").unwrap_or(i64::MAX);
    due_a
        .cmp(&due_b)
        .then_with(|| {
            integer(b, "updatedAt")
                .unwrap_or_default()
                .cmp(&integer(a, "updatedAt").unwrap_or_default())
        })
        .then_with(|| compare_key(a).cmp(&compare_key(b)))
}

fn dedup_relationships(groups: &[&Value]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for group in groups {
        if let Some(values) = group.get("relationships").and_then(Value::as_array) {
            for value in values {
                if !out.iter().any(|seen| seen == value) {
                    out.push(value.clone());
                }
            }
        }
    }
    out
}

fn with_next_action(mut item: Map<String, Value>) -> Map<String, Value> {
    let needs = matches!(item.get("nextAction"), None | Some(Value::Null));
    if needs {
        let detail = item.get("detail").cloned().unwrap_or(Value::Null);
        item.insert("nextAction".to_owned(), detail);
    }
    item
}

/// `mergeWorkItems` over rich item values: same-key records collapse to
/// the actionable occurrence (relationships unioned), quality alerts fold
/// into their hold, a default `source` is stamped, and the result is
/// sorted with `compareWork`.
pub fn merge_work_items(items: Vec<Value>) -> Vec<Value> {
    let mut merged: Vec<Value> = Vec::new();
    let mut index: std::collections::BTreeMap<String, usize> = Default::default();
    for item in items {
        let Some(object) = item.as_object() else {
            continue;
        };
        let kind = if text(&item, "actionKind") == Some("override") {
            "override"
        } else {
            "record"
        };
        let key = format!(
            "{}:{}:{}",
            text(&item, "type").unwrap_or_default(),
            text(&item, "id").unwrap_or_default(),
            kind
        );
        match index.get(&key) {
            None => {
                index.insert(key, merged.len());
                merged.push(Value::Object(with_next_action(object.clone())));
            }
            Some(&at) => {
                let old = merged[at].clone();
                let actionable = if text(&old, "queue") == Some("todo") {
                    old.clone()
                } else if text(&item, "queue") == Some("todo") {
                    item.clone()
                } else if integer(&old, "updatedAt").unwrap_or_default()
                    >= integer(&item, "updatedAt").unwrap_or_default()
                {
                    old.clone()
                } else {
                    item.clone()
                };
                let relationships = dedup_relationships(&[&old, &item]);
                let mut object = actionable.as_object().cloned().unwrap_or_default();
                object.insert(
                    "relationships".to_owned(),
                    Value::Array(relationships),
                );
                merged[at] = Value::Object(with_next_action(object));
            }
        }
    }
    let hold_ids: Vec<String> = merged
        .iter()
        .filter(|item| text(item, "type") == Some("quality_hold"))
        .filter_map(|item| text(item, "id").map(str::to_owned))
        .collect();
    let alerts: Vec<Value> = merged
        .iter()
        .filter(|item| text(item, "type") == Some("quality_alert"))
        .cloned()
        .collect();
    for alert in &alerts {
        let hold_id = alert_hold_id(alert);
        let Some(hold_at) = merged.iter().position(|item| {
            text(item, "type") == Some("quality_hold") && text(item, "id") == Some(&hold_id)
        }) else {
            continue;
        };
        if text(&merged[hold_at], "queue") == Some("completed") {
            continue;
        }
        let alert_next = alert
            .get("nextAction")
            .filter(|value| !value.is_null())
            .cloned()
            .unwrap_or_else(|| {
                alert.get("detail").cloned().unwrap_or(Value::Null)
            });
        let related = json!({
            "id": alert.get("id").cloned().unwrap_or(Value::Null),
            "title": alert.get("title").cloned().unwrap_or(Value::Null),
            "nextAction": alert_next.clone(),
            "completed": text(alert, "queue") == Some("completed"),
        });
        let promote = is_my_action(alert) && !is_my_action(&merged[hold_at]);
        let relationships = dedup_relationships(&[&merged[hold_at].clone(), alert]);
        let hold = merged[hold_at].as_object_mut().expect("hold object");
        let mut related_alerts = hold
            .get("relatedAlerts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        related_alerts.push(related);
        hold.insert("relatedAlerts".to_owned(), Value::Array(related_alerts));
        hold.insert("relationships".to_owned(), Value::Array(relationships));
        if promote {
            hold.insert("canAct".to_owned(), Value::Bool(true));
            hold.insert("queue".to_owned(), json!("todo"));
            hold.insert("actionKind".to_owned(), json!("work"));
            hold.insert("nextAction".to_owned(), alert_next);
        }
    }
    let mut values: Vec<Value> = merged;
    // Alerts folded into a non-completed hold are removed; alerts whose
    // hold is completed (not promoted) stay. A promoted hold is todo, so
    // its alerts drop; a hold still open drops its alerts too.
    let completed_holds: std::collections::BTreeSet<String> = values
        .iter()
        .filter(|item| {
            text(item, "type") == Some("quality_hold") && text(item, "queue") == Some("completed")
        })
        .filter_map(|item| text(item, "id").map(str::to_owned))
        .collect();
    values.retain(|item| {
        if text(item, "type") != Some("quality_alert") {
            return true;
        }
        let hold_id = alert_hold_id(item);
        !hold_ids.iter().any(|id| id == &hold_id) || completed_holds.contains(&hold_id)
    });
    for item in &mut values {
        let Some(object) = item.as_object_mut() else {
            continue;
        };
        if matches!(object.get("source"), None | Some(Value::Null)) {
            let kind = object
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let mut source = Map::new();
            source.insert("kind".to_owned(), json!(kind.clone()));
            source.insert(
                "id".to_owned(),
                object.get("id").cloned().unwrap_or(Value::Null),
            );
            source.insert(
                "href".to_owned(),
                object.get("href").cloned().unwrap_or(Value::Null),
            );
            source.insert("label".to_owned(), json!(source_record_label(&kind)));
            if let Some(version) = object
                .get("flow")
                .and_then(|flow| flow.get("recordVersion"))
                .filter(|value| !value.is_null())
            {
                source.insert("version".to_owned(), version.clone());
            }
            object.insert("source".to_owned(), Value::Object(source));
        }
    }
    values.sort_by(compare_work);
    values
}

fn alert_hold_id(alert: &Value) -> String {
    if let Some(id) = alert
        .get("source")
        .and_then(|source| source.get("id"))
        .and_then(Value::as_str)
    {
        return id.to_owned();
    }
    text(alert, "href")
        .and_then(|href| href.rsplit('/').next())
        .unwrap_or_default()
        .to_owned()
}

/// `nextWorkSteps`: my actions, most overdue first, capped at three.
pub fn next_work_steps(items: &[Value], now: i64) -> Vec<Value> {
    let mut mine: Vec<Value> = items.iter().filter(|item| is_my_action(item)).cloned().collect();
    mine.sort_by(|a, b| {
        let overdue = |item: &Value| match integer(item, "dueAt") {
            Some(due) if due != 0 && due < now => 1,
            _ => 0,
        };
        overdue(b)
            .cmp(&overdue(a))
            .then_with(|| {
                integer(a, "dueAt")
                    .unwrap_or(i64::MAX)
                    .cmp(&integer(b, "dueAt").unwrap_or(i64::MAX))
            })
            .then_with(|| {
                integer(b, "updatedAt")
                    .unwrap_or_default()
                    .cmp(&integer(a, "updatedAt").unwrap_or_default())
            })
            .then_with(|| {
                text(a, "id")
                    .unwrap_or_default()
                    .cmp(text(b, "id").unwrap_or_default())
            })
    });
    mine.truncate(3);
    mine
}

/// `selfServiceHref` catalogue paths.
pub fn self_service_href(base: &str, kind: &str) -> Option<String> {
    let path = match kind {
        "shifts" => "/people/roster?view=mine",
        "leave" => "/leave",
        "overtime" => "/overtime",
        "purchase_request" => "/requests/new?kind=purchase",
        _ => return None,
    };
    Some(format!("{base}{path}"))
}

fn creation_label(kind: &str) -> &'static str {
    match kind {
        "expense" => "Expense claim",
        "service_request" => "Service request",
        "equipment_request" => "Equipment request",
        "purchase_request" => "Purchase request",
        "leave" => "Leave request",
        "conversation" => "Start from a conversation",
        "task" => "Task",
        "overtime" => "Overtime",
        "stock_count" => "Stock count",
        "transfer" => "Warehouse transfer",
        _ => "",
    }
}

/// Expands capability kinds into the retained `WorkCreation` wire entries
/// (`{kind, label, href}`), applying the adapter's Expense purchase gate:
/// an unavailable Expense capability removes the `expense` entry.
pub fn expand_capabilities(
    base: &str,
    facts: &WorkCapabilitiesFact,
    expense_allowed: bool,
) -> Value {
    let creation: Vec<Value> = facts
        .creation
        .iter()
        .filter(|kind| expense_allowed || kind.as_str() != "expense")
        .map(|kind| {
            let href = self_service_href(base, kind)
                .unwrap_or_else(|| {
                    if kind == "conversation" {
                        format!("{base}/home")
                    } else {
                        format!("{base}/work?new={kind}")
                    }
                });
            json!({"kind": kind, "label": creation_label(kind), "href": href})
        })
        .collect();
    json!({
        "creation": creation,
        "teamQueue": facts.team_queue,
        "rosterAccess": facts.roster_access,
        "unavailable": facts.unavailable,
    })
}

struct CatalogueCard {
    id: &'static str,
    title: &'static str,
    kind: Option<&'static str>,
    new_kind: Option<&'static str>,
    sources: &'static [&'static str],
}

const CATALOGUE: &[CatalogueCard] = &[
    CatalogueCard { id: "tasks", title: "Tasks", kind: Some("staff_task"), new_kind: Some("task"), sources: &["Tasks"] },
    CatalogueCard { id: "expenses", title: "Expense claims", kind: Some("expense"), new_kind: Some("expense"), sources: &["Expense claims"] },
    CatalogueCard { id: "shifts", title: "My shifts", kind: None, new_kind: None, sources: &["Schedule"] },
    CatalogueCard { id: "overtime", title: "Overtime", kind: Some("overtime"), new_kind: Some("overtime"), sources: &["Overtime"] },
    CatalogueCard { id: "leave", title: "My leave", kind: Some("leave"), new_kind: Some("leave"), sources: &["Leave requests"] },
    CatalogueCard { id: "services", title: "Service requests", kind: Some("service_request"), new_kind: Some("service_request"), sources: &["Employee requests"] },
    CatalogueCard { id: "equipment", title: "Equipment requests", kind: Some("equipment_request"), new_kind: Some("equipment_request"), sources: &["Employee requests"] },
    CatalogueCard { id: "purchases", title: "Purchase requests", kind: Some("purchase_request"), new_kind: Some("purchase_request"), sources: &["Employee requests"] },
    CatalogueCard { id: "approvals", title: "Approvals", kind: None, new_kind: None, sources: &["Tasks", "Expense claims", "Leave requests", "Employee requests", "Stock counts", "Warehouse transfers"] },
    CatalogueCard { id: "team", title: "Team queue", kind: None, new_kind: None, sources: &["Employee requests", "Team coverage"] },
    CatalogueCard { id: "counts", title: "Stock counts", kind: Some("stock_count"), new_kind: Some("stock_count"), sources: &["Stock counts"] },
    CatalogueCard { id: "transfers", title: "Warehouse transfers", kind: Some("transfer"), new_kind: Some("transfer"), sources: &["Warehouse transfers"] },
];

/// `buildWorkCards` over already-merged items.
pub fn build_work_cards(
    base: &str,
    items: &[Value],
    unavailable_sources: &[String],
    capabilities: &Value,
) -> Vec<Value> {
    let team_queue = capabilities.get("teamQueue") == Some(&Value::Bool(true));
    let roster_access = capabilities.get("rosterAccess") == Some(&Value::Bool(true));
    let mut unavailable: std::collections::BTreeSet<String> = unavailable_sources.iter().cloned().collect();
    if let Some(labels) = capabilities.get("unavailable").and_then(Value::as_array) {
        for label in labels {
            if let Some(label) = label.as_str() {
                unavailable.insert(label.to_owned());
            }
        }
    }
    let mut cards = Vec::new();
    for card in CATALOGUE {
        let matches: Vec<&Value> = items
            .iter()
            .filter(|item| {
                if card.id == "shifts" {
                    false
                } else if let Some(kind) = card.kind {
                    text(item, "type") == Some(kind)
                } else if card.id == "approvals" {
                    is_approval_action(item)
                } else {
                    item.get("relationships")
                        .and_then(Value::as_array)
                        .is_some_and(|values| values.iter().any(|value| value == "team"))
                }
            })
            .collect();
        let create = capabilities
            .get("creation")
            .and_then(Value::as_array)
            .and_then(|entries| {
                entries.iter().find(|entry| {
                    text(entry, "kind") == card.new_kind
                        || (card.id == "tasks" && text(entry, "kind") == Some("conversation"))
                })
            })
            .cloned()
            .unwrap_or(Value::Null);
        let visible = if card.id == "shifts" {
            roster_access
        } else if card.id == "team" {
            team_queue
        } else {
            !create.is_null() || !matches.is_empty()
        };
        if !visible {
            continue;
        }
        let incomplete = card.id != "shifts"
            && card
                .sources
                .iter()
                .any(|source| unavailable.contains(*source));
        let href = if ["shifts", "leave", "overtime"].contains(&card.id) {
            self_service_href(base, card.id).unwrap_or_default()
        } else if card.id == "approvals" {
            format!("{base}/work?view=approvals")
        } else if let Some(kind) = card.kind {
            format!("{base}/work?type={kind}&queue=all#work-results")
        } else {
            let responsibility = if card.id == "approvals" { "approval" } else { "team" };
            let queue = if card.id == "approvals" { "todo" } else { "all" };
            format!("{base}/work?responsibility={responsibility}&queue={queue}#work-results")
        };
        let count = |queue: &str| {
            if incomplete {
                Value::Null
            } else {
                json!(matches.iter().filter(|item| text(item, "queue") == Some(queue)).count())
            }
        };
        cards.push(json!({
            "id": card.id,
            "title": card.title,
            "icon": card.id,
            "href": href,
            "create": create,
            "toDo": count("todo"),
            "waiting": count("waiting"),
            "blocked": matches.iter().filter(|item| {
                matches!(item.get("blocker"), Some(value) if !value.is_null())
            }).count(),
            "incomplete": incomplete,
        }));
    }
    cards
}

/// `buildDestinationCards`: only registered shortcut destinations, in
/// navigation-search order.
pub fn build_destination_cards(destinations: &[WorkDestinationFact]) -> Vec<Value> {
    destinations
        .iter()
        .filter(|destination| SHORTCUT_DESTINATIONS.contains(&destination.id.as_str()))
        .map(|destination| {
            let mut card = Map::new();
            card.insert("id".to_owned(), json!(destination.id));
            card.insert("title".to_owned(), json!(destination.label));
            card.insert("icon".to_owned(), json!(destination.id));
            card.insert("href".to_owned(), json!(destination.href));
            if let Some(objective) = &destination.objective {
                card.insert("objective".to_owned(), json!(objective));
            }
            card.insert("destination".to_owned(), Value::Bool(true));
            card.insert("create".to_owned(), Value::Null);
            card.insert("toDo".to_owned(), Value::Null);
            card.insert("waiting".to_owned(), Value::Null);
            card.insert("blocked".to_owned(), json!(0));
            card.insert("incomplete".to_owned(), Value::Bool(false));
            Value::Object(card)
        })
        .collect()
}

/// `workMatchesView` for the ten retained views.
pub fn work_matches_view(item: &Value, view: &str) -> bool {
    let relationships = item.get("relationships").and_then(Value::as_array);
    let has = |name: &str| {
        relationships.is_some_and(|values| values.iter().any(|value| value == name))
    };
    match view {
        "routing" => {
            item.get("flow").is_some_and(|flow| {
                flow.get("canManage") == Some(&Value::Bool(true))
                    && flow.get("current").is_some_and(|current| !current.is_null())
                    && matches!(flow.get("blocker"), Some(value) if !value.is_null())
            })
        }
        "actions" => is_my_action(item),
        "approvals" => is_approval_action(item),
        "tracking" => {
            has("requested")
                || (text(item, "queue") == Some("waiting")
                    && relationships.is_some_and(|values| {
                        values.iter().any(|value| value != "team")
                    }))
        }
        "for-me" => false,
        "waiting" => {
            text(item, "queue") == Some("waiting")
                && relationships
                    .is_some_and(|values| values.iter().any(|value| value != "team"))
        }
        "requests" => has("requested"),
        "team" => {
            text(item, "queue") != Some("completed")
                && (text(item, "category") == Some("setup") || has("team"))
        }
        "completed" => text(item, "queue") == Some("completed"),
        _ => true,
    }
}

/// `workInView`: matching rows sorted with `compareWork`.
pub fn work_in_view(items: &[Value], view: &str) -> Vec<Value> {
    let mut selected: Vec<Value> = items
        .iter()
        .filter(|item| work_matches_view(item, view))
        .cloned()
        .collect();
    selected.sort_by(|a, b| compare_work(a, b));
    selected
}

fn work_matches_type(item: &Value, kind: &str) -> bool {
    kind == "all"
        || text(item, "type") == Some(kind)
        || (kind == "quality_alert"
            && text(item, "type") == Some("quality_hold")
            && item
                .get("relatedAlerts")
                .and_then(Value::as_array)
                .is_some_and(|alerts| !alerts.is_empty()))
}

/// `filterWork` with the retained queue/type/search/responsibility rules.
pub fn filter_work(
    items: &[Value],
    queue: &str,
    kind: &str,
    q: &str,
    responsibility: &str,
) -> Vec<Value> {
    let needle = q.to_lowercase();
    items
        .iter()
        .filter(|item| {
            (queue == "all" || text(item, "queue") == Some(queue))
                && work_matches_type(item, kind)
                && (responsibility == "all"
                    || item
                        .get("relationships")
                        .and_then(Value::as_array)
                        .is_some_and(|values| {
                            values
                                .iter()
                                .any(|value| value.as_str() == Some(responsibility))
                        }))
                && {
                    let mut haystack = format!(
                        "{} {} {} ",
                        text(item, "title").unwrap_or_default(),
                        text(item, "detail").unwrap_or_default(),
                        text(item, "status").unwrap_or_default()
                    );
                    if let Some(alerts) = item.get("relatedAlerts").and_then(Value::as_array) {
                        for alert in alerts {
                            haystack.push_str(&format!(
                                "{} {} ",
                                text(alert, "title").unwrap_or_default(),
                                text(alert, "nextAction").unwrap_or_default()
                            ));
                        }
                    }
                    haystack.to_lowercase().contains(&needle)
                }
        })
        .cloned()
        .collect()
}

/// Registered view ids in retained order.
pub const WORK_VIEWS: [&str; 10] = [
    "actions", "approvals", "tracking", "team", "for-me", "completed", "waiting", "requests",
    "all", "routing",
];

/// `projectWorkPage`: counts cover the complete snapshot; only the
/// requested 30-row page leaves the server.
pub fn project_work_page(summary: Value, query: &WorkPageQuery) -> Value {
    let items = summary
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let matching = filter_work(&items, "all", &query.kind, &query.q, &query.responsibility);
    let view_items: Vec<Value> = if query.view == "legacy" {
        matching
            .iter()
            .filter(|item| {
                query.queue == "all" || text(item, "queue") == Some(&query.queue)
            })
            .cloned()
            .collect()
    } else {
        matching.clone()
    };
    let effective_view = if query.view == "tracking" && query.tracking == "completed" {
        "completed"
    } else {
        query.view.as_str()
    };
    let selected: Vec<Value> = work_in_view(&view_items, effective_view)
        .into_iter()
        .filter(|item| {
            query.view != "tracking"
                || query.tracking.is_empty()
                || query.tracking == "all"
                || work_matches_view(item, &query.tracking)
        })
        .collect();
    let offset = if selected.is_empty() {
        0
    } else if query.offset > 0 {
        let last_page = ((selected.len() - 1) / WORK_PAGE_SIZE) * WORK_PAGE_SIZE;
        usize::try_from(query.offset)
            .unwrap_or(usize::MAX)
            .min(last_page)
    } else {
        0
    };
    let page: Vec<Value> = selected
        .iter()
        .skip(offset)
        .take(WORK_PAGE_SIZE)
        .cloned()
        .collect();
    let unavailable_sources = summary
        .get("unavailableSources")
        .and_then(Value::as_array)
        .map(|values| values.len())
        .unwrap_or_default();
    let capability_unavailable = summary
        .get("capabilities")
        .and_then(|capabilities| capabilities.get("unavailable"))
        .and_then(Value::as_array)
        .map(|values| values.len())
        .unwrap_or_default();
    let action_count = if unavailable_sources > 0 || capability_unavailable > 0 {
        Value::Null
    } else {
        json!(items.iter().filter(|item| is_my_action(item)).count())
    };
    let view_counts: Map<String, Value> = WORK_VIEWS
        .iter()
        .map(|view| {
            (
                (*view).to_owned(),
                json!(matching
                    .iter()
                    .filter(|item| work_matches_view(item, view))
                    .count()),
            )
        })
        .collect();
    let mut relationships: Vec<Value> = Vec::new();
    for item in &items {
        if let Some(values) = item.get("relationships").and_then(Value::as_array) {
            for value in values {
                if !relationships.iter().any(|seen| seen == value) {
                    relationships.push(value.clone());
                }
            }
        }
    }
    let mut available_types: Vec<Value> = Vec::new();
    for item in &items {
        let mut kinds = vec![text(item, "type").unwrap_or_default().to_owned()];
        if text(item, "type") == Some("quality_hold")
            && item
                .get("relatedAlerts")
                .and_then(Value::as_array)
                .is_some_and(|alerts| !alerts.is_empty())
        {
            kinds.push("quality_alert".to_owned());
        }
        for kind in kinds {
            let value = json!(kind);
            if !available_types.iter().any(|seen| seen == &value) {
                available_types.push(value);
            }
        }
    }
    let mut out = summary.as_object().cloned().unwrap_or_default();
    out.insert("items".to_owned(), Value::Array(page));
    out.insert(
        "list".to_owned(),
        json!({
            "offset": offset,
            "total": selected.len(),
            "hasMore": offset + WORK_PAGE_SIZE < selected.len(),
        }),
    );
    out.insert("actionCount".to_owned(), action_count);
    out.insert("viewCounts".to_owned(), Value::Object(view_counts));
    out.insert("relationships".to_owned(), Value::Array(relationships));
    out.insert("availableTypes".to_owned(), Value::Array(available_types));
    Value::Object(out)
}

/// Inputs of `getWorkSummary` after composition resolved every port.
pub struct WorkSummaryAssembly {
    pub workspace_base: String,
    pub items: Vec<Value>,
    pub unavailable_sources: Vec<String>,
    pub capabilities: WorkCapabilitiesFact,
    pub expense_allowed: bool,
    pub preferences: Result<WorkCardPreferences, ()>,
    pub destinations: Vec<WorkDestinationFact>,
    pub now: i64,
}

/// `getWorkSummary`: snapshot spread, card-projection spread (saved
/// preferences, capabilities, cards), then `generatedAt`/`nextSteps`.
/// A failed preference read degrades to an empty pin set flagged
/// `preferencesUnavailable`, exactly as the retained `.catch` branch.
pub fn assemble_work_summary(input: WorkSummaryAssembly) -> Value {
    let merged = merge_work_items(input.items);
    let capabilities = expand_capabilities(
        &input.workspace_base,
        &input.capabilities,
        input.expense_allowed,
    );
    let mut cards = build_work_cards(
        &input.workspace_base,
        &merged,
        &input.unavailable_sources,
        &capabilities,
    );
    cards.extend(build_destination_cards(&input.destinations));
    let (preferences, preferences_unavailable) = match &input.preferences {
        Ok(saved) => (saved.clone(), false),
        Err(()) => (
            WorkCardPreferences {
                pinned_ids: None,
                version: 0,
            },
            true,
        ),
    };
    json!({
        "items": merged.clone(),
        "unavailableSources": input.unavailable_sources,
        "preferences": {
            "pinnedIds": preferences.pinned_ids,
            "version": preferences.version,
        },
        "preferencesUnavailable": preferences_unavailable,
        "capabilities": capabilities,
        "cards": cards,
        "generatedAt": input.now,
        "nextSteps": next_work_steps(&merged, input.now),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, id: &str, queue: &str) -> Value {
        json!({
            "id": id, "type": kind, "title": format!("{kind} {id}"),
            "detail": "detail", "href": format!("/holdings/acme/{kind}/{id}"),
            "status": "open", "updatedAt": 10, "queue": queue,
            "relationships": ["requested"],
        })
    }

    fn capabilities() -> WorkCapabilitiesFact {
        WorkCapabilitiesFact {
            creation: vec!["expense".into(), "task".into(), "leave".into()],
            team_queue: true,
            roster_access: true,
            unavailable: Vec::new(),
        }
    }

    #[test]
    fn merge_collapses_duplicates_to_the_actionable_row() {
        let mut waiting = item("expense", "e1", "waiting");
        waiting["relationships"] = json!(["requested"]);
        let mut todo = item("expense", "e1", "todo");
        todo["relationships"] = json!(["approval"]);
        todo["detail"] = json!("newer");
        let merged = merge_work_items(vec![waiting, todo]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0]["queue"], "todo");
        assert_eq!(merged[0]["nextAction"], "newer");
        assert_eq!(merged[0]["relationships"], json!(["requested", "approval"]));
        assert_eq!(merged[0]["source"]["kind"], "expense");
        assert_eq!(merged[0]["source"]["label"], "Expense");
    }

    #[test]
    fn merge_folds_quality_alerts_into_their_hold() {
        let hold = item("quality_hold", "h1", "waiting");
        let mut alert = item("quality_alert", "a1", "todo");
        alert["href"] = json!("/holdings/acme/quality/h1");
        let merged = merge_work_items(vec![hold, alert]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0]["type"], "quality_hold");
        assert_eq!(merged[0]["queue"], "todo");
        assert_eq!(merged[0]["relatedAlerts"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn next_steps_put_overdue_first_and_cap_at_three() {
        let mut a = item("expense", "a", "todo");
        a["dueAt"] = json!(5);
        let b = item("expense", "b", "todo");
        let mut c = item("expense", "c", "todo");
        c["updatedAt"] = json!(99);
        let d = item("expense", "d", "todo");
        let steps = next_work_steps(&[b, d, c, a], 10);
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0]["id"], "a");
    }

    #[test]
    fn cards_reflect_creation_visibility_and_counts() {
        let base = "/holdings/acme";
        let caps = expand_capabilities(base, &capabilities(), true);
        let cards = build_work_cards(
            base,
            &[item("expense", "e1", "todo"), item("expense", "e2", "waiting")],
            &[],
            &caps,
        );
        let ids: Vec<&str> = cards.iter().filter_map(|card| text(card, "id")).collect();
        assert!(ids.contains(&"expenses"));
        assert!(ids.contains(&"shifts"));
        assert!(ids.contains(&"team"));
        let expenses = cards.iter().find(|card| text(card, "id") == Some("expenses")).unwrap();
        assert_eq!(expenses["toDo"], 1);
        assert_eq!(expenses["waiting"], 1);
        assert_eq!(expenses["href"], "/holdings/acme/work?type=expense&queue=all#work-results");
        assert_eq!(expenses["create"]["kind"], "expense");
    }

    #[test]
    fn expense_gate_removes_the_expense_creation_entry() {
        let caps = expand_capabilities("/holdings/acme", &capabilities(), false);
        let kinds: Vec<&str> = caps["creation"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|entry| text(entry, "kind"))
            .collect();
        assert!(!kinds.contains(&"expense"));
        assert!(kinds.contains(&"task"));
        assert_eq!(
            caps["creation"][1]["href"],
            "/holdings/acme/leave"
        );
    }

    #[test]
    fn destination_cards_keep_only_registered_shortcuts() {
        let cards = build_destination_cards(&[
            WorkDestinationFact {
                id: "operations-stock".into(),
                label: "Stock".into(),
                href: "/holdings/acme/stock".into(),
                objective: Some("Check stock".into()),
            },
            WorkDestinationFact {
                id: "not-a-shortcut".into(),
                label: "Nope".into(),
                href: "/x".into(),
                objective: None,
            },
        ]);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0]["destination"], true);
        assert_eq!(cards[0]["objective"], "Check stock");
    }

    #[test]
    fn assembly_degrades_preferences_without_failing() {
        let summary = assemble_work_summary(WorkSummaryAssembly {
            workspace_base: "/holdings/acme".into(),
            items: vec![item("expense", "e1", "todo")],
            unavailable_sources: Vec::new(),
            capabilities: capabilities(),
            expense_allowed: true,
            preferences: Err(()),
            destinations: Vec::new(),
            now: 42,
        });
        assert_eq!(summary["preferences"]["version"], 0);
        assert_eq!(summary["preferences"]["pinnedIds"], Value::Null);
        assert_eq!(summary["preferencesUnavailable"], true);
        assert_eq!(summary["generatedAt"], 42);
        assert_eq!(summary["nextSteps"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn paged_projection_counts_views_and_clamps_offset() {
        let summary = assemble_work_summary(WorkSummaryAssembly {
            workspace_base: "/holdings/acme".into(),
            items: (0..35)
                .map(|index| item("expense", &format!("e{index}"), "todo"))
                .collect(),
            unavailable_sources: Vec::new(),
            capabilities: capabilities(),
            expense_allowed: true,
            preferences: Ok(WorkCardPreferences {
                pinned_ids: None,
                version: 1,
            }),
            destinations: Vec::new(),
            now: 1,
        });
        let page = project_work_page(
            summary,
            &WorkPageQuery {
                view: "actions".into(),
                queue: "todo".into(),
                kind: "all".into(),
                q: String::new(),
                responsibility: "all".into(),
                offset: 999,
                tracking: "all".into(),
            },
        );
        assert_eq!(page["list"]["total"], 35);
        assert_eq!(page["list"]["offset"], 30);
        assert_eq!(page["list"]["hasMore"], false);
        assert_eq!(page["items"].as_array().unwrap().len(), 5);
        assert_eq!(page["actionCount"], 35);
        assert_eq!(page["viewCounts"]["actions"], 35);
        assert_eq!(page["viewCounts"]["completed"], 0);
    }
}
