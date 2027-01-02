use erpx_files_server::public::attachment_scan::{
    SCAN_CLEANUP_HEADROOM_MILLIS, SCAN_LEASE_MILLIS, legacy_purpose, next_scan_attempt,
    preview_object_key, remaining_compute_millis,
};
use serde_json::Value;
fn b0() -> Value {
    let receipt: Value = serde_json::from_str(include_str!(
        "../../../fixtures/files/scan-lifecycle/b0-scan-intents.json"
    ))
    .expect("frozen B0 effect-intent receipt");
    assert_eq!(
        receipt["baseline"],
        "a5ed8737a2f05eff1ee9841fda4a094b3926d732"
    );
    assert_eq!(
        receipt["source"]["sha256"],
        "f96d38f7b3ad9b852890e07607bdabeff0bd30d7d7d32bcebbe7ac76d5de3da1"
    );
    assert_eq!(
        receipt["legacySource"]["sha256"],
        "5b62afc7ed709aa3c75a9991cee291b335fc6f500192f41f0f380d077c7a7926"
    );
    receipt
}

#[test]
fn exact_legacy_aliases_match_all_322_independent_b0_combinations() {
    let receipt = b0();
    let cases = receipt["legacy"].as_array().unwrap();
    assert_eq!(cases.len(), 322);
    let mut admitted = 0;
    for case in cases {
        let owner = case["owner"].as_str().unwrap();
        let purpose = case["purpose"].as_str().unwrap();
        let expected = case["result"].get("purposeKey").and_then(Value::as_str);
        assert_eq!(
            legacy_purpose(owner, purpose),
            expected,
            "{owner}/{purpose}"
        );
        admitted += usize::from(expected.is_some());
    }
    assert_eq!(admitted, 26);
    assert_eq!(
        legacy_purpose("invoice_payment", "bank_payment_slip"),
        Some("payment_slip")
    );
    assert_eq!(
        legacy_purpose("social_draft", "post-image"),
        Some("post_image")
    );
    assert_eq!(legacy_purpose("SUPPORT_TICKET", "support_evidence"), None);
}
#[test]
fn retries_match_actual_b0_settlement_effects_through_all_12_schema_attempts() {
    let receipt = b0();
    let cases = receipt["cases"].as_array().unwrap();
    let mut compared = 0;
    for case in cases.iter().filter(|c| {
        c["name"]
            .as_str()
            .unwrap()
            .starts_with("error-retry-attempt-")
    }) {
        let attempt = case["input"]["attempt"].as_i64().unwrap();
        let effects = case["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e[0] == "atomicEffects")
            .unwrap()[1]
            .as_array()
            .unwrap();
        let retry = effects
            .iter()
            .find(|e| e[0] == "stepAttachmentScanAttempts121");
        let expected = retry.map(|r| {
            (
                r[1]["arg3"].as_i64().unwrap(),
                r[1]["arg4"].as_i64().unwrap(),
            )
        });
        assert_eq!(
            next_scan_attempt(attempt, 1_800_000_000_000).unwrap(),
            expected,
            "attempt{attempt}"
        );
        compared += 1;
    }
    assert_eq!(compared, 12);
    // This API never implements interrupted recovery by incrementing an attempt;
    // it is only called by an actual error settlement.
    assert!(next_scan_attempt(0, 0).is_err());
    assert!(next_scan_attempt(13, 0).is_err());
    assert!(next_scan_attempt(1, i64::MAX).is_err());
    assert_eq!(next_scan_attempt(6, i64::MAX).unwrap(), None);
}
#[test]
fn preview_names_match_actual_b0_put_effects_and_do_not_strip_other_suffixes() {
    let receipt = b0();
    let cases = receipt["cases"].as_array().unwrap();
    let mut compared = 0;
    for case in cases {
        let Some(put) = case["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e[0] == "putImmutable")
        else {
            continue;
        };
        let original = case["input"]
            .get("objectKey")
            .and_then(Value::as_str)
            .unwrap_or("quarantine/owned/original");
        let checksum = put[1]["bytes"]["sha256"].as_str().unwrap();
        let media = case["input"]["preview"].as_str().unwrap();
        assert_eq!(
            preview_object_key(original, checksum, media).unwrap(),
            put[1]["key"].as_str().unwrap()
        );
        compared += 1;
    }
    assert_eq!(compared, 2);
    let sha = "a".repeat(64);
    assert_eq!(
        preview_object_key("owned/original-copy", &sha, "image/webp").unwrap(),
        format!("owned/original-copy/preview-{sha}.webp")
    );
    for media in ["image/png", "text/html", ""] {
        assert!(preview_object_key("owned/original", &sha, media).is_err());
    }
    assert!(preview_object_key("owned/original", &"A".repeat(64), "image/webp").is_err());
}
#[test]
fn remaining_budget_never_outlives_the_current_lease_cleanup_headroom() {
    assert_eq!(SCAN_LEASE_MILLIS, 60_000);
    assert_eq!(SCAN_CLEANUP_HEADROOM_MILLIS, 5_000);
    assert_eq!(remaining_compute_millis(60_000, 0).unwrap(), 55_000);
    assert_eq!(remaining_compute_millis(60_000, 54_999).unwrap(), 1);
    for elapsed in [55_000, 60_000, 60_001] {
        assert!(remaining_compute_millis(60_000, elapsed).is_err());
    }
    for elapsed in 0..55_000 {
        let budget = remaining_compute_millis(60_000, elapsed).unwrap();
        assert!(budget > 0 && budget <= 55_000);
        assert!(
            i128::from(elapsed) + i128::from(budget) + i128::from(SCAN_CLEANUP_HEADROOM_MILLIS)
                <= 60_000
        );
    }
    assert!(remaining_compute_millis(i64::MIN, i64::MAX).is_err());
}

#[test]
fn field_visit_withdrawal_preserves_bound_owner_and_replay_order() {
    use erpx_files_server::public::field_visit_link::{WithdrawalDecision, withdrawal_decision};
    assert_eq!(
        withdrawal_decision("bound", "creator", None, None, "other", "reason")
            .unwrap_err()
            .code,
        "BOUND_ATTACHMENT_IMMUTABLE"
    );
    assert_eq!(
        withdrawal_decision("draft", "creator", None, None, "other", "reason")
            .unwrap_err()
            .code,
        "ATTACHMENT_WITHDRAW_FORBIDDEN"
    );
    assert_eq!(
        withdrawal_decision(
            "withdrawn",
            "creator",
            Some("creator"),
            Some("reason"),
            "creator",
            "reason"
        )
        .unwrap(),
        WithdrawalDecision::Replay
    );
    assert_eq!(
        withdrawal_decision(
            "withdrawn",
            "creator",
            Some("creator"),
            Some("reason"),
            "creator",
            "different"
        )
        .unwrap_err()
        .code,
        "IDEMPOTENCY_CONFLICT"
    );
}

#[test]
fn field_record_binding_requires_current_draft_and_available_sources() {
    use erpx_files_server::public::field_visit_bind::{FieldBindLink, FieldBindSet, prepare};
    let link = FieldBindLink {
        id: "link".into(),
        state: "draft".into(),
        source_id: Some("source".into()),
        source_state: Some("available".into()),
        checksum: Some("a".repeat(64)),
        media_type: Some("text/csv".into()),
        bytes: Some(3),
        binding_type: None,
        binding_id: None,
    };
    let mut set = FieldBindSet {
        id: "set".into(),
        branch_id: Some("branch".into()),
        department_id: None,
        target_id: "visit".into(),
        target_type: "field_service_visit".into(),
        component_kind: "record".into(),
        component_ref: None,
        purpose_key: "technician_report".into(),
        expected_version: 3,
        policy_version: 1,
        required_count: 1,
        state: "draft".into(),
        bound_command_id: None,
        links: vec![link],
    };
    let result = prepare(&set, 3).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].source_id, "source");
    assert!(prepare(&set, 2).is_err());
    set.links[0].source_state = Some("quarantined".into());
    assert!(prepare(&set, 3).is_err());
    set.links[0].source_state = Some("available".into());
    set.links[0].state = "withdrawn".into();
    assert!(prepare(&set, 3).is_err());
    set.links[0].state = "draft".into();
    set.state = "bound".into();
    assert!(prepare(&set, 3).is_err());
}

#[test]
fn generic_remove_command_normalizes_exactly_once_and_rejects_native_owner_targets() {
    use erpx_files_server::public::attachment_command::{
        has_native_owner_command, normalize_withdrawal_reason, valid_command_key,
        withdrawal_event_id,
    };
    assert_eq!(
        normalize_withdrawal_reason("\u{00a0}\u{3000}duplicate upload\u{feff}").unwrap(),
        "duplicate upload"
    );
    for invalid in ["", "  x ", "ab"] {
        assert_eq!(
            normalize_withdrawal_reason(invalid).unwrap_err().code,
            "WITHDRAWAL_REASON_REQUIRED",
            "{invalid:?}"
        );
    }
    assert_eq!(
        normalize_withdrawal_reason(&"a".repeat(1001))
            .unwrap_err()
            .code,
        "WITHDRAWAL_REASON_REQUIRED"
    );
    assert_eq!(
        normalize_withdrawal_reason(&"a".repeat(1000))
            .unwrap()
            .len(),
        1000
    );
    assert!(normalize_withdrawal_reason("😀").is_err());
    assert_eq!(
        normalize_withdrawal_reason(&"😀".repeat(1000)).unwrap(),
        "😀".repeat(1000)
    );
    assert!(normalize_withdrawal_reason(&"😀".repeat(1001)).is_err());
    assert!(normalize_withdrawal_reason(&"ก".repeat(1000)).is_ok());
    assert!(normalize_withdrawal_reason(&"ก".repeat(1001)).is_err());

    assert!(valid_command_key("withdraw-key-1"));
    assert!(valid_command_key("a.b:c_d-9"));
    assert!(!valid_command_key("short"));
    assert!(!valid_command_key("has space"));
    assert!(!valid_command_key("with/withdraw"));

    let first = withdrawal_event_id("company", "link-1", "withdraw-key-1");
    assert_eq!(
        first,
        withdrawal_event_id("company", "link-1", "withdraw-key-1")
    );
    assert_ne!(
        first,
        withdrawal_event_id("company", "link-1", "withdraw-key-2")
    );
    assert!(first.starts_with("attachment-withdraw-"));
    assert_eq!(first.len(), "attachment-withdraw-".len() + 32);

    for owner in [
        "field_service_visit",
        "project",
        "finance_journal",
        "finance_payment",
    ] {
        assert!(has_native_owner_command(owner), "{owner}");
    }
    for generic in ["legal_item", "messaging_room", "holding_brand", "asset"] {
        assert!(!has_native_owner_command(generic), "{generic}");
    }
}
