//! Collaboration-owned decisions. Source and IAM authority remain owner ports.
use erpx_platform_shared_server::public::record_source_contract::{
    SourceKind, SourceRecord, SourceReference,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Source families shown by the legacy Collaboration workspace. Field service
/// orders are served by the separate native Field collaboration surface, so
/// the retained read excludes them here and from its row lists.
pub const WORKSPACE_SOURCE_TYPES: [&str; 8] = [
    "commerce_order",
    "support_ticket",
    "staff_task",
    "pos_sale",
    "pms_record",
    "asset",
    "maintenance_plan",
    "maintenance_work",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RelationKind {
    Related,
    Duplicates,
    Blocks,
    DependsOn,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CardAction {
    Complete,
    Reassign,
    Cancel,
}
/// A routing decision only: this supplies no source or mutation authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriterPartition {
    NativeField,
    Legacy,
}
pub fn relation_partition(left: SourceKind, right: SourceKind) -> WriterPartition {
    if matches!(
        (left, right),
        (
            SourceKind::FieldServiceOrder,
            SourceKind::FieldServiceOrder | SourceKind::SupportTicket
        ) | (SourceKind::SupportTicket, SourceKind::FieldServiceOrder)
    ) {
        WriterPartition::NativeField
    } else {
        WriterPartition::Legacy
    }
}
pub fn card_partition(source: SourceKind) -> WriterPartition {
    if source == SourceKind::FieldServiceOrder {
        WriterPartition::NativeField
    } else {
        WriterPartition::Legacy
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CurrentRelation {
    pub id: String,
    pub version: i64,
    pub active: bool,
    pub left: SourceReference,
    pub right: SourceReference,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CurrentCard {
    pub id: String,
    pub version: i64,
    pub open: bool,
    pub owner_id: String,
    pub due_at: i64,
    pub owner_eligible: bool,
    pub source: SourceReference,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthorizedActor {
    pub user_id: String,
    pub company_id: String,
    pub can_review: bool,
}
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct Receipt {
    pub id: String,
    pub version: i64,
    pub status: &'static str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Change {
    CreateRelation {
        left: SourceReference,
        right: SourceReference,
        relation: RelationKind,
        reason: String,
    },
    RemoveRelation {
        id: String,
        expected_version: i64,
        reason: String,
    },
    CreateCard {
        source: SourceReference,
        title: String,
        owner_id: String,
        due_at: i64,
        reason: String,
    },
    ChangeCard {
        id: String,
        expected_version: i64,
        action: CardAction,
        owner_id: Option<String>,
        due_at: Option<i64>,
        evidence: Option<String>,
        reason: String,
    },
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OwnerPlan {
    CreateRelation {
        left: SourceRecord,
        right: SourceRecord,
        relation: RelationKind,
        reason: String,
    },
    RemoveRelation {
        current: CurrentRelation,
        reason: String,
    },
    CreateCard {
        source: SourceRecord,
        title: String,
        owner_id: String,
        due_at: i64,
        reason: String,
    },
    ChangeCard {
        current: CurrentCard,
        action: CardAction,
        owner_id: Option<String>,
        due_at: Option<i64>,
        evidence: Option<String>,
        reason: String,
    },
}
/// Exact owner result prepared before the Workflow ledger writes a receipt.
pub fn plan_receipt(
    key: &erpx_platform_shared_server::public::CommandKey,
    plan: &OwnerPlan,
) -> Result<Receipt, BusinessError> {
    let next = |version: i64| {
        version
            .checked_add(1)
            .filter(|v| version > 0 && *v <= 9_007_199_254_740_991)
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Conflict,
                    "COLLABORATION_SOURCE_CHANGED",
                    "The collaboration record changed. Refresh and retry.",
                )
            })
    };
    Ok(match plan {
        OwnerPlan::CreateRelation { .. } => Receipt {
            id: format!("record-relation-{}", key.as_str()),
            version: 1,
            status: "active",
        },
        OwnerPlan::RemoveRelation { current, .. } => Receipt {
            id: current.id.clone(),
            version: next(current.version)?,
            status: "removed",
        },
        OwnerPlan::CreateCard { .. } => Receipt {
            id: format!("action-card-{}", key.as_str()),
            version: 1,
            status: "open",
        },
        OwnerPlan::ChangeCard {
            current, action, ..
        } => Receipt {
            id: current.id.clone(),
            version: next(current.version)?,
            status: match action {
                CardAction::Complete => "completed",
                CardAction::Cancel => "cancelled",
                CardAction::Reassign => "open",
            },
        },
    })
}
pub fn js_trim(value: &str) -> &str {
    value.trim_matches(|c:char| matches!(c,'\u{0009}'..='\u{000d}'|'\u{0020}'|'\u{00a0}'|'\u{1680}'|'\u{2000}'..='\u{200a}'|'\u{2028}'|'\u{2029}'|'\u{202f}'|'\u{205f}'|'\u{3000}'|'\u{feff}'))
}
pub fn validate_text(value: &str, min: usize, max: usize) -> Result<(), BusinessError> {
    let n = js_trim(value).encode_utf16().count();
    if n < min || n > max {
        return Err(BusinessError::invalid(
            "COLLABORATION_INPUT_INVALID",
            "Provide a valid collaboration value.",
        ));
    }
    Ok(())
}
pub fn relation_sources(
    mut left: SourceRecord,
    mut right: SourceRecord,
    kind: RelationKind,
) -> Result<(SourceRecord, SourceRecord), BusinessError> {
    if left.company_id != right.company_id {
        return Err(BusinessError::invalid(
            "COLLABORATION_SCOPE_MISMATCH",
            "Both records must belong to the same Company.",
        ));
    }
    if left.kind == right.kind && left.id == right.id {
        return Err(BusinessError::invalid(
            "COLLABORATION_SELF_RELATION",
            "Choose two different records.",
        ));
    }
    if matches!(kind, RelationKind::Related | RelationKind::Duplicates) {
        let a = format!("{}:{}", left.kind.as_str(), left.id);
        let b = format!("{}:{}", right.kind.as_str(), right.id);
        if a.encode_utf16().cmp(b.encode_utf16()).is_gt() {
            std::mem::swap(&mut left, &mut right);
        }
    }
    Ok((left, right))
}
pub fn authorize_card_change(
    actor: &AuthorizedActor,
    card: &CurrentCard,
    action: CardAction,
    expected: i64,
) -> Result<(), BusinessError> {
    if action == CardAction::Complete && (card.owner_id != actor.user_id || !card.owner_eligible) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ACTION_CARD_OWNER_REQUIRED",
            "The assigned owner must complete this action.",
        ));
    }
    if action != CardAction::Complete && !actor.can_review {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ACTION_CARD_REVIEW_REQUIRED",
            "A reviewer must reassign or cancel this action.",
        ));
    }
    if !card.open || card.version != expected {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "ACTION_CARD_STATE_CHANGED",
            "Refresh the action card.",
        ));
    }
    Ok(())
}

/// Owner facts for the pure My actions contribution. These are display facts,
/// never a source witness or permission grant for a subsequent command.
#[derive(serde::Deserialize)]
pub struct ActionWorkInput {
    pub id: String,
    pub title: String,
    pub source_type: String,
    pub source_id: String,
    pub status: String,
    pub owner_id: String,
    pub created_by: String,
    pub owner_eligible: i64,
    pub due_at: i64,
    pub updated_at: i64,
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionWork {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub title: String,
    pub detail: String,
    pub href: &'static str,
    pub status: String,
    pub updated_at: i64,
    pub due_at: i64,
    pub queue: &'static str,
    pub can_act: bool,
    pub responsible_queue: &'static str,
    pub next_action: &'static str,
    pub blocker: Option<&'static str>,
    pub relationships: Vec<&'static str>,
}
pub fn action_work(row: &ActionWorkInput, user: &str, can_review: bool) -> ActionWork {
    let terminal = row.status != "open";
    let own = row.owner_id == user && row.owner_eligible > 0;
    ActionWork {
        id: row.id.clone(),
        kind: "collaboration_action",
        title: row.title.clone(),
        detail: format!("{} · {}", row.source_type, row.source_id),
        // Native field cards link to the field surface, matching the native
        // notification target; legacy cards keep the retained `/collaboration`
        // href from `collaborationActionWork`.
        href: if row.source_type == "field_service_order" {
            "/field-service/collaboration"
        } else {
            "/collaboration"
        },
        status: row.status.clone(),
        updated_at: row.updated_at,
        due_at: row.due_at,
        queue: if terminal {
            "completed"
        } else if own || can_review {
            "todo"
        } else {
            "waiting"
        },
        can_act: !terminal && (own || can_review),
        responsible_queue: "Assigned action owner",
        next_action: if own {
            "Complete with evidence"
        } else {
            "Review routing and source context"
        },
        blocker: if row.owner_eligible > 0 {
            None
        } else {
            Some("Assigned owner is no longer eligible; reviewer reassignment is required")
        },
        relationships: vec![if own {
            "assigned"
        } else if row.created_by == user {
            "requested"
        } else {
            "team"
        }],
    }
}

/// Header row of the retained `collaborationExport` CSV.
pub const EXPORT_HEADER: [&str; 16] = [
    "kind",
    "id",
    "status",
    "source_type",
    "source_id",
    "source_title",
    "target_type",
    "target_id",
    "target_title",
    "relation",
    "title",
    "owner_id",
    "owner_name",
    "due_at",
    "version",
    "reason",
];

/// The retained `csvCell`: quote every cell, double embedded quotes, and
/// prefix a formula-leading cell with an apostrophe (`= + @ -`, tab, CR).
pub fn csv_cell(value: &str) -> String {
    let prefix = if value.starts_with(['=', '+', '@', '-', '\t', '\r']) {
        "'"
    } else {
        ""
    };
    format!("\"{}{}\"", prefix, value.replace('"', "\"\""))
}

/// Lowercase hex SHA-256 of `content`, as returned by the retained export.
pub fn sha256_hex(content: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(content.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// JS `String(value)` for the scalar fields of a stored owner row: a missing
/// field reads `undefined` and a null reads `null`, matching the retained
/// export row construction. Non-scalar values cannot occur in a stored row.
pub fn js_value_string(value: Option<&serde_json::Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(serde_json::Value::Null) => "null".to_owned(),
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Number(number)) => number.to_string(),
        Some(serde_json::Value::Bool(flag)) => flag.to_string(),
        Some(other) => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// JS `String(value ?? "")`: a missing or null field reads as empty. Used
/// only where the retained export applies `?? ""` (the card owner name).
pub fn js_value_string_or_empty(value: Option<&serde_json::Value>) -> String {
    match value {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Number(number)) => number.to_string(),
        Some(serde_json::Value::Bool(flag)) => flag.to_string(),
        Some(other) => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// One visible relation prepared for the CSV export, with both resolved
/// source titles (the retained export re-reads each endpoint for visibility).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportRelationRow {
    pub id: String,
    pub status: String,
    pub left_kind: String,
    pub left_id: String,
    pub left_title: String,
    pub right_kind: String,
    pub right_id: String,
    pub right_title: String,
    pub relation: String,
    pub version: String,
    pub reason: String,
}

/// One visible action card prepared for the CSV export.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportCardRow {
    pub id: String,
    pub status: String,
    pub source_kind: String,
    pub source_id: String,
    pub source_title: String,
    pub title: String,
    pub owner_id: String,
    pub owner_name: String,
    pub due_at: String,
    pub version: String,
}

/// Render the retained export content: the header plus every relation row,
/// then every card row, joined by CRLF with no trailing newline.
pub fn render_collaboration_export(
    relations: &[ExportRelationRow],
    cards: &[ExportCardRow],
) -> String {
    let mut rows: Vec<Vec<String>> =
        vec![EXPORT_HEADER.iter().map(|cell| (*cell).to_owned()).collect()];
    for relation in relations {
        rows.push(vec![
            "relation".to_owned(),
            relation.id.clone(),
            relation.status.clone(),
            relation.left_kind.clone(),
            relation.left_id.clone(),
            relation.left_title.clone(),
            relation.right_kind.clone(),
            relation.right_id.clone(),
            relation.right_title.clone(),
            relation.relation.clone(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            relation.version.clone(),
            relation.reason.clone(),
        ]);
    }
    for card in cards {
        rows.push(vec![
            "action_card".to_owned(),
            card.id.clone(),
            card.status.clone(),
            card.source_kind.clone(),
            card.source_id.clone(),
            card.source_title.clone(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            card.title.clone(),
            card.owner_id.clone(),
            card.owner_name.clone(),
            card.due_at.clone(),
            card.version.clone(),
            String::new(),
        ]);
    }
    rows.iter()
        .map(|row| {
            row.iter()
                .map(|cell| csv_cell(cell))
                .collect::<Vec<_>>()
                .join(",")
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}

/// The retained export result stored on the `collaboration.export` receipt:
/// command id, format, data-row count, rendered content and its SHA-256.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollaborationExportData {
    pub command_id: String,
    pub format: String,
    pub rows: usize,
    pub content: String,
    pub sha256: String,
}

impl CollaborationExportData {
    pub fn new(
        command_id: impl Into<String>,
        relations: &[ExportRelationRow],
        cards: &[ExportCardRow],
    ) -> Self {
        let content = render_collaboration_export(relations, cards);
        let sha256 = sha256_hex(&content);
        Self {
            command_id: command_id.into(),
            format: "csv".to_owned(),
            rows: relations.len() + cards.len(),
            content,
            sha256,
        }
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;
    use serde_json::json;

    fn relation() -> ExportRelationRow {
        ExportRelationRow {
            id: "rel-1".into(),
            status: "active".into(),
            left_kind: "support_ticket".into(),
            left_id: "ticket-1".into(),
            left_title: "Broken \"login\"".into(),
            right_kind: "commerce_order".into(),
            right_id: "order-1".into(),
            right_title: "=SUM(A1:A2)".into(),
            relation: "related".into(),
            version: "2".into(),
            reason: "Same customer".into(),
        }
    }

    fn card() -> ExportCardRow {
        ExportCardRow {
            id: "card-1".into(),
            status: "open".into(),
            source_kind: "support_ticket".into(),
            source_id: "ticket-1".into(),
            source_title: "Broken \"login\"".into(),
            title: "Call the customer".into(),
            owner_id: "user-2".into(),
            owner_name: String::new(),
            due_at: "1730000000000".into(),
            version: "1".into(),
        }
    }

    #[test]
    fn csv_cells_quote_escape_and_neutralise_formulas() {
        assert_eq!(csv_cell("plain"), "\"plain\"");
        assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_cell(""), "\"\"");
        for leading in ["=1+1", "+cmd", "@x", "-2+3", "\t=x", "\rx"] {
            assert_eq!(csv_cell(leading), format!("\"'{leading}\""));
        }
        assert_eq!(csv_cell("a-b"), "\"a-b\"");
    }

    #[test]
    fn js_stringification_matches_the_retained_rows() {
        assert_eq!(js_value_string(None), "undefined");
        assert_eq!(js_value_string(Some(&json!(null))), "null");
        assert_eq!(js_value_string(Some(&json!("text"))), "text");
        assert_eq!(js_value_string(Some(&json!(42))), "42");
        assert_eq!(js_value_string(Some(&json!(true))), "true");
        assert_eq!(js_value_string_or_empty(None), "");
        assert_eq!(js_value_string_or_empty(Some(&json!(null))), "");
        assert_eq!(js_value_string_or_empty(Some(&json!("Two"))), "Two");
    }

    #[test]
    fn export_render_is_the_retained_header_relations_then_cards() {
        let content = render_collaboration_export(&[relation()], &[card()]);
        let expected = concat!(
            "\"kind\",\"id\",\"status\",\"source_type\",\"source_id\",\"source_title\",",
            "\"target_type\",\"target_id\",\"target_title\",\"relation\",\"title\",",
            "\"owner_id\",\"owner_name\",\"due_at\",\"version\",\"reason\"\r\n",
            "\"relation\",\"rel-1\",\"active\",\"support_ticket\",\"ticket-1\",",
            "\"Broken \"\"login\"\"\",\"commerce_order\",\"order-1\",\"'=SUM(A1:A2)\",",
            "\"related\",\"\",\"\",\"\",\"\",\"2\",\"Same customer\"\r\n",
            "\"action_card\",\"card-1\",\"open\",\"support_ticket\",\"ticket-1\",",
            "\"Broken \"\"login\"\"\",\"\",\"\",\"\",\"\",\"Call the customer\",",
            "\"user-2\",\"\",\"1730000000000\",\"1\",\"\""
        );
        assert_eq!(content, expected);
        assert!(!content.ends_with('\n'));
    }

    #[test]
    fn export_data_counts_rows_and_hashes_the_content() {
        let data = CollaborationExportData::new(
            "collaboration-export-test-1",
            &[relation()],
            &[card()],
        );
        assert_eq!(data.command_id, "collaboration-export-test-1");
        assert_eq!(data.format, "csv");
        assert_eq!(data.rows, 2);
        assert_eq!(data.sha256, sha256_hex(&data.content));
        assert_eq!(
            serde_json::to_value(&data).unwrap()["commandId"],
            "collaboration-export-test-1"
        );
        // Empty workspace still exports the header row alone.
        let empty = CollaborationExportData::new("collaboration-export-empty", &[], &[]);
        assert_eq!(empty.rows, 0);
        assert_eq!(empty.content.matches("\r\n").count(), 0);
        assert!(empty.content.starts_with("\"kind\",\"id\""));
    }

    #[test]
    fn sha256_hex_matches_the_known_vector() {
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}

#[cfg(test)]
mod action_work_tests {
    use super::*;

    fn input(source_type: &str) -> ActionWorkInput {
        ActionWorkInput {
            id: "card-1".into(),
            title: "Call the customer".into(),
            source_type: source_type.into(),
            source_id: "ticket-1".into(),
            status: "open".into(),
            owner_id: "user-1".into(),
            created_by: "user-2".into(),
            owner_eligible: 1,
            due_at: 1730000000000,
            updated_at: 1720000000000,
        }
    }

    #[test]
    fn legacy_action_work_keeps_the_retained_collaboration_href() {
        // Retained `collaborationActionWork` always links legacy cards to
        // `/collaboration`, whatever the (non-field) source type.
        for source_type in ["support_ticket", "commerce_order"] {
            let row = input(source_type);
            assert_eq!(
                serde_json::to_value(action_work(&row, "user-1", false)).unwrap(),
                serde_json::json!({
                    "id": "card-1",
                    "type": "collaboration_action",
                    "title": "Call the customer",
                    "detail": format!("{source_type} · ticket-1"),
                    "href": "/collaboration",
                    "status": "open",
                    "updatedAt": 1720000000000_i64,
                    "dueAt": 1730000000000_i64,
                    "queue": "todo",
                    "canAct": true,
                    "responsibleQueue": "Assigned action owner",
                    "nextAction": "Complete with evidence",
                    "blocker": null,
                    "relationships": ["assigned"],
                })
            );
        }
    }

    #[test]
    fn field_action_work_keeps_the_native_field_href() {
        // Native field cards are owned by the field surface, whose retained
        // notification target is `/field-service/collaboration`.
        let work = action_work(&input("field_service_order"), "user-1", false);
        assert_eq!(work.href, "/field-service/collaboration");
        assert_eq!(work.detail, "field_service_order · ticket-1");
        assert_eq!(work.queue, "todo");
        assert!(work.can_act);
    }

    #[test]
    fn ineligible_legacy_action_work_waits_with_the_retained_blocker() {
        let mut row = input("support_ticket");
        row.owner_eligible = 0;
        row.created_by = "user-1".into();
        let work = action_work(&row, "user-1", false);
        assert_eq!(work.href, "/collaboration");
        assert_eq!(work.queue, "waiting");
        assert!(!work.can_act);
        assert_eq!(work.next_action, "Review routing and source context");
        assert_eq!(
            work.blocker,
            Some("Assigned owner is no longer eligible; reviewer reassignment is required")
        );
        assert_eq!(work.relationships, vec!["requested"]);
    }
}
