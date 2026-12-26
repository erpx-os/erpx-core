//! Pure query contract and projection for the R3 page-layout read. No SQL and
//! no I/O live here: the owner reader supplies rows, composition supplies the
//! scope and widget allow-list, and this layer renders the exact retained
//! `LayoutSnapshot` wire value.

use crate::adapters::page_layouts_read::{PageLayoutRow, select_layouts};
use crate::domain::page_layouts::{
    PageLayoutAction, PageLayoutInput, decode_layout, is_configurable_page, layout_snapshot_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeSet;

/// All facts the owner needs to execute the retained read. `company`, `user`
/// and `base` are the exact bind values of the retired TypeScript statement;
/// `allowed_widget_ids` and `can_publish` are composition-resolved authority
/// facts, never caller input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadQuery {
    pub company: String,
    pub page_key: String,
    pub user: String,
    pub base: String,
    pub allowed_widget_ids: BTreeSet<String>,
    pub can_publish: bool,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PAGE_LAYOUT_READ_INVALID",
        "Use one bounded page-layout read.",
    )
}

/// Bounded owner-scope identifier, identical shape to the other Work reads.
pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

/// Fail closed before any SQL is planned: the page key must be one owner
/// allow-list entry, scope identifiers must be bounded, and at least one widget
/// must be available to the current role (the retained 403 parity).
pub fn validate(query: &ReadQuery) -> Result<(), BusinessError> {
    if !valid_id(&query.company)
        || !valid_id(&query.user)
        || !is_configurable_page(&query.page_key)
        || query.page_key.chars().count() > 128
        || query.base.is_empty()
        || query.base.chars().count() > 200
        || query.allowed_widget_ids.iter().any(|id| !valid_id(id))
    {
        return Err(invalid());
    }
    if query.allowed_widget_ids.is_empty() {
        return Err(forbidden(
            "PAGE_LAYOUT_FORBIDDEN",
            "This page is unavailable for your current role.",
        ));
    }
    Ok(())
}

/// Project the owner rows into the exact retained `LayoutSnapshot`. Personal
/// and organization rows are selected by `owner_id`; versions come from the
/// rows, not from a decoded layout, and stored widgets outside the current
/// role's allow-list are dropped exactly as the retired reader did.
pub fn project_snapshot(rows: &[PageLayoutRow], query: &ReadQuery) -> Result<Value, BusinessError> {
    validate(query)?;
    let (personal_row, organization_row) = select_layouts(rows, &query.user);
    let version = personal_row.map_or(0, |row| row.version);
    let organization_version = organization_row.map_or(0, |row| row.version);
    let personal = decode_layout(
        personal_row.and_then(|row| row.layout_json.as_deref()),
        &query.allowed_widget_ids,
    )?;
    let organization = decode_layout(
        organization_row.and_then(|row| row.layout_json.as_deref()),
        &query.allowed_widget_ids,
    )?;
    Ok(layout_snapshot_json(
        personal.as_ref(),
        organization.as_ref(),
        version,
        organization_version,
        query.can_publish,
    ))
}

/// Guard binds captured from the verified work context at authority
/// resolution. They stage the retained in-transaction fences
/// (`workGuards`, `iamGuards`, assertion clear, publish recheck) on the
/// command connection; none are caller input. Absent IAM versions bind
/// null exactly as the retained `?? null` branches; an absent HR
/// appointment version stages no HR assertion, as retained.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HoldingsGuardBinds {
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub queued_assignment_version: Option<i64>,
    pub identity_version: Option<i64>,
    pub emergency_until: Option<i64>,
    pub role_revision: Option<i64>,
    pub hr_appointment_version: Option<i64>,
}

/// All facts the owner needs to execute the retained Holding-scoped command.
/// `company`, `user`, `base` and `assignment` are the exact hash and bind
/// facts of the retained service; `allowed_widget_ids` and `can_publish` are
/// composition-resolved authority facts, never caller input. `guards` are
/// the captured work/IAM binds the command transaction revalidates.
/// `key` is the transport Idempotency-Key already fenced by the HTTP router.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandQuery {
    pub company: String,
    pub page_key: String,
    pub user: String,
    pub base: String,
    pub assignment: Option<String>,
    pub allowed_widget_ids: BTreeSet<String>,
    pub can_publish: bool,
    pub guards: HoldingsGuardBinds,
    pub key: String,
    pub input: PageLayoutInput,
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_LAYOUT_UNAVAILABLE",
        "The native Work layout is unavailable.",
    )
}

/// Pre-transaction command fence with the retained service's exact codes and
/// order: role widget fence, publish authority, required layout, widget
/// availability. Scope identifiers use the same bounds as the read fence.
pub fn validate_command(query: &CommandQuery) -> Result<(), BusinessError> {
    if !valid_id(&query.company)
        || !valid_id(&query.user)
        || !is_configurable_page(&query.page_key)
        || query.page_key.chars().count() > 128
        || query.base.is_empty()
        || query.base.chars().count() > 200
        || query
            .assignment
            .as_deref()
            .is_some_and(|assignment| !valid_id(assignment))
        || query.allowed_widget_ids.iter().any(|id| !valid_id(id))
        // The retained holdings branch always carries a work context with
        // an assignment and captured guard binds; without them the
        // in-transaction fences cannot be staged, so fail closed here.
        || query.assignment.is_none()
        || !valid_id(&query.guards.session_id)
        || query.guards.role.is_empty()
        || query.guards.role.chars().count() > 128
        || query.guards.role.chars().any(char::is_control)
        || query
            .guards
            .branch_id
            .as_deref()
            .is_some_and(|branch| !valid_id(branch))
        || query
            .guards
            .department_id
            .as_deref()
            .is_some_and(|department| !valid_id(department))
    {
        return Err(invalid());
    }
    if query.allowed_widget_ids.is_empty() {
        return Err(forbidden(
            "PAGE_LAYOUT_FORBIDDEN",
            "This page is unavailable for your current role.",
        ));
    }
    if query.input.action == PageLayoutAction::Publish && !query.can_publish {
        return Err(forbidden(
            "LAYOUT_PUBLISH_FORBIDDEN",
            "Company organization management is required to publish a layout.",
        ));
    }
    if query.input.action != PageLayoutAction::Reset && query.input.layout.is_none() {
        return Err(BusinessError::invalid(
            "LAYOUT_REQUIRED",
            "Provide a layout.",
        ));
    }
    if query.input.layout.as_ref().is_some_and(|layout| {
        layout
            .widgets
            .iter()
            .any(|widget| !query.allowed_widget_ids.contains(&widget.id))
    }) {
        return Err(forbidden(
            "WIDGET_UNAVAILABLE",
            "A widget is unavailable for your current role.",
        ));
    }
    Ok(())
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// The retained layout serialization: struct field order is the Zod schema
/// order (`schemaVersion`, `widgets`; then `id`, `columns`, `height`,
/// `hidden`), matching `JSON.stringify(parsed.layout)` byte for byte.
pub fn layout_json(layout: &crate::domain::page_layouts::PageLayout) -> String {
    serde_json::to_string(layout).unwrap_or_default()
}

/// Exact `JSON.stringify({user,company,base,pageKey,assignment,input})`
/// preimage of the retained service. Object key order is insertion order in
/// JavaScript, so it is assembled by hand here; an absent assignment is the
/// JavaScript `undefined` case and the key is omitted entirely.
pub fn hash_preimage(query: &CommandQuery) -> String {
    let action = match query.input.action {
        PageLayoutAction::Save => "save",
        PageLayoutAction::Reset => "reset",
        PageLayoutAction::Publish => "publish",
    };
    let layout = query
        .input
        .layout
        .as_ref()
        .map(layout_json)
        .unwrap_or_else(|| "null".to_owned());
    let mut preimage = String::from("{");
    preimage.push_str(&format!("\"user\":{},", json_string(&query.user)));
    preimage.push_str(&format!("\"company\":{},", json_string(&query.company)));
    preimage.push_str(&format!("\"base\":{},", json_string(&query.base)));
    preimage.push_str(&format!("\"pageKey\":{}", json_string(&query.page_key)));
    if let Some(assignment) = &query.assignment {
        preimage.push_str(&format!(",\"assignment\":{}", json_string(assignment)));
    }
    preimage.push_str(&format!(
        ",\"input\":{{\"action\":{},\"expectedVersion\":{},\"layout\":{}}}",
        json_string(action),
        query.input.expected_version,
        layout,
    ));
    preimage.push('}');
    preimage
}

/// Lowercase hex SHA-256 of [`hash_preimage`], identical to the retained
/// `createHash("sha256").update(JSON.stringify(...)).digest("hex")`.
pub fn command_hash(query: &CommandQuery) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(hash_preimage(query).as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Receipt replay with the retained projection applied again: the stored
/// snapshot is re-fenced to the caller's current widget allow-list and its
/// `canPublish` is replaced by the current fact. A stored value that is not
/// a snapshot object fails closed as unavailable.
pub fn replay_snapshot(
    result_json: &str,
    allowed_widget_ids: &BTreeSet<String>,
    can_publish: bool,
) -> Result<Value, BusinessError> {
    let mut replay: Value = serde_json::from_str(result_json).map_err(|_| unavailable())?;
    let object = replay.as_object_mut().ok_or_else(unavailable)?;
    if object.len() != 5
        || [
            "personal",
            "organization",
            "version",
            "organizationVersion",
            "canPublish",
        ]
        .iter()
        .any(|key| !object.contains_key(*key))
    {
        return Err(unavailable());
    }
    for side in ["personal", "organization"] {
        let filtered = match object.get(side) {
            Some(Value::Object(layout)) => {
                let widgets = layout
                    .get("widgets")
                    .and_then(Value::as_array)
                    .ok_or_else(unavailable)?;
                Value::Object({
                    let mut kept = layout.clone();
                    kept.insert(
                        "widgets".to_owned(),
                        Value::Array(
                            widgets
                                .iter()
                                .filter(|widget| {
                                    widget
                                        .get("id")
                                        .and_then(Value::as_str)
                                        .is_some_and(|id| allowed_widget_ids.contains(id))
                                })
                                .cloned()
                                .collect(),
                        ),
                    );
                    kept
                })
            }
            Some(Value::Null) | None => Value::Null,
            _ => return Err(unavailable()),
        };
        object.insert(side.to_owned(), filtered);
    }
    object.insert("canPublish".to_owned(), Value::Bool(can_publish));
    Ok(replay)
}

pub fn idempotency_conflict() -> BusinessError {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "Use the original command or a new key.",
    )
}

pub fn version_conflict() -> BusinessError {
    conflict(
        "VERSION_CONFLICT",
        "The saved layout changed. Reload the latest layout before saving.",
    )
}

/// Retained staged-guard denial: the `command_assertions` trigger raises
/// sqlstate `23514` when a work/IAM guard predicate is false, and the
/// retained command executor maps it to `WORK_CONTEXT_CHANGED`.
pub fn guard_denied() -> BusinessError {
    conflict(
        "WORK_CONTEXT_CHANGED",
        "Your access changed. Reload and review before retrying.",
    )
}

/// Retained in-transaction publish recheck (`application/page-layouts.ts`):
/// company authority lost between resolution and the command transaction.
pub fn publish_authority_changed() -> BusinessError {
    forbidden(
        "LAYOUT_PUBLISH_FORBIDDEN",
        "Your organization authority changed.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn query() -> ReadQuery {
        ReadQuery {
            company: "acme-co".into(),
            page_key: "people-directory".into(),
            user: "user-1".into(),
            base: "/holdings/acme/people".into(),
            allowed_widget_ids: BTreeSet::from(["w1".to_owned(), "w2".to_owned()]),
            can_publish: true,
        }
    }

    fn rows() -> Vec<PageLayoutRow> {
        vec![
            PageLayoutRow {
                owner_id: "organization".into(),
                layout_json: Some(
                    r#"{"schemaVersion":1,"widgets":[{"id":"w1","columns":6,"height":null,"hidden":false},{"id":"removed","columns":6,"height":null,"hidden":false}]}"#
                        .into(),
                ),
                version: 3,
            },
            PageLayoutRow {
                owner_id: "user-1".into(),
                layout_json: Some(
                    r#"{"schemaVersion":1,"widgets":[{"id":"w2","columns":12,"height":400,"hidden":true}]}"#
                        .into(),
                ),
                version: 2,
            },
        ]
    }

    #[test]
    fn projection_matches_the_retained_snapshot_wire_shape() {
        let value = project_snapshot(&rows(), &query()).unwrap();
        assert_eq!(
            value,
            json!({
                "personal": {"schemaVersion":1,"widgets":[{"id":"w2","columns":12,"height":400,"hidden":true}]},
                "organization": {"schemaVersion":1,"widgets":[{"id":"w1","columns":6,"height":null,"hidden":false}]},
                "version": 2,
                "organizationVersion": 3,
                "canPublish": true
            })
        );
        assert_eq!(value.as_object().unwrap().len(), 5);
    }

    #[test]
    fn missing_rows_fabricate_zero_versions_and_null_layouts() {
        let value = project_snapshot(&[], &query()).unwrap();
        assert_eq!(
            value,
            json!({"personal":null,"organization":null,"version":0,"organizationVersion":0,"canPublish":true})
        );
    }

    #[test]
    fn validation_fails_closed_on_scope_and_allow_list() {
        assert!(validate(&query()).is_ok());
        let mut bad = query();
        bad.page_key = "platform-home".into();
        assert_eq!(validate(&bad).unwrap_err().code, "PAGE_LAYOUT_READ_INVALID");
        let mut bad = query();
        bad.allowed_widget_ids.clear();
        let error = validate(&bad).unwrap_err();
        assert_eq!(error.code, "PAGE_LAYOUT_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(
            error.message,
            "This page is unavailable for your current role."
        );
        let mut bad = query();
        bad.user = "../bad".into();
        assert!(validate(&bad).is_err());
    }

    fn command_query() -> CommandQuery {
        use crate::domain::page_layouts::{
            LayoutItem, PageLayout, PageLayoutAction, PageLayoutInput,
        };
        CommandQuery {
            company: "acme-co".into(),
            page_key: "people-directory".into(),
            user: "user-1".into(),
            base: "/holdings/acme/people".into(),
            assignment: Some("assignment-1".into()),
            allowed_widget_ids: BTreeSet::from(["w1".to_owned(), "w2".to_owned()]),
            can_publish: true,
            guards: HoldingsGuardBinds {
                session_id: "session-1".into(),
                revision: 2,
                assignment_version: 3,
                role: "hr_admin".into(),
                branch_id: None,
                department_id: None,
                queued_assignment_version: Some(3),
                identity_version: Some(9),
                emergency_until: None,
                role_revision: Some(13),
                hr_appointment_version: None,
            },
            key: "wp-layout:save:1".into(),
            input: PageLayoutInput {
                action: PageLayoutAction::Save,
                expected_version: 2,
                layout: Some(PageLayout {
                    schema_version: 1,
                    widgets: vec![
                        LayoutItem {
                            id: "w1".into(),
                            columns: 6,
                            height: None,
                            hidden: false,
                        },
                        LayoutItem {
                            id: "w2".into(),
                            columns: 12,
                            height: Some(400),
                            hidden: true,
                        },
                    ],
                }),
            },
        }
    }

    #[test]
    fn hash_preimage_matches_javascript_stringify_order() {
        assert_eq!(
            hash_preimage(&command_query()),
            r#"{"user":"user-1","company":"acme-co","base":"/holdings/acme/people","pageKey":"people-directory","assignment":"assignment-1","input":{"action":"save","expectedVersion":2,"layout":{"schemaVersion":1,"widgets":[{"id":"w1","columns":6,"height":null,"hidden":false},{"id":"w2","columns":12,"height":400,"hidden":true}]}}}"#
        );
        let mut unassigned = command_query();
        unassigned.assignment = None;
        assert_eq!(
            hash_preimage(&unassigned),
            r#"{"user":"user-1","company":"acme-co","base":"/holdings/acme/people","pageKey":"people-directory","input":{"action":"save","expectedVersion":2,"layout":{"schemaVersion":1,"widgets":[{"id":"w1","columns":6,"height":null,"hidden":false},{"id":"w2","columns":12,"height":400,"hidden":true}]}}}"#
        );
        assert_eq!(command_hash(&command_query()).len(), 64);
        assert_ne!(command_hash(&command_query()), command_hash(&unassigned));
    }

    #[test]
    fn command_validation_uses_the_retained_codes_in_order() {
        use crate::domain::page_layouts::PageLayoutAction;
        assert!(validate_command(&command_query()).is_ok());
        let mut bad = command_query();
        bad.allowed_widget_ids.clear();
        assert_eq!(
            validate_command(&bad).unwrap_err().code,
            "PAGE_LAYOUT_FORBIDDEN"
        );
        let mut bad = command_query();
        bad.input.action = PageLayoutAction::Publish;
        bad.can_publish = false;
        assert_eq!(
            validate_command(&bad).unwrap_err().code,
            "LAYOUT_PUBLISH_FORBIDDEN"
        );
        let mut bad = command_query();
        bad.input.layout = None;
        assert_eq!(validate_command(&bad).unwrap_err().code, "LAYOUT_REQUIRED");
        let mut bad = command_query();
        bad.input.action = PageLayoutAction::Reset;
        assert!(validate_command(&bad).is_ok());
        let mut bad = command_query();
        bad.input.layout.as_mut().unwrap().widgets[0].id = "gone".into();
        assert_eq!(
            validate_command(&bad).unwrap_err().code,
            "WIDGET_UNAVAILABLE"
        );
    }

    #[test]
    fn command_validation_fails_closed_without_guard_binds() {
        let mut bad = command_query();
        bad.assignment = None;
        assert_eq!(
            validate_command(&bad).unwrap_err().code,
            "PAGE_LAYOUT_READ_INVALID"
        );
        let mut bad = command_query();
        bad.guards.session_id.clear();
        assert_eq!(
            validate_command(&bad).unwrap_err().code,
            "PAGE_LAYOUT_READ_INVALID"
        );
        let mut bad = command_query();
        bad.guards.role.clear();
        assert_eq!(
            validate_command(&bad).unwrap_err().code,
            "PAGE_LAYOUT_READ_INVALID"
        );
        let mut bad = command_query();
        bad.guards.branch_id = Some("../bad".into());
        assert_eq!(
            validate_command(&bad).unwrap_err().code,
            "PAGE_LAYOUT_READ_INVALID"
        );
        assert_eq!(guard_denied().code, "WORK_CONTEXT_CHANGED");
        assert_eq!(guard_denied().kind, FailureKind::Conflict);
        assert_eq!(
            guard_denied().message,
            "Your access changed. Reload and review before retrying."
        );
        let changed = publish_authority_changed();
        assert_eq!(changed.code, "LAYOUT_PUBLISH_FORBIDDEN");
        assert_eq!(changed.kind, FailureKind::Forbidden);
        assert_eq!(changed.message, "Your organization authority changed.");
    }

    #[test]
    fn replay_refilters_widgets_and_replaces_can_publish() {
        let stored = r#"{"personal":{"schemaVersion":1,"widgets":[{"id":"w2","columns":12,"height":null,"hidden":false},{"id":"gone","columns":6,"height":null,"hidden":false}]},"organization":null,"version":3,"organizationVersion":0,"canPublish":true}"#;
        let allowed = BTreeSet::from(["w2".to_owned()]);
        let replay = replay_snapshot(stored, &allowed, false).unwrap();
        assert_eq!(replay["personal"]["widgets"].as_array().unwrap().len(), 1);
        assert_eq!(replay["personal"]["widgets"][0]["id"], "w2");
        assert_eq!(replay["canPublish"], false);
        assert_eq!(replay["organization"], serde_json::Value::Null);
        assert!(replay_snapshot("not-json", &allowed, false).is_err());
        assert!(replay_snapshot(r#"{"personal":null}"#, &allowed, false).is_err());
    }
}
