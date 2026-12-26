use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_procurement_server::public::rfq_award::*;
use erpx_procurement_server::public::rfq_request_status::rfq_source_blocked;
use erpx_procurement_server::public::rfq_transition::*;
use erpx_procurement_server::public::rfq_transition_normalization::normalize_rfq_transition;
use erpx_records_server::public::rfq_request_source::RfqRequestFacts;
use erpx_workflow_server::public::source_ordered_json::SourceOrderedJson;
#[path = "../../../platform/composition/src/procurement_rfq_approval.rs"]
mod rfq_approval;
#[path = "../../support/procurement/rfq-designated-step.rs"]
mod designated;
#[path = "../../../platform/composition/src/procurement_rfq_quantity.rs"]
mod rfq_quantity;

#[test]
fn requisition_quantities_match_typescript_math_and_exception_classes() {
    use rfq_quantity::{RfqQuantityError, rfq_quotation_quantities};
    let cases = [
        r#"[]"#,
        r#"[{"quantity":"1"},{"quantity":" 1.2500 "}]"#,
        r#"[{"quantity":"9007199254740.991"}]"#,
        r#"[{"quantity":"9007199254740.992"}]"#,
        r#"[{"quantity":"1.0001"}]"#,
        r#"[{"quantity":"-2"}]"#,
        r#"[{"quantity":"0"}]"#,
        r#"[{"quantity":"1."}]"#,
        r#"[{"quantity":"+1"}]"#,
        r#"[{"quantity":"\ufeff1.01\u00a0"}]"#,
        r#"[{"quantity":"\ud800"}]"#,
        r#"[null]"#,
        r#"[{}]"#,
        r#"[{"quantity":null}]"#,
        r#"[{"quantity":5}]"#,
        r#"null"#,
        r#"{}"#,
        "[",
    ];
    // Retired TS oracle: expected values pinned from commerce-math quantityMilli at the
    // retirement pin; the Rust mapping below is the code under test.
    let expected: serde_json::Value = serde_json::from_str(r#"[{"values":[]},{"values":[1000,1250]},{"values":[9007199254740991]},{"name":"Error","message":"Money amount is too large."},{"name":"Error","message":"Money supports at most 3 decimal places."},{"name":"Error","message":"Quantity must be positive."},{"name":"Error","message":"Quantity must be positive."},{"name":"Error","message":"Money must be a decimal string."},{"name":"Error","message":"Money must be a decimal string."},{"values":[1010]},{"name":"Error","message":"Money must be a decimal string."},{"name":"TypeError"},{"name":"TypeError"},{"name":"TypeError"},{"name":"TypeError"},{"name":"TypeError"},{"name":"TypeError"},{"name":"SyntaxError"}]"#).unwrap();
    let actual:Vec<serde_json::Value>=cases.iter().map(|raw|match rfq_quotation_quantities(raw) {
        Ok(values)=>serde_json::json!({"values":values}),
        Err(RfqQuantityError::JsonSyntax)=>serde_json::json!({"name":"SyntaxError"}),
        Err(RfqQuantityError::ItemsNull|RfqQuantityError::ItemsNotArray|RfqQuantityError::ItemNull|RfqQuantityError::QuantityMissing|RfqQuantityError::QuantityNull|RfqQuantityError::QuantityNotString)=>serde_json::json!({"name":"TypeError"}),
        Err(RfqQuantityError::DecimalInvalid)=>serde_json::json!({"name":"Error","message":"Money must be a decimal string."}),
        Err(RfqQuantityError::DecimalPrecision)=>serde_json::json!({"name":"Error","message":"Money supports at most 3 decimal places."}),
        Err(RfqQuantityError::DecimalRange)=>serde_json::json!({"name":"Error","message":"Money amount is too large."}),
        Err(RfqQuantityError::QuantityNonpositive)=>serde_json::json!({"name":"Error","message":"Quantity must be positive."}),
    }).collect();
    assert_eq!(serde_json::json!(actual), expected);
    let large = format!("[{{\"quantity\":\"{}1\"}}]", "0".repeat(2_100_000));
    assert_eq!(rfq_quotation_quantities(&large), Ok(vec![1000]));
}

#[test]
fn quotation_allocation_numeric_and_duplicate_keys_match_javascript() {
    use erpx_procurement_server::public::rfq_request_allocations::RfqRequestAllocation;
    use rfq_quantity::rfq_quotation_allocation_amounts;
    let rows = vec![
        RfqRequestAllocation {
            ordinal: None,
            allocated_milli_decimal: "5".into(),
        },
        RfqRequestAllocation {
            ordinal: Some(0),
            allocated_milli_decimal: "20".into(),
        },
        RfqRequestAllocation {
            ordinal: Some(1),
            allocated_milli_decimal: "9007199254740993".into(),
        },
        RfqRequestAllocation {
            ordinal: Some(-1),
            allocated_milli_decimal: "1".into(),
        },
    ];
    let actual = rfq_quotation_allocation_amounts(&[1000, 2500], &rows).unwrap();
    // Retired TS oracle: Map lookup by ordinal (null->0) with JS Number conversion,
    // pinned at the retirement pin (9007199254740993 rounds to 9007199254740992).
    let expected: Vec<(i64, f64, f64)> =
        serde_json::from_str("[[1000,20,980],[2500,9007199254740992,0]]").unwrap();
    assert_eq!(
        actual
            .iter()
            .map(|v| (v.requested_milli, v.allocated_milli, v.remaining_milli))
            .collect::<Vec<_>>(),
        expected
    );
}

#[test]
fn allocation_materialization_uses_postgres_adapter_safe_number_before_item_mapping() {
    use erpx_procurement_server::public::rfq_request_allocations::RfqRequestAllocation;
    use rfq_quantity::{RfqItemMapError, rfq_quotation_items_json};
    let rows = vec![RfqRequestAllocation {
        ordinal: Some(99),
        allocated_milli_decimal: "9007199254740992".into(),
    }];
    // The out-of-range allocation is rejected before item mapping validates the
    // quantity, mirroring the TS adapter safeNumber RangeError precedence (retired
    // oracle pinned at the retirement pin: RangeError:DATABASE_NUMBER_OUT_OF_RANGE).
    assert!(matches!(
        rfq_quotation_items_json(r#"[{"quantity":"bad"}]"#, &rows),
        Err(RfqItemMapError::DatabaseNumberOutOfRange)
    ));
}

#[test]
fn quotation_items_preserve_full_javascript_spread_and_unit_fallback() {
    use erpx_procurement_server::public::rfq_request_allocations::RfqRequestAllocation;
    use rfq_quantity::rfq_quotation_items_json;
    let raw = r#"[{"z":"extra","2":"integer-key","quantity":"1.5","unit":"old","requestedMilli":"old","nested":{"x":"\ud800"},"unit":"","\ud800":"key"},{"unit":{"custom":1},"quantity":"2.0000","allocatedMilli":"old","remainingMilli":null,"name":"quoted"},{"quantity":"1","unit":true,"1":3,"__proto__":{"safe":true}},{"quantity":"1","unit":1e999}]"#;
    let huge = "9007199254740991".to_owned();
    let rows = vec![
        RfqRequestAllocation {
            ordinal: Some(0),
            allocated_milli_decimal: "1500".into(),
        },
        RfqRequestAllocation {
            ordinal: Some(1),
            allocated_milli_decimal: "1".into(),
        },
        RfqRequestAllocation {
            ordinal: Some(2),
            allocated_milli_decimal: huge.clone(),
        },
    ];
    let actual = rfq_quotation_items_json(raw, &rows).unwrap();
    // Retired TS oracle: JS spread mapping pinned at the retirement pin, including
    // integer-key ordering, lone-surrogate escapes and __proto__ retention.
    let expected: serde_json::Value = serde_json::from_str(r#"{"json":"[{\"2\":\"integer-key\",\"z\":\"extra\",\"quantity\":\"1.5\",\"unit\":\"each\",\"requestedMilli\":1500,\"nested\":{\"x\":\"\\ud800\"},\"\\ud800\":\"key\",\"allocatedMilli\":1500,\"remainingMilli\":0},{\"unit\":{\"custom\":1},\"quantity\":\"2.0000\",\"allocatedMilli\":1,\"remainingMilli\":1999,\"name\":\"quoted\",\"requestedMilli\":2000},{\"1\":3,\"quantity\":\"1\",\"unit\":true,\"__proto__\":{\"safe\":true},\"requestedMilli\":1000,\"allocatedMilli\":9007199254740991,\"remainingMilli\":0},{\"quantity\":\"1\",\"unit\":null,\"requestedMilli\":1000,\"allocatedMilli\":0,\"remainingMilli\":1000}]","fullyAllocated":false,"unitMatchesEach":[true,false,false,false]}"#).unwrap();
    assert_eq!(actual.json, expected["json"].as_str().unwrap());
    assert_eq!(
        actual.fully_allocated,
        expected["fullyAllocated"].as_bool().unwrap()
    );
    let each: Vec<u16> = "each".encode_utf16().collect();
    let matches: Vec<bool> = (0..4)
        .map(|index| actual.unit_strictly_equals(index, &each))
        .collect();
    assert_eq!(serde_json::json!(matches), expected["unitMatchesEach"]);
    assert!(
        matches!(actual.effective_unit(3),Some(rfq_quantity::RfqEffectiveUnit::Number(n)) if n.is_infinite())
    );
    assert!(rfq_quotation_items_json("[]", &[]).unwrap().fully_allocated);
}

#[test]
fn designated_request_step_matches_javascript_json_and_scope_projection() {
    use designated::{RfqDesignatedStep, rfq_designated_step};
    let cases = [
        r#"{}"#,
        "null",
        "false",
        "{",
        r#"{"route":null}"#,
        r#"{"route":{}}"#,
        r#"{"route":{"steps":[]}}"#,
        r#"{"route":{"steps":[{"userId":"actor","snapshot":{"departmentPolicyVersion":3}}]}}"#,
        r#"{"currentStep":1,"route":{"steps":[{}, {"userId":"other","snapshot":{"departmentPolicyVersion":3}}]}}"#,
        r#"{"currentStep":"\ud800","route":{"steps":{"\ud800":{"userId":"actor","snapshot":{"departmentPolicyVersion":"yes"}}}}}"#,
        r#"{"currentStep":"01","route":{"steps":[{"userId":"actor","snapshot":{"departmentPolicyVersion":4}}]}}"#,
        r#"{"currentStep":true,"route":{"steps":{"true":{"userId":"actor","snapshot":{"departmentPolicyVersion":true}}}}}"#,
        r#"{"route":{"steps":[{"userId":"actor","snapshot":{"departmentPolicyVersion":0}}]}}"#,
        r#"{"currentStep":[1],"route":{"steps":{"1":{"userId":"actor","snapshot":{"departmentPolicyVersion":1}}}}}"#,
        r#"{"currentStep":{},"route":{"steps":{"[object Object]":{"userId":"actor","snapshot":{"departmentPolicyVersion":3}}}}}"#,
        r#"{"currentStep":{"toString":null},"route":{"steps":[]}}"#,
        r#"{"currentStep":1e400,"route":{"steps":{"Infinity":{"userId":"actor","snapshot":{"departmentPolicyVersion":4}}}}}"#,
    ];
    // Retired TS oracle: designated-step projection pinned at the retirement pin.
    let expected: serde_json::Value = serde_json::from_str(r#"[["none"],["null-property"],["none"],["syntax"],["none"],["null-property"],["none"],["policy"],["none"],["policy"],["none"],["policy"],["none"],["policy"],["policy"],["null-property"],["policy"]]"#).unwrap();
    let actual: Vec<serde_json::Value> = cases
        .iter()
        .map(
            |raw| match rfq_designated_step(raw, |user| user == "actor" || user == "alias") {
                RfqDesignatedStep::None => serde_json::json!(["none"]),
                RfqDesignatedStep::DepartmentPolicy => serde_json::json!(["policy"]),
                RfqDesignatedStep::JsonSyntax => serde_json::json!(["syntax"]),
                RfqDesignatedStep::NullProperty => serde_json::json!(["null-property"]),
                RfqDesignatedStep::PropertyKeyTypeError => serde_json::json!(["null-property"]),
                RfqDesignatedStep::RuntimeCoercionUnproven => panic!("case needs runtime coercion"),
            },
        )
        .collect();
    assert_eq!(serde_json::json!(actual), expected);
}

#[test]
fn designated_step_property_key_handles_deep_nested_arrays_without_recursion() {
    let depth = 20_000;
    let raw = format!(
        "{{\"currentStep\":{}1{},\"route\":{{\"steps\":[]}}}}",
        "[".repeat(depth),
        "]".repeat(depth)
    );
    assert_eq!(
        designated::rfq_designated_step(&raw, |_| true),
        designated::RfqDesignatedStep::RuntimeCoercionUnproven
    );
    // Retired TS oracle: JS raised RangeError on the 20k-deep key and resolved
    // undefined at 200-deep; the Rust guard stays unproven at both depths below.
    let normal = format!(
        "{{\"currentStep\":{}1{},\"route\":{{\"steps\":[]}}}}",
        "[".repeat(200),
        "]".repeat(200)
    );
    assert_eq!(
        designated::rfq_designated_step(&normal, |_| true),
        designated::RfqDesignatedStep::RuntimeCoercionUnproven
    );
}

#[test]
fn request_prior_reviewer_matches_javascript_some_and_short_circuit() {
    use rfq_approval::{RfqPriorReviewer, rfq_prior_reviewer};
    let cases = [
        "{}",
        "null",
        "{",
        r#"{"decisions":{}}"#,
        r#"{"decisions":[null]}"#,
        r#"{"decisions":[{"userId":"actor"},null]}"#,
        r#"{"decisions":[{"userId":"other"},null]}"#,
        r#"{"decisions":null,"decidedBy":"alias"}"#,
        r#"{"decisions":[false,4,"text"]}"#,
        r#"{"decisions":[{"userId":"\ud800"}],"decidedBy":"actor"}"#,
    ];
    // Retired TS oracle: prior-reviewer projection pinned at the retirement pin.
    let expected: Vec<String> = serde_json::from_str(
        r#"["no","type","syntax","type","type","yes","type","yes","no","yes"]"#,
    )
    .unwrap();
    let actual: Vec<&str> = cases
        .iter()
        .map(
            |raw| match rfq_prior_reviewer(raw, |id| id == "actor" || id == "alias") {
                RfqPriorReviewer::Yes => "yes",
                RfqPriorReviewer::No => "no",
                RfqPriorReviewer::JsonSyntax => "syntax",
                RfqPriorReviewer::PropertyTypeError => "type",
            },
        )
        .collect();
    assert_eq!(actual, expected);
}

fn fixture() -> (RfqAward, RfqPurchaseOrder) {
    (
        RfqAward {
            status: "approved".into(),
            request_id: Some("request".into()),
            selected_offer_id: Some("offer".into()),
            order_id: Some("order".into()),
            warehouse_id: "warehouse".into(),
            needed_date: "2026-12-01".into(),
            demands: vec![RfqAwardDemand {
                id: "line".into(),
                product_id: "product".into(),
                quantity_milli: 1250,
            }],
            offers: vec![RfqAwardOffer {
                id: "offer".into(),
                supplier_id: "supplier".into(),
                valid_until: "2026-11-30".into(),
            }],
            offer_lines: vec![RfqAwardOfferLine {
                offer_id: "offer".into(),
                rfq_line_id: "line".into(),
                price_minor: 1234,
                tax_bps: 700,
            }],
        },
        RfqPurchaseOrder {
            kind: "purchase".into(),
            request_id: Some("request".into()),
            party_id: "supplier".into(),
            warehouse_id: "warehouse".into(),
            due_date: "2026-12-01".into(),
            order_date: "2026-11-29".into(),
            lines: vec![RfqPurchaseOrderLine {
                product_id: "product".into(),
                quantity_milli: 1250,
                price_minor: 1234,
                tax_bps: 700,
            }],
        },
    )
}

#[test]
fn award_comparison_preserves_error_precedence_and_edit_rules() {
    let (mut award, mut order) = fixture();
    assert_eq!(
        assert_rfq_order(&award, &order, "order", false, "2026-11-30")
            .unwrap()
            .id,
        "offer"
    );
    order.kind = "sale".into();
    order.request_id = None;
    assert_eq!(
        assert_rfq_order(&award, &order, "order", false, "2026-12-01")
            .unwrap_err()
            .code,
        "RFQ_AWARD_REQUIRED"
    );
    order.kind = "purchase".into();
    assert_eq!(
        assert_rfq_order(&award, &order, "order", false, "2026-12-01")
            .unwrap_err()
            .code,
        "RFQ_REQUEST_LINK_REQUIRED"
    );
    order.request_id = Some("request".into());
    order.lines[0].tax_bps = 701;
    assert_eq!(
        assert_rfq_order(&award, &order, "order", false, "2026-12-01")
            .unwrap_err()
            .code,
        "RFQ_AWARD_MISMATCH"
    );
    order.lines[0].tax_bps = 700;
    assert_eq!(
        assert_rfq_order(&award, &order, "order", false, "2026-12-01")
            .unwrap_err()
            .code,
        "RFQ_QUOTE_EXPIRED"
    );
    award.status = "ordered".into();
    order.request_id = None;
    assert!(assert_rfq_order(&award, &order, "order", true, "2027-01-01").is_ok());
    assert_eq!(
        assert_rfq_order(&award, &order, "different", true, "2027-01-01")
            .unwrap_err()
            .code,
        "RFQ_AWARD_REQUIRED"
    );
}

#[test]
fn award_comparison_matches_typescript_source() {
    // Retired TS oracle: assertRfqOrder results pinned at the retirement pin.
    let expected: Vec<String> = serde_json::from_str(
        r#"["offer","RFQ_AWARD_REQUIRED","RFQ_REQUEST_LINK_REQUIRED","RFQ_AWARD_MISMATCH","RFQ_QUOTE_EXPIRED","offer","RFQ_AWARD_REQUIRED"]"#,
    )
    .unwrap();
    let (award, base) = fixture();
    let mut results = vec![
        assert_rfq_order(&award, &base, "order", false, "2026-11-30")
            .unwrap()
            .id
            .clone(),
    ];
    let mut input = base.clone();
    input.kind = "sale".into();
    input.request_id = None;
    results.push(
        assert_rfq_order(&award, &input, "order", false, "2026-12-01")
            .unwrap_err()
            .code
            .into(),
    );
    input.kind = "purchase".into();
    results.push(
        assert_rfq_order(&award, &input, "order", false, "2026-12-01")
            .unwrap_err()
            .code
            .into(),
    );
    input.request_id = Some("request".into());
    input.lines[0].tax_bps = 701;
    results.push(
        assert_rfq_order(&award, &input, "order", false, "2026-12-01")
            .unwrap_err()
            .code
            .into(),
    );
    results.push(
        assert_rfq_order(&award, &base, "order", false, "2026-12-01")
            .unwrap_err()
            .code
            .into(),
    );
    input = base.clone();
    input.request_id = None;
    results.push(
        assert_rfq_order(&award, &input, "order", true, "2027-01-01")
            .unwrap()
            .id
            .clone(),
    );
    results.push(
        assert_rfq_order(&award, &base, "different", true, "2027-01-01")
            .unwrap_err()
            .code
            .into(),
    );
    assert_eq!(results, expected);
}

#[test]
fn transition_order_matches_typescript_application() {
    // Retired TS oracle: application transition results pinned at the retirement pin.
    let expected: serde_json::Value = serde_json::from_str(r#"[{"status":"review","selected":"offer","calls":0},{"error":"RFQ_CURRENT_OFFER_REQUIRED","calls":0},{"error":"RFQ_REQUEST_CHANGED","calls":0},{"status":"approved","selected":"offer","calls":1},{"error":"RFQ_INDEPENDENT_APPROVER_REQUIRED","calls":1},{"error":"DENIED","calls":1},{"error":"RFQ_RETURN_INVALID","calls":1},{"status":"cancelled","selected":"offer","calls":1},{"status":"cancelled","selected":"offer","calls":1},{"error":"RFQ_CANCEL_INVALID","calls":0},{"error":"DENIED","calls":1}]"#).unwrap();
    use RfqTransitionAction::*;
    let cases = [
        (Submit, "collecting", false, true, false, false),
        (Submit, "collecting", false, true, false, true),
        (Submit, "approved", true, true, false, false),
        (Approve, "review", false, true, false, false),
        (Approve, "review", false, false, false, false),
        (Approve, "collecting", false, true, true, false),
        (Return, "collecting", false, true, false, false),
        (Cancel, "approved", true, true, false, false),
        (Cancel, "approved", false, true, false, false),
        (Cancel, "ordered", false, true, true, false),
        (Approve, "review", false, true, true, false),
    ];
    let mut actual = Vec::new();
    for (action, status, blocked, can_approve, deny, expired) in cases {
        let facts = RfqTransitionFacts {
            status: status.into(),
            source_blocked: blocked,
            selected_offer_id: Some("offer".into()),
            current_offers: vec![RfqCurrentOffer {
                id: "offer".into(),
                valid_until: if expired { "2026-01-01" } else { "2026-12-01" }.into(),
            }],
            can_approve,
            creator_is_actor: false,
        };
        let mut calls = 0;
        let result = decide_rfq_transition(&facts, action, Some("offer"), "2026-11-15", || {
            calls += 1;
            if deny {
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "DENIED",
                    "denied",
                ))
            } else {
                Ok(())
            }
        });
        actual.push(match result {Ok(decision)=>serde_json::json!({"status":decision.status,"selected":decision.selected_offer_id,"calls":calls}),Err(error)=>serde_json::json!({"error":error.code,"calls":calls})});
    }
    assert_eq!(serde_json::json!(actual), expected);
}

#[test]
fn normalized_transition_matches_actual_zod_property_order_and_boundaries() {
    let cases=vec![r#"{"reason":"  reason  ","extra":true,"offerId":"id","expectedVersion":3,"action":"submit"}"#.to_owned(),r#"{"action":"cancel","expectedVersion":1,"reason":"\ufeff😀ab\u00a0"}"#.into(),r#"{"action":"return","expectedVersion":9007199254740991,"offerId":"\ud800","reason":"abc"}"#.into(),r#"{"action":"offer","expectedVersion":1,"reason":"abc"}"#.into(),r#"{"action":"submit","expectedVersion":0,"reason":"abc"}"#.into(),r#"{"action":"submit","expectedVersion":1.5,"reason":"abc"}"#.into(),r#"{"action":"submit","expectedVersion":9007199254740992,"reason":"abc"}"#.into(),r#"{"action":"submit","expectedVersion":1,"offerId":"","reason":"abc"}"#.into(),r#"{"action":"submit","expectedVersion":1,"reason":"😀a"}"#.into(),format!("{{\"action\":\"submit\",\"expectedVersion\":1,\"offerId\":\"{}\",\"reason\":\"abc\"}}","x".repeat(2*1024*1024+20))];
    // Retired TS oracle: Zod normalization pinned at the retirement pin. The
    // oversized offerId case is accepted verbatim, so it is rebuilt, not embedded.
    let expected: Vec<Option<String>> = vec![
        Some(r#"{"action":"submit","expectedVersion":3,"offerId":"id","reason":"reason"}"#.into()),
        Some("{\"action\":\"cancel\",\"expectedVersion\":1,\"reason\":\"😀ab\"}".into()),
        Some(r#"{"action":"return","expectedVersion":9007199254740991,"offerId":"\ud800","reason":"abc"}"#.into()),
        None,
        None,
        None,
        None,
        None,
        None,
        Some(format!(
            "{{\"action\":\"submit\",\"expectedVersion\":1,\"offerId\":\"{}\",\"reason\":\"abc\"}}",
            "x".repeat(2 * 1024 * 1024 + 20)
        )),
    ];
    let actual: Vec<Option<String>> = cases
        .iter()
        .map(|raw| {
            normalize_rfq_transition(&SourceOrderedJson::parse(raw).unwrap())
                .ok()
                .map(|v| v.json().stringify())
        })
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn request_status_matches_typescript_short_circuit_and_json_semantics() {
    // Retired TS oracle: sourceBlocked results pinned at the retirement pin.
    let expected: serde_json::Value = serde_json::from_str(
        r#"[false,false,false,true,true,true,true,false,false,"error","error",false]"#,
    )
    .unwrap();
    let base = RfqRequestFacts {
        kind: "purchase".into(),
        state: "in_progress".into(),
        evidence_version: 7,
        items_json: "[]".into(),
        approval_json: r#"{"decision":"approved"}"#.into(),
    };
    let result = |request: Option<&str>,
                  status: &str,
                  version: Option<i64>,
                  source: Option<&RfqRequestFacts>| match rfq_source_blocked(
        request,
        status,
        version,
        Some("[]"),
        source,
    ) {
        Ok(v) => serde_json::json!(v),
        Err(_) => serde_json::json!("error"),
    };
    let mut actual = vec![result(Some("request"), "review", Some(7), Some(&base))];
    let mut source = base.clone();
    source.approval_json = "invalid".into();
    actual.push(result(Some("request"), "ordered", Some(7), Some(&source)));
    actual.push(result(Some(""), "review", Some(7), None));
    actual.push(result(Some("request"), "review", Some(7), None));
    source.state = "draft".into();
    actual.push(result(Some("request"), "review", Some(7), Some(&source)));
    source.state = "in_progress".into();
    source.evidence_version = 8;
    actual.push(result(Some("request"), "review", Some(7), Some(&source)));
    source.evidence_version = 7;
    source.items_json = "[ ]".into();
    actual.push(result(Some("request"), "review", Some(7), Some(&source)));
    source = base.clone();
    source.approval_json = r#"{"decision":"denied","decision":"approved"}"#.into();
    actual.push(result(Some("request"), "review", Some(7), Some(&source)));
    source.approval_json = r#"{"x":"\ud800","decision":"approved"}"#.into();
    actual.push(result(Some("request"), "review", Some(7), Some(&source)));
    source.approval_json = "null".into();
    actual.push(result(Some("request"), "review", Some(7), Some(&source)));
    source.approval_json = "invalid".into();
    actual.push(result(Some("request"), "review", Some(7), Some(&source)));
    source = base.clone();
    source.evidence_version = 9_007_199_254_740_993;
    actual.push(result(
        Some("request"),
        "review",
        Some(9_007_199_254_740_992),
        Some(&source),
    ));
    assert_eq!(serde_json::json!(actual), expected);
}
