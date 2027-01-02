pub use crate::evidence::{InvocationEvidencePanel, invocation_line};
pub use crate::generate::{
    GeneratePanel, WorkspaceNodeRow, WorkspacePageRow, funding_line, generate_ready,
    initial_publish_ready, parse_count, workspace_definition_line, workspace_input,
    workspace_node_rows, workspace_page_rows, workspace_provenance_line, workspace_ready,
};
pub use crate::impact::{
    PermissionImpactPanel, access_change_line, affected_field_line, affected_fields_line,
    impact_headline, impact_reasons_line, impact_records_line,
};
pub use crate::menu::MenuEditor;
#[cfg(test)]
pub(crate) use crate::menu::PortRef;
#[cfg(test)]
use crate::port::{
    AffectedField, GenerationRecord, InvocationEvidence, MenuDefinition, MenuEditorError,
    MenuEditorPort, PermissionImpact, PermissionImpactChange, PublishGate, SubmissionReceipt,
    SubmissionRow, WorkspaceDocument, WorkspaceDraftProvenance, WorkspaceGenerationRecord,
};
#[cfg(test)]
pub(crate) use crate::review::review_bound;
pub use crate::review::{PendingReviewPanel, decision_options};
pub use crate::shared::{
    DraftFieldRow, View, completion_current, core_reference, definition_line, draft_field_rows,
    error_line, gate_line, mutation_ready, outcome_unknown, parse_version,
    protected_core_definition, publish_verify_visible, retryable, scoped, view,
    workspace_protected,
};
#[cfg(test)]
pub(crate) use crate::shared::{UNKNOWN_TEXT, core_bound_value};
pub use crate::submissions::{
    LONG_FORM_FIELDS, SubmissionFieldSpec, SubmissionRowLine, SubmissionsPanel,
    build_submission_values, field_value_error, long_submission_form, mint_workspace_nonce,
    nonce_after_workspace_error, receipt_line, submission_detail, submission_field,
    submission_fields, submission_ready, submission_rows, workspace_form_ready, workspace_nonce_ok,
    workspace_target,
};
#[cfg(test)]
pub(crate) use crate::submissions::{specs_current, submission_aria};
#[cfg(test)]
use dioxus::prelude::*;
#[cfg(test)]
use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{
        MenuDraftProvenance, MenuDraftRecord, MenuField, MenuFieldRule, MenuStorage,
        parse_definition,
    };

    fn field(name: &str, kind: &str) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind: kind.to_owned(),
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: format!("shift.{name}"),
        }
    }

    fn definition() -> MenuDefinition {
        let mut note = field("note", "text");
        note.label = "Note".to_owned();
        note.required = true;
        note.validation = Some(MenuFieldRule {
            min_length: Some(2),
            max_length: Some(9),
            min_value: None,
            max_value: None,
        });
        let mut amount = field("amount", "money");
        amount.label = "Amount".to_owned();
        amount.audience = vec!["managers".to_owned()];
        MenuDefinition {
            id: "shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 3,
            state: "draft".to_owned(),
            storage: MenuStorage {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![note, amount],
        }
    }

    #[test]
    fn error_line_surfaces_generation_permission_denial() {
        let denied = MenuEditorError::Forbidden(
            "MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED: Generating a supplementary menu draft requires menu publish permission."
                .to_owned(),
        );
        let line = error_line(&denied);
        assert!(line.contains("MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED"));
        assert!(line.contains("requires menu publish permission"));
        assert!(!retryable(&denied));
        assert!(retryable(&MenuEditorError::Unauthorized));
        assert!(retryable(&MenuEditorError::Unavailable("down".to_owned())));
        assert!(error_line(&MenuEditorError::Unauthorized).contains("Sign-in required"));
        assert!(error_line(&MenuEditorError::NotFound).contains("not found"));
    }

    #[test]
    fn unknown_outcome_blocks_mutation_until_verified() {
        assert!(outcome_unknown(&MenuEditorError::Unavailable(
            "down".to_owned()
        )));
        for error in [
            MenuEditorError::Unauthorized,
            MenuEditorError::Forbidden("no".to_owned()),
            MenuEditorError::NotFound,
            MenuEditorError::Conflict("stale".to_owned()),
            MenuEditorError::Invalid("bad".to_owned()),
        ] {
            assert!(!outcome_unknown(&error), "{error}");
        }
        assert!(mutation_ready(false, false));
        assert!(!mutation_ready(true, false));
        assert!(!mutation_ready(false, true));
        assert!(!mutation_ready(true, true));
        assert!(UNKNOWN_TEXT.contains("Outcome unknown"));
    }

    #[test]
    fn publish_verify_survives_generated_draft_clearing() {
        assert!(publish_verify_visible(true, false));
        assert!(publish_verify_visible(true, true));
        assert!(!publish_verify_visible(false, false));
        assert!(!publish_verify_visible(false, true));
    }

    #[test]
    fn draft_field_rows_render_only_returned_fields() {
        let rows = draft_field_rows(&definition());
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, vec!["note", "amount"]);
        assert_eq!(rows[0].label, "Note");
        assert!(rows[0].detail.contains("text"));
        assert!(rows[0].detail.contains("required"));
        assert!(rows[0].detail.contains("minLength 2"));
        assert!(rows[0].detail.contains("maxLength 9"));
        assert!(rows[1].detail.contains("money"));
        assert!(rows[1].detail.contains("audience managers"));
        let joined = rows
            .iter()
            .map(|row| format!("{} {}", row.name, row.detail))
            .collect::<Vec<_>>()
            .join(" ");
        for fabricated in ["companyId", "actorId", "hasPublishPermission", "funding"] {
            assert!(!joined.contains(fabricated), "fabricated {fabricated}");
        }
    }

    #[test]
    fn draft_rows_from_parsed_fixture_match_definition() {
        let parsed = parse_definition(&serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 3,
            "state": "draft",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"}
            ]
        }))
        .expect("fixture definition");
        let rows = draft_field_rows(&parsed);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "note");
        assert_eq!(rows[0].detail, "text · required");
        assert_eq!(
            definition_line(&parsed),
            "Shift record · v3 · draft · ext_shift_records"
        );
    }

    #[test]
    fn funding_and_gate_lines_come_from_response() {
        let record = GenerationRecord {
            draft: MenuDraftRecord {
                definition: definition(),
                provenance: MenuDraftProvenance {
                    snapshot_id: "snap-1".to_owned(),
                    funding: "local".to_owned(),
                    provider: "prov".to_owned(),
                    model: "m1".to_owned(),
                    feature: "menu-generation".to_owned(),
                    connection_id: None,
                    revision: 3,
                    settings_version: 1,
                    source_version: 2,
                },
            },
            funding: "local".to_owned(),
            provider: "prov".to_owned(),
            model: "m1".to_owned(),
            input_tokens: 120,
            output_tokens: 45,
        };
        assert_eq!(
            funding_line(&record),
            "Funding local · prov · m1 · 120 input tokens · 45 output tokens"
        );
        let gate = PublishGate {
            outcome: "requires-review".to_owned(),
            reason: "awaiting-decision".to_owned(),
            decision: "pending".to_owned(),
            version_in_use: 2,
            has_publish_permission: true,
            actor_id: None,
            published_version: 2,
            draft_version: 3,
            impact_level: "medium".to_owned(),
            reasons: vec!["field-added".to_owned()],
        };
        let line = gate_line(&gate);
        assert!(line.contains("requires-review"));
        assert!(line.contains("awaiting-decision"));
        assert!(line.contains("published v2"));
        assert!(line.contains("draft v3"));
        assert!(line.contains("field-added"));
    }

    #[test]
    fn generate_ready_mirrors_server_bounds() {
        assert!(generate_ready("Draft a menu", "2"));
        assert!(generate_ready("Draft a menu", ""));
        assert!(generate_ready("Draft a menu", "0"));
        assert!(generate_ready("Draft a menu", "100"));
        assert!(!generate_ready("", "2"));
        assert!(!generate_ready("   ", "2"));
        assert!(!generate_ready("Draft a menu", "101"));
        assert!(!generate_ready("Draft a menu", "-1"));
        assert!(!generate_ready("Draft a menu", "many"));
        assert!(!generate_ready(&"x".repeat(4001), "2"));
        assert!(generate_ready(&"x".repeat(4000), "2"));
    }

    #[test]
    fn parse_count_and_version_bounds() {
        assert_eq!(parse_count(""), Ok(None));
        assert_eq!(parse_count("  "), Ok(None));
        assert_eq!(parse_count(" 3 "), Ok(Some(3)));
        assert!(parse_count("abc").is_err());
        assert!(parse_count("-1").is_err());
        assert!(parse_count("101").is_err());
        assert_eq!(parse_version("2"), Ok(2));
        assert_eq!(parse_version("0"), Ok(0));
        assert!(parse_version("").is_err());
        assert!(parse_version("-1").is_err());
        assert!(parse_version("v2").is_err());
    }

    #[test]
    fn decision_options_split_publish_and_review() {
        assert_eq!(
            decision_options(true).to_vec(),
            vec!["publish-approved", "publish-denied"]
        );
        assert_eq!(decision_options(false).len(), 4);
        assert!(decision_options(false).contains(&"sent-for-review"));
        assert!(decision_options(false).contains(&"pending"));
    }

    #[test]
    fn initial_publish_ready_requires_approved_decision() {
        assert!(initial_publish_ready("publish-approved"));
        for decision in ["pending", "publish-denied", "sent-for-review"] {
            assert!(!initial_publish_ready(decision), "{decision}");
        }
    }

    #[test]
    fn core_reference_mirrors_server_predicate() {
        for value in [
            "core",
            "core.note",
            "core_note",
            "core-note",
            "core.note.x",
            "ext.core",
            "ext.core.note",
            "ext_core.core",
        ] {
            assert!(core_reference(value), "{value}");
        }
        for value in [
            "ext.note",
            "ext.core_note",
            "ext.core-note",
            "corex.note",
            "score.note",
            "ext_shift_records",
        ] {
            assert!(!core_reference(value), "{value}");
        }
    }

    #[test]
    fn protected_core_definition_covers_collection_and_field_bindings() {
        assert!(!protected_core_definition(&definition()));
        let mut collection = definition();
        collection.storage.collection = "ext.core".to_owned();
        assert!(protected_core_definition(&collection));
        let mut field = definition();
        field.fields[0].extension_field = "shift.core".to_owned();
        assert!(protected_core_definition(&field));
        let mut permitted = definition();
        permitted.fields[0].extension_field = "shift.core_note".to_owned();
        assert!(!protected_core_definition(&permitted));
        let core_json = serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 3,
            "state": "draft",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.core"}
            ]
        });
        assert!(core_bound_value(&core_json));
        let core_collection_json = serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 3,
            "state": "draft",
            "storage": {"collection": "ext.core"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"}
            ]
        });
        assert!(core_bound_value(&core_collection_json));
        let clean_json = serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 3,
            "state": "draft",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"}
            ]
        });
        assert!(!core_bound_value(&clean_json));
    }

    #[test]
    fn submission_lines_come_from_rows_only() {
        let rows = vec![SubmissionRow {
            id: 7,
            menu_id: "shift-record".to_owned(),
            company_id: "company".to_owned(),
            version: 2,
            actor_id: "actor-1".to_owned(),
            values: serde_json::json!({"note": "done"}),
        }];
        let lines = submission_rows(&rows);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].id, 7);
        assert_eq!(lines[0].head, "shift-record · v2 · actor-1");
        assert_eq!(lines[0].values, "{\"note\":\"done\"}");
        let receipt = SubmissionReceipt {
            menu_id: "shift-record".to_owned(),
            company_id: "company".to_owned(),
            version: 2,
            collection: "ext_shift_records".to_owned(),
            values: serde_json::json!({"note": "done"}),
            extension_values: serde_json::json!({"shift.note": "done"}),
        };
        assert_eq!(
            receipt_line(&receipt),
            "shift-record · v2 · ext_shift_records"
        );
    }

    struct Fake;

    impl MenuEditorPort for Fake {}

    #[derive(Clone, PartialEq)]
    struct EditorProps {
        port: PortRef,
    }

    fn editor_root(props: EditorProps) -> Element {
        MenuEditor(props.port.0, "acme".to_owned())
    }

    #[test]
    fn impact_lines_mirror_ts_rendering() {
        let impact = PermissionImpact {
            menu_id: "shift-record".to_owned(),
            company_id: "company".to_owned(),
            published_version: 2,
            draft_version: 3,
            impact_level: "high".to_owned(),
            reasons: vec!["audience-narrowed".to_owned()],
            affected_fields: vec![
                AffectedField {
                    name: "note".to_owned(),
                    sensitive: false,
                    added: false,
                    removed: false,
                },
                AffectedField {
                    name: "amount".to_owned(),
                    sensitive: true,
                    added: true,
                    removed: false,
                },
            ],
            denied_by_change: vec![PermissionImpactChange {
                field: "note".to_owned(),
                action: "write".to_owned(),
                sensitive: false,
                tags: vec!["*".to_owned()],
            }],
            gained_by_change: vec![PermissionImpactChange {
                field: "amount".to_owned(),
                action: "write".to_owned(),
                sensitive: true,
                tags: vec!["managers".to_owned()],
            }],
            affected_records: 1,
            records_examined: 2,
        };
        assert_eq!(
            impact_headline(&impact),
            "shift-record · impact high · published v2 → draft v3"
        );
        assert_eq!(impact_reasons_line(&impact), "audience-narrowed");
        assert_eq!(
            affected_fields_line(&impact),
            "note, amount (money) (added)"
        );
        assert_eq!(
            impact_records_line(&impact),
            "Stored records using an affected field: 1 of 2 examined"
        );
        assert_eq!(
            access_change_line(&impact.denied_by_change[0], false),
            "note write — loses *"
        );
        assert_eq!(
            access_change_line(&impact.gained_by_change[0], true),
            "amount write (money field) — gains managers"
        );
        let empty = PermissionImpact {
            reasons: Vec::new(),
            affected_fields: Vec::new(),
            ..impact
        };
        assert_eq!(impact_reasons_line(&empty), "none");
        assert_eq!(affected_fields_line(&empty), "none");
    }

    #[test]
    fn menu_editor_mounts_all_panels() {
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            editor_root,
            EditorProps {
                port: PortRef(Arc::new(Fake)),
            },
        );
        let mutations = dom.rebuild_to_vec();
        let text = format!("{mutations:?}");
        assert!(text.contains("Supplementary menu editor"));
        assert!(text.contains("Generate a supplementary menu draft"));
        assert!(text.contains("Supplementary workspace draft JSON"));
        assert!(text.contains("Generate workspace draft"));
        assert!(text.contains("does not publish"));
        assert!(text.contains("Pending menu review"));
        assert!(text.contains("Menu permission impact"));
        assert!(text.contains("Menu submissions"));
        assert!(text.contains("Recent invocation evidence"));
        assert!(!text.contains("Supplementary page"));
    }

    #[test]
    fn invocation_line_uses_outcome_and_turn_only() {
        let row = InvocationEvidence {
            id: "ai-1".to_owned(),
            turn_id: "turn-1".to_owned(),
            outcome: "succeeded".to_owned(),
            created_at: 1700000000000,
            agent_version_id: Some("av-1".to_owned()),
        };
        assert_eq!(invocation_line(&row), "succeeded · turn-1");
    }

    #[test]
    fn context_switch_guards_bind_results_to_their_selection() {
        assert!(review_bound(" shift-record ", "shift-record"));
        assert!(!review_bound("other-record", "shift-record"));
        assert!(specs_current("{\"id\":\"x\"}", "{\"id\":\"x\"}"));
        assert!(!specs_current("{\"id\":\"x\"}", "{\"id\":\"y\"}"));
        assert!(!specs_current("", ""));
    }

    #[test]
    fn stale_completion_never_applies_to_a_newer_selection() {
        assert!(completion_current(2, 2));
        assert!(!completion_current(1, 2));
        let data: Option<(u64, Result<i64, MenuEditorError>)> = Some((1, Ok(7)));
        assert!(matches!(scoped(data.as_ref(), 1), Some(Ok(found)) if *found == 7));
        assert!(matches!(scoped(data.as_ref(), 2), None));
        let failed: Option<(u64, Result<i64, MenuEditorError>)> =
            Some((1, Err(MenuEditorError::Unavailable("down".to_owned()))));
        assert!(matches!(scoped(failed.as_ref(), 1), Some(Err(_))));
        assert!(matches!(scoped(failed.as_ref(), 2), None));
        let none: Option<(u64, Result<Option<i64>, MenuEditorError>)> = Some((3, Ok(None)));
        assert!(matches!(scoped(none.as_ref(), 3), Some(Ok(inner)) if inner.is_none()));
        assert!(matches!(scoped(none.as_ref(), 4), None));
    }

    fn submission_definition() -> MenuDefinition {
        let mut reviewed = field("reviewed", "boolean");
        reviewed.label = "Reviewed".to_owned();
        reviewed.default = Some(serde_json::Value::Bool(false));
        let mut starts = field("starts_on", "date");
        starts.label = "Starts on".to_owned();
        let mut hours = field("hours", "number");
        hours.label = "Hours".to_owned();
        hours.validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(1),
            max_value: Some(24),
        });
        let mut secret = field("secret", "text");
        secret.label = "Secret".to_owned();
        secret.audience = vec!["managers".to_owned()];
        let mut base = definition();
        base.fields.push(reviewed);
        base.fields.push(starts);
        base.fields.push(hours);
        base.fields.push(secret);
        base
    }

    #[test]
    fn submission_fields_show_only_permitted_fields() {
        let definition = submission_definition();
        let none = BTreeSet::new();
        let specs = submission_fields(&definition, &none, false);
        let names: Vec<&str> = specs.iter().map(|spec| spec.name.as_str()).collect();
        assert_eq!(names, vec!["note", "reviewed", "starts_on", "hours"]);
        assert_eq!(
            submission_detail(&specs[0]),
            "text · required · minLength 2 · maxLength 9"
        );
        assert_eq!(specs[1].default_text.as_deref(), Some("false"));
        let managers: BTreeSet<String> = ["managers".to_owned()].into_iter().collect();
        let with_role = submission_fields(&definition, &managers, false);
        assert!(with_role.iter().any(|spec| spec.name == "secret"));
        let with_money = submission_fields(&definition, &managers, true);
        assert!(with_money.iter().any(|spec| spec.name == "amount"));
        assert_eq!(
            with_money.last().map(|spec| spec.name.as_str()),
            Some("secret")
        );
    }

    #[test]
    fn submission_defaults_hide_unreadable_money() {
        let mut amount = field("amount", "money");
        amount.label = "Amount".to_owned();
        amount.default = Some(serde_json::json!(500));
        let spec = submission_field(&amount, &BTreeSet::new(), true).expect("money allowed");
        assert_eq!(spec.default_text.as_deref(), Some("500"));
        assert!(submission_field(&amount, &BTreeSet::new(), false).is_none());
        let mut guarded = field("guarded", "text");
        guarded.label = "Guarded".to_owned();
        guarded.default = Some(serde_json::json!("draft"));
        guarded.read_audience = vec!["auditors".to_owned()];
        let hidden = submission_field(&guarded, &BTreeSet::new(), false).expect("write open");
        assert_eq!(hidden.default_text, None);
    }

    #[test]
    fn build_submission_values_types_and_bounds() {
        let specs = submission_fields(&submission_definition(), &BTreeSet::new(), false);
        let raw: BTreeMap<String, String> = [
            ("note", "done"),
            ("reviewed", "true"),
            ("starts_on", "2024-02-29"),
            ("hours", "8"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
        let values = build_submission_values(&specs, &raw).expect("valid submission");
        assert_eq!(
            values,
            serde_json::json!({
                "note": "done",
                "reviewed": true,
                "starts_on": "2024-02-29",
                "hours": 8
            })
        );
    }

    #[test]
    fn build_submission_values_rejects_bad_and_extra_data() {
        let specs = submission_fields(&submission_definition(), &BTreeSet::new(), false);
        let base: BTreeMap<String, String> = [("note".to_owned(), "done".to_owned())]
            .into_iter()
            .collect();
        let mut with_extra = base.clone();
        with_extra.insert("company_id".to_owned(), "other".to_owned());
        with_extra.insert("secret".to_owned(), "forged".to_owned());
        with_extra.insert("core.evil".to_owned(), "x".to_owned());
        let values = build_submission_values(&specs, &with_extra).expect("extra keys dropped");
        assert_eq!(values, serde_json::json!({"note": "done"}));
        assert!(build_submission_values(&specs, &BTreeMap::new()).is_err());
        for (name, value) in [
            ("note", "x"),
            ("note", "0123456789"),
            ("starts_on", "2023-02-29"),
            ("starts_on", "2024-13-01"),
            ("starts_on", "29-02-2024"),
            ("hours", "0"),
            ("hours", "25"),
            ("hours", "1.5"),
            ("hours", "many"),
            ("reviewed", "yes"),
        ] {
            let mut raw = base.clone();
            raw.insert(name.to_owned(), value.to_owned());
            assert!(
                build_submission_values(&specs, &raw).is_err(),
                "{name}={value}"
            );
        }
        let mut overlong = base.clone();
        overlong.insert("note".to_owned(), "x".repeat(4001));
        assert!(build_submission_values(&specs, &overlong).is_err());
        let mut control = base.clone();
        control.insert("note".to_owned(), "bad\u{1}value".to_owned());
        assert!(build_submission_values(&specs, &control).is_err());
    }

    #[test]
    fn field_errors_skip_empty_optional_values() {
        let specs = submission_fields(&submission_definition(), &BTreeSet::new(), false);
        let hours = specs
            .iter()
            .find(|spec| spec.name == "hours")
            .expect("hours spec");
        assert_eq!(field_value_error(hours, ""), None);
        assert_eq!(field_value_error(hours, "8"), None);
        assert!(field_value_error(hours, "99").is_some());
        let note = specs
            .iter()
            .find(|spec| spec.name == "note")
            .expect("note spec");
        assert_eq!(field_value_error(note, ""), None);
        assert!(field_value_error(note, "x").is_some());
    }

    #[test]
    fn submission_field_errors_are_associated() {
        let (hint, error, described) = submission_aria("me-sub-hours", true);
        assert_eq!(hint, "me-sub-hours-hint");
        assert_eq!(error, "me-sub-hours-error");
        assert_eq!(described, "me-sub-hours-hint me-sub-hours-error");
        let (_, _, valid) = submission_aria("me-sub-hours", false);
        assert_eq!(valid, "me-sub-hours-hint");
    }

    #[test]
    fn long_forms_use_the_drawer() {
        assert!(!long_submission_form(0));
        assert!(!long_submission_form(LONG_FORM_FIELDS));
        assert!(long_submission_form(LONG_FORM_FIELDS + 1));
    }

    #[test]
    fn submission_ready_gates_on_typed_validity() {
        let specs = submission_fields(&submission_definition(), &BTreeSet::new(), false);
        let empty: Vec<SubmissionFieldSpec> = Vec::new();
        assert!(!submission_ready(&empty, &BTreeMap::new()));
        assert!(!submission_ready(&specs, &BTreeMap::new()));
        let valid: BTreeMap<String, String> = [
            ("note", "done"),
            ("reviewed", "true"),
            ("starts_on", "2024-02-29"),
            ("hours", "8"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
        assert!(submission_ready(&specs, &valid));
        let mut short_note = valid.clone();
        short_note.insert("note".to_owned(), "x".to_owned());
        assert!(!submission_ready(&specs, &short_note));
        let mut over_hours = valid.clone();
        over_hours.insert("hours".to_owned(), "99".to_owned());
        assert!(!submission_ready(&specs, &over_hours));
        let mut bad_bool = valid.clone();
        bad_bool.insert("reviewed".to_owned(), "yes".to_owned());
        assert!(!submission_ready(&specs, &bad_bool));
        let mut cleared_optional = valid.clone();
        cleared_optional.insert("hours".to_owned(), String::new());
        assert!(submission_ready(&specs, &cleared_optional));
    }

    #[test]
    fn pasted_published_definition_cannot_launch_a_page() {
        let pasted = parse_definition(&serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 3,
            "state": "published",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"}
            ]
        }))
        .expect("pasted definition parses as data");
        assert_eq!(pasted.state, "published");
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            submissions_root,
            SubmissionsProps {
                port: PortRef(Arc::new(Fake)),
            },
        );
        let text = format!("{:?}", dom.rebuild_to_vec());
        assert!(text.contains("Menu submissions"));
        assert!(text.contains("Load permitted fields"));
        assert!(!text.contains("Supplementary page"));
        assert!(!text.contains("not available for your role"));
        assert!(!text.contains("Shift record"));
    }

    #[test]
    fn workspace_target_requires_a_real_target() {
        assert_eq!(
            workspace_target(" hr ", " leave-form "),
            Some(("hr".to_owned(), "leave-form".to_owned()))
        );
        assert_eq!(workspace_target("", "leave-form"), None);
        assert_eq!(workspace_target("hr", "  "), None);
        assert_eq!(workspace_target("hr/main", "leave-form"), None);
        assert_eq!(workspace_target(r"hr\main", "leave-form"), None);
        assert_eq!(workspace_target("hr?x", "leave-form"), None);
        assert_eq!(workspace_target("hr#x", "leave-form"), None);
        assert_eq!(workspace_target("hr", r"leave\form"), None);
        assert_eq!(workspace_target("hr", "leave?form"), None);
        assert_eq!(workspace_target("hr", "leave#form"), None);
        assert_eq!(workspace_target("hr", &"x".repeat(181)), None);
    }

    #[test]
    fn workspace_nonce_preserved_only_when_outcome_unknown() {
        let nonce = "0123456789abcdef0123456789abcdef";
        assert!(workspace_nonce_ok(nonce));
        assert!(!workspace_nonce_ok("nonce-1"));
        assert!(!workspace_nonce_ok(""));
        assert_eq!(
            nonce_after_workspace_error(nonce, &MenuEditorError::Unavailable("down".to_owned())),
            nonce
        );
        for error in [
            MenuEditorError::Unauthorized,
            MenuEditorError::Forbidden("no".to_owned()),
            MenuEditorError::NotFound,
            MenuEditorError::Conflict("stale".to_owned()),
            MenuEditorError::Invalid("bad".to_owned()),
        ] {
            assert_eq!(nonce_after_workspace_error(nonce, &error), "", "{error}");
        }
        if let Some(minted) = mint_workspace_nonce() {
            assert!(workspace_nonce_ok(&minted));
        }
    }

    #[test]
    fn workspace_form_ready_requires_published_target_and_document_version() {
        let target = workspace_target("hr", "leave-form");
        assert!(workspace_form_ready(true, target.as_ref(), "7"));
        assert!(!workspace_form_ready(false, target.as_ref(), "7"));
        assert!(!workspace_form_ready(true, None, "7"));
        assert!(!workspace_form_ready(true, target.as_ref(), "0"));
        assert!(!workspace_form_ready(true, target.as_ref(), ""));
        assert!(!workspace_form_ready(true, target.as_ref(), "many"));
        assert!(workspace_form_ready(
            true,
            target.as_ref(),
            &erpx_client::legal_wire::SAFE_INT.to_string()
        ));
        assert!(!workspace_form_ready(
            true,
            target.as_ref(),
            &(erpx_client::legal_wire::SAFE_INT + 1).to_string()
        ));
    }

    fn published_source_json() -> String {
        serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 3,
            "state": "published",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"},
                {"name": "amount", "label": "Amount", "kind": "money", "audience": ["managers"], "extensionField": "shift.amount"}
            ]
        })
        .to_string()
    }

    fn workspace_value() -> serde_json::Value {
        serde_json::json!({
            "id": "shift-workspace",
            "companyId": "company",
            "title": "Shift workspace",
            "version": 1,
            "state": "draft",
            "menuId": "shift-record",
            "pages": [{
                "id": "shift-page",
                "title": "Shift page",
                "route": "shift-record",
                "children": [
                    {"id": "shift-heading", "component": "heading", "text": "Shift details", "children": [
                        {"id": "shift-hint", "component": "hint", "text": "Fill the note"}
                    ]},
                    {"id": "shift-note", "component": "text_input", "field": "note", "label": "Note"}
                ]
            }]
        })
    }

    fn workspace_fixture() -> WorkspaceDocument {
        let mut menu = definition();
        menu.state = "published".to_owned();
        crate::port::parse_workspace_document(&workspace_value(), &menu).expect("workspace fixture")
    }

    #[test]
    fn workspace_input_requires_published_menu_and_valid_schema() {
        let published = published_source_json();
        let workspace = workspace_value().to_string();
        let input = workspace_input(&published, &workspace, " Draft workspace ", "2")
            .expect("valid workspace generation input");
        assert_eq!(input.instruction, "Draft workspace");
        assert_eq!(input.synthetic_row_count, Some(2));
        assert_eq!(input.source["id"].as_str(), Some("shift-record"));
        assert_eq!(
            input.workspace_draft["id"].as_str(),
            Some("shift-workspace")
        );
        let body = crate::port::workspace_generate_body(&input).expect("workspace body");
        assert_eq!(body["syntheticRowCount"].as_i64(), Some(2));
        assert_eq!(
            body["workspaceDraft"]["id"].as_str(),
            Some("shift-workspace")
        );
        assert!(body.get("values").is_none());
        assert!(body.get("extensionValues").is_none());
        assert!(workspace_ready(&published, &workspace, "Draft", "2"));
        let draft_source = published.replace("published", "draft");
        let rejected = workspace_input(&draft_source, &workspace, "Draft", "2")
            .expect_err("draft menu rejected");
        assert!(
            rejected.contains("published supplementary menu"),
            "{rejected}"
        );
        assert!(!workspace_ready(&draft_source, &workspace, "Draft", "2"));
        assert!(
            workspace_input(&published, "{", "Draft", "2")
                .expect_err("invalid workspace JSON")
                .contains("not valid JSON")
        );
        let mut scripted = workspace_value();
        scripted["pages"][0]["children"][0]["text"] =
            serde_json::json!("<script>alert(1)</script>");
        assert!(workspace_input(&published, &scripted.to_string(), "Draft", "2").is_err());
        let mut mismatched = workspace_value();
        mismatched["menuId"] = serde_json::json!("other-menu");
        assert!(
            workspace_input(&published, &mismatched.to_string(), "Draft", "2")
                .expect_err("mismatched menu rejected")
                .contains("only to its own Company menu")
        );
        let core_source = published.replace("ext_shift_records", "core.records");
        assert!(
            workspace_input(&core_source, &workspace, "Draft", "2")
                .expect_err("Core-bound source rejected")
                .contains("never a Core screen")
        );
        assert!(workspace_input(&published, &workspace, "  ", "2").is_err());
        assert!(
            workspace_input(&published, &workspace, "Draft", "101")
                .expect_err("oversized count rejected")
                .contains("between 0 and 100")
        );
        assert!(!workspace_ready(&published, &workspace, "", "2"));
    }

    #[test]
    fn workspace_preview_lines_come_from_draft_only() {
        let document = workspace_fixture();
        assert_eq!(
            workspace_definition_line(&document),
            "Shift workspace · v1 · draft · menu shift-record · 1 pages"
        );
        let provenance = WorkspaceDraftProvenance {
            snapshot_id: "snap-ws-1".to_owned(),
            funding: "local".to_owned(),
            provider: "prov".to_owned(),
            model: "m1".to_owned(),
            feature: "workspace-generation".to_owned(),
            connection_id: None,
            revision: 3,
            settings_version: 1,
            source_version: 3,
            menu_version: 3,
        };
        assert_eq!(
            workspace_provenance_line(&provenance),
            "Funding local · prov · m1 · workspace-generation · snapshot snap-ws-1 · menu v3 · source v3"
        );
        let pages = workspace_page_rows(&document);
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].id, "shift-page");
        assert_eq!(pages[0].route, "shift-record");
        assert_eq!(pages[0].detail, "3 nodes");
        let nodes = workspace_node_rows(&document);
        let ids: Vec<&str> = nodes.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, vec!["shift-heading", "shift-hint", "shift-note"]);
        assert_eq!(nodes[0].detail, "Shift details");
        assert_eq!(nodes[2].component, "text_input");
        assert_eq!(nodes[2].detail, "field note · Note");
        let joined = format!(
            "{} {} {}",
            workspace_definition_line(&document),
            pages[0].title,
            nodes
                .iter()
                .map(|row| format!("{} {}", row.component, row.detail))
                .collect::<Vec<_>>()
                .join(" ")
        );
        for fabricated in ["companyId", "actorId", "extensionField", "\"values\""] {
            assert!(!joined.contains(fabricated), "fabricated {fabricated}");
        }
        assert!(!workspace_protected(&document));
        let mut core_component = document.clone();
        core_component.pages[0].children[0].component = "core.heading".to_owned();
        assert!(workspace_protected(&core_component));
        let mut core_menu = document;
        core_menu.menu_id = "core.menu".to_owned();
        assert!(workspace_protected(&core_menu));
    }

    #[test]
    fn workspace_stale_completion_is_discarded() {
        let done: Option<(
            u64,
            Result<Option<WorkspaceGenerationRecord>, MenuEditorError>,
        )> = Some((1, Ok(None)));
        assert!(matches!(scoped(done.as_ref(), 1), Some(Ok(inner)) if inner.is_none()));
        assert!(matches!(scoped(done.as_ref(), 2), None));
        let failed: Option<(
            u64,
            Result<Option<WorkspaceGenerationRecord>, MenuEditorError>,
        )> = Some((1, Err(MenuEditorError::Unavailable("down".to_owned()))));
        assert!(matches!(scoped(failed.as_ref(), 1), Some(Err(_))));
        assert!(matches!(scoped(failed.as_ref(), 2), None));
        let denied = MenuEditorError::Forbidden("denied".to_owned());
        assert!(!outcome_unknown(&denied));
        assert!(!retryable(&denied));
        assert!(outcome_unknown(&MenuEditorError::Unavailable(
            "down".to_owned()
        )));
        assert!(!mutation_ready(true, false));
        assert!(mutation_ready(false, false));
    }

    #[derive(Clone, PartialEq)]
    struct SubmissionsProps {
        port: PortRef,
    }

    fn submissions_root(props: SubmissionsProps) -> Element {
        SubmissionsPanel(props.port.0)
    }
}
