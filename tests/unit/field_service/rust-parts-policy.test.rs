//! Original B0 pure data/control-flow oracle. Synthetic ports cannot establish
//! current worker/source/reservation authority or successful database effects.
use erpx_field_service_server::public::parts::*;
use serde_json::Value;
fn oracle() -> Value {
    serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/field_service/rust-parts/conformance.v1.json"
    )))
    .unwrap()
}
fn issues(failure: &FieldServiceWireFailure) -> Value {
    serde_json::json!(failure.issues.iter().map(|i|serde_json::json!({"code":i.code,"path":i.path.iter().map(|p|match p{FieldServiceIssuePath::Field(s)=>serde_json::json!(s),FieldServiceIssuePath::Index(n)=>serde_json::json!(n)}).collect::<Vec<_>>()})).collect::<Vec<_>>())
}
#[test]
fn exact_original_worker_reviewer_and_state_matrix() {
    let data = oracle();
    let rows = data["authority"].as_array().unwrap();
    assert_eq!(rows.len(), 288);
    for case in rows {
        let source = &case["source"];
        let command =
            normalize_field_service_parts(case["wire"].as_str().unwrap().as_bytes()).unwrap();
        let facts = FieldServicePartsAuthorityFacts {
            technician_user_id: source["technician_id"].as_str().unwrap(),
            actor_user_id: "actor",
            technician_eligible: source["technician_eligible"].as_i64().unwrap() > 0,
            reviewer_eligible: source["can_review"].as_i64().unwrap() > 0,
            selected_can_review: case["options"]["review"].as_bool().unwrap(),
            state: source["status"].as_str().unwrap(),
        };
        match require_parts_authority(&facts, command.input().action()) {
            Ok(decision) => assert_eq!(
                serde_json::json!({"own":decision.own,"manage":decision.manage}),
                case["decision"]["result"],
                "{}",
                case["id"]
            ),
            Err(error) => assert_eq!(
                error.code,
                case["decision"]["error"]["code"].as_str().unwrap(),
                "{}",
                case["id"]
            ),
        }
    }
}
#[test]
fn original_zod_parts_normalization_preserves_raw_receipt_identity_and_ordered_failures() {
    let data = oracle();
    let rows = data["wireCases"].as_array().unwrap();
    assert_eq!(rows.len(), 19);
    for case in rows {
        match normalize_field_service_parts(case["wire"].as_str().unwrap().as_bytes()) {
            Ok(value) => assert_eq!(
                value.receipt_input().as_str(),
                case["expected"]["normalized"].as_str().unwrap(),
                "{}",
                case["id"]
            ),
            Err(error) => {
                assert!(!error.invalid_json, "oracle wires are valid JSON");
                assert_eq!(
                    issues(&error),
                    case["expected"]["error"]["issues"],
                    "{}",
                    case["id"]
                );
            }
        }
    }
}
#[test]
fn original_parts_purchase_classification_is_closed_and_does_not_grant_finance_write() {
    let data = oracle();
    for case in data["purchase"].as_array().unwrap() {
        let action = if case["operation"] == "field.order.reserve-part" {
            FieldServicePartsActionKind::Reserve
        } else {
            FieldServicePartsActionKind::Issue
        };
        assert_eq!(action.operation(), case["operation"].as_str().unwrap());
        assert_eq!(
            parts_capabilities().as_slice(),
            case["expected"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x["capability"].as_str().unwrap())
                .collect::<Vec<_>>()
                .as_slice()
        );
        assert!(
            case["expected"]
                .as_array()
                .unwrap()
                .iter()
                .all(|x| x["purpose"] == "settle-existing")
        );
    }
    assert!(require_future_reservation(100, 100).is_err());
    require_future_reservation(101, 100).unwrap();
}

#[test]
fn original_new_command_preparation_keeps_reservation_quote_and_late_version_order() {
    use erpx_platform_shared_server::public::{
        BusinessError, CommandKey, FailureKind, RecordId, TimestampMillis,
    };
    use erpx_workflow_server::public::commands::CommandJson;
    use std::{
        future::Future,
        sync::Mutex,
        task::{Context, Poll, Waker},
    };
    struct Prepared {
        consumption: String,
        journal: String,
        value: i64,
    }
    struct Ports {
        options: Value,
        calls: Mutex<Vec<Value>>,
    }
    impl FieldServicePartsPreparationPorts for Ports {
        type Source = Value;
        type Reservation = String;
        type Consumption = Prepared;
        type Error = BusinessError;
        async fn require_action(
            &mut self,
            source: &Value,
            command: &FieldServicePartsCommand,
        ) -> Result<(), BusinessError> {
            require_parts_authority(
                &FieldServicePartsAuthorityFacts {
                    technician_user_id: source["technician_id"].as_str().unwrap(),
                    actor_user_id: "actor",
                    technician_eligible: source["technician_eligible"].as_i64().unwrap() > 0,
                    reviewer_eligible: source["can_review"].as_i64().unwrap() > 0,
                    selected_can_review: self.options["review"].as_bool().unwrap_or(false),
                    state: source["status"].as_str().unwrap(),
                },
                command.input().action(),
            )?;
            Ok(())
        }
        fn application_now(&self) -> TimestampMillis {
            self.calls
                .lock()
                .unwrap()
                .push(serde_json::json!(["clock"]));
            TimestampMillis::new(1_800_000_000_100)
        }
        async fn reservation(
            &mut self,
            source: &Value,
            id: &str,
        ) -> Result<Option<String>, BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(serde_json::json!(["reservation", source["id"], id]));
            Ok((self.options["noReservation"] != true).then(|| id.into()))
        }
        async fn prepare_consumption(
            &mut self,
            source: &Value,
            reservation: &String,
            command: &FieldServicePartsCommand,
            at: TimestampMillis,
        ) -> Result<Prepared, BusinessError> {
            self.calls.lock().unwrap().push(serde_json::json!([
                "prepareConsumption",
                source["id"],
                reservation,
                command.receipt_input().as_str(),
                command.key().as_str(),
                at.get()
            ]));
            if let Some(value) = self.options["consumptionError"].as_str() {
                let code = match value {
                    "MANUAL_RATE_REQUIRED" => "MANUAL_RATE_REQUIRED",
                    "PART_STOCK_UNAVAILABLE" => "PART_STOCK_UNAVAILABLE",
                    _ => panic!("unknown original oracle failure"),
                };
                return Err(BusinessError::new(
                    if code == "MANUAL_RATE_REQUIRED" {
                        FailureKind::InvalidInput
                    } else {
                        FailureKind::Conflict
                    },
                    code,
                    "Synthetic original preparation refusal",
                ));
            }
            Ok(Prepared {
                consumption: "operational-part-original-key".into(),
                journal: "journal-original-key:parts".into(),
                value: 200,
            })
        }
        fn consumption_facts(value: &Prepared) -> FieldServicePreparedConsumptionFacts<'_> {
            FieldServicePreparedConsumptionFacts {
                consumption_id: &value.consumption,
                journal_id: &value.journal,
                value_minor: value.value,
            }
        }
    }
    let data = oracle();
    let mut observed = 0;
    for case in data["flow"].as_array().unwrap() {
        // Current auth, normalization, exact replay and absent scoped-source handling
        // belong to the real Service/Workflow boundary, not this new-only phase.
        if case["source"].is_null() {
            continue;
        }
        let command = normalize_field_service_parts(case["wire"].as_str().unwrap().as_bytes())
            .unwrap()
            .into_command(
                CommandKey::new("original-key").unwrap(),
                RecordId::new("order").unwrap(),
            );
        let mut ports = Ports {
            options: case["options"].clone(),
            calls: Mutex::new(vec![]),
        };
        let result = {
            let mut future = Box::pin(prepare_new_field_service_parts(
                &mut ports,
                &case["source"],
                &command,
            ));
            match future
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
            {
                Poll::Ready(value) => value,
                Poll::Pending => panic!("synthetic pure ports must be immediately ready"),
            }
        };
        let expected = case["expected"]["calls"].as_array().unwrap();
        let first = expected.iter().position(|call| call[0] == "order").unwrap() + 1;
        let final_call = expected
            .iter()
            .position(|call| call[0] == "commit")
            .unwrap_or(expected.len());
        assert_eq!(
            ports.calls.into_inner().unwrap(),
            expected[first..final_call],
            "{}",
            case["id"]
        );
        match result {
            Ok(plan) => {
                assert!(case["expected"]["error"].is_null(), "{}", case["id"]);
                let transition =
                    CommandJson::parse(expected[final_call][5].as_str().unwrap()).unwrap();
                assert_eq!(
                    field_service_parts_details_json(&command, plan.details()).unwrap(),
                    transition.property("details").unwrap().unwrap(),
                    "{}",
                    case["id"]
                );
                assert_eq!(plan.command().receipt_input(), command.receipt_input());
            }
            Err(error) => assert_eq!(
                error.code,
                case["expected"]["error"]["code"].as_str().unwrap(),
                "{}",
                case["id"]
            ),
        }
        observed += 1;
    }
    assert_eq!(observed, 7);
}

#[test]
fn boundary_preserves_original_utf16_and_ordered_semantic_event_details() {
    use erpx_platform_shared_server::public::{CommandKey, RecordId};
    let reserve=normalize_field_service_parts(r#"{"action":"reserve-part","expectedVersion":1,"warehouseId":"\ud800","productId":"ไทย","quantityMilli":1000,"expiresAt":1800000000101,"reason":"Reserve"}"#.as_bytes()).unwrap().into_command(CommandKey::new("boundary-reserve").unwrap(),RecordId::new("order").unwrap());
    let receipt = field_service_parts_receipt_json(reserve.receipt_input()).unwrap();
    assert_eq!(
        receipt
            .property("warehouseId")
            .unwrap()
            .unwrap()
            .string_utf16_units()
            .unwrap()
            .unwrap(),
        vec![0xd800]
    );
    let details =
        field_service_parts_details_json(&reserve, &FieldServicePartsDetails::Reserve).unwrap();
    assert_eq!(
        details.as_str(),
        r#"{"warehouseId":"\ud800","productId":"ไทย","quantityMilli":1000}"#
    );
    let issue=normalize_field_service_parts(br#"{"action":"issue-part","expectedVersion":2,"reservationId":"r\u0000\ud801","quantityMilli":500,"allocations":[{"lotId":"\ud800","quantityMilli":500,"balanceVersion":1}],"reason":"Issue"}"#).unwrap().into_command(CommandKey::new("boundary-issue").unwrap(),RecordId::new("order").unwrap());
    let original = field_service_parts_receipt_json(issue.receipt_input()).unwrap();
    let units = original
        .property("allocations")
        .unwrap()
        .unwrap()
        .array_elements()
        .unwrap()
        .unwrap()[0]
        .property("lotId")
        .unwrap()
        .unwrap()
        .string_utf16_units()
        .unwrap()
        .unwrap();
    assert_eq!(units, vec![0xd800]);
    let detail = field_service_parts_details_json(
        &issue,
        &FieldServicePartsDetails::Issue {
            consumption_id: "consume".into(),
            cost_minor: 123,
            journal_id: "journal".into(),
        },
    )
    .unwrap();
    assert_eq!(
        detail.as_str(),
        r#"{"reservationId":"r\u0000\ud801","quantityMilli":500,"consumptionId":"consume","costMinor":123,"journalId":"journal"}"#
    );
}

mod tests {
    use erpx_field_service_server::public::work::*;
    use serde_json::json;
    #[test]
    fn retained_application_work_assertions_keep_read_only_and_revoked_actors_waiting() {
        let agreement = json!({"id":"agreement","status":"draft","created_by":"creator","asset_id":null,"requires_asset_capability":0,"can_review":1,"title":"Reviewed plan","customer_name":"Customer","start_date":"2026-10-01","end_date":"2026-10-31","updated_at":42});
        let order = json!({"id":"order","status":"in_visit","technician_id":"technician","created_by":"creator","completed_by":null,"technician_eligible":0,"can_review":0,"asset_id":null,"requires_asset_capability":0,"independent_billing":1,"scheduled_at":100,"exception_reason":null,"ticket_title":"Reported issue","site":"Customer site","customer_name":"Customer","updated_at":42});
        let items = field_service_work_items(&[agreement], std::slice::from_ref(&order), "technician", &[], WorkRights {can_write:true,can_review:false,can_parts:true,settle:true}).unwrap();
        assert_eq!((items[0].queue.as_str(),items[0].can_act),("waiting",false));
        assert_eq!((items[1].queue.as_str(),items[1].can_act),("waiting",false));
        assert_eq!(items[1].blocker.as_ref().and_then(|b|b.as_deref()),Some("Assigned technician is no longer eligible; reviewer reassignment is required"));
        let mut completed=order;completed["status"]=json!("completed");completed["technician_eligible"]=json!(1);completed["can_review"]=json!(1);
        for (aliases,completer) in [(vec!["technician".into()],"someone-else"),(vec![],"linked-reviewer")] {
            completed["completed_by"]=json!(completer);
            let work=field_service_work_items(&[],std::slice::from_ref(&completed),"linked-reviewer",&aliases,WorkRights {can_write:true,can_review:true,can_parts:true,settle:true}).unwrap();
            assert_eq!((work[0].queue.as_str(),work[0].can_act),("waiting",false));
        }
    }
    #[test]
    fn work_uses_exact_assignment_and_person_aliases_for_independence() {
        let agreement = json!({"id":"g","status":"draft","created_by":"alias","asset_id":null,"requires_asset_capability":0,"can_review":1,"title":"Plan","customer_name":"Customer","start_date":"2026-01-01","end_date":"2026-12-31","updated_at":1});
        let order = json!({"id":"o","status":"completed","technician_id":"alias","created_by":"other","completed_by":"other","technician_eligible":1,"can_review":1,"asset_id":null,"requires_asset_capability":0,"independent_billing":1,"scheduled_at":null,"exception_reason":null,"ticket_title":"Ticket","site":"Site","customer_name":"Customer","updated_at":2});
        let aliases = vec!["alias".to_owned()];
        let items = field_service_work_items(
            &[agreement],
            &[order],
            "actor",
            &aliases,
            WorkRights {
                can_write: true,
                can_review: true,
                can_parts: true,
                settle: true,
            },
        )
        .unwrap();
        assert!(!items[0].can_act);
        assert_eq!(items[0].relationships, ["approval"]);
        assert!(!items[1].can_act);
        assert_eq!(items[1].relationships, ["team"]);
    }
    #[test]
    fn terminal_and_settlement_downgrades_preserve_queue_and_fields() {
        let o = json!({"id":"o","status":"billed","technician_id":"actor","created_by":"actor","completed_by":null,"technician_eligible":1,"can_review":0,"asset_id":null,"requires_asset_capability":0,"independent_billing":1,"scheduled_at":123,"exception_reason":null,"ticket_title":"Ticket","site":"Site","customer_name":"Customer","updated_at":2});
        let terminal = field_service_work_items(
            &[],
            std::slice::from_ref(&o),
            "actor",
            &[],
            WorkRights {
                can_write: true,
                can_review: false,
                can_parts: true,
                settle: true,
            },
        )
        .unwrap();
        assert_eq!(terminal[0].queue, "completed");
        assert!(!terminal[0].can_act);
        assert_eq!(terminal[0].due_at, Some(Some(123)));
        let mut open = o;
        open["status"] = json!("in_visit");
        let waiting = field_service_work_items(
            &[],
            &[open],
            "actor",
            &[],
            WorkRights {
                can_write: true,
                can_review: false,
                can_parts: true,
                settle: false,
            },
        )
        .unwrap();
        assert_eq!(waiting[0].queue, "waiting");
        assert!(!waiting[0].can_act);
    }
}

#[test]
fn retained_application_billing_uses_inclusive_warranty_floor_and_original_rate() {
    use erpx_field_service_server::public::visit::visit_billing_price;
    assert_eq!(visit_billing_price(10001,3333,Some("2026-10-06"),"2026-10-06"),(6667,3333,true));
    assert_eq!(visit_billing_price(10001,3333,Some("2026-10-05"),"2026-10-06"),(10001,3333,false));
    assert_eq!(visit_billing_price(10001,3333,None,"2026-10-06"),(10001,3333,false));
}

#[test]
fn service_settlement_keeps_terminal_receipts_and_billing_lineage_authoritative() {
    use erpx_field_service_server::public::package_settlement::*;
    for state in ["retired", "rejected"] {
        for source_valid in [false, true] {
            for terminal_event in [false, true] {
                let fact=agreement_settlement_fact(ServiceSettlementPackage::Base,AgreementSettlementFacts{id:"agreement",version:3,state,asset:false,source_valid,terminal_event}).unwrap();
                assert_eq!(fact.pending,!source_valid||!terminal_event);
            }
        }
    }
    for state in ["cancelled","billed","in_visit"] {
        for source_valid in [false,true] {
            for terminal_event in [false,true] {
                for billing_lineage in [false,true] {
                    let fact=visit_settlement_fact(ServiceSettlementPackage::Base,VisitSettlementFacts{id:"visit",version:4,state,source_valid,asset:false,agreement_asset:false,reservation:false,consumption:false,outstanding_reservation:false,terminal_event,billing_lineage}).unwrap();
                    assert_eq!(fact.pending,!source_valid||state=="in_visit"||!terminal_event||state=="billed"&&!billing_lineage);
                }
            }
        }
    }
}

#[test]
fn a_discharged_spare_does_not_force_unrelated_base_work_to_close() {
    use erpx_field_service_server::public::package_settlement::*;
    for source_valid in [false,true] {
        for outstanding_reservation in [false,true] {
            let fact=visit_settlement_fact(ServiceSettlementPackage::PartsAssets,VisitSettlementFacts{id:"visit",version:5,state:"in_visit",source_valid,asset:false,agreement_asset:false,reservation:true,consumption:true,outstanding_reservation,terminal_event:false,billing_lineage:false}).unwrap();
            assert_eq!(fact.pending,!source_valid||outstanding_reservation);
        }
    }
    assert!(agreement_settlement_fact(ServiceSettlementPackage::PartsAssets,AgreementSettlementFacts{id:"unrelated",version:1,state:"active",asset:false,source_valid:true,terminal_event:false}).is_none());
    assert!(visit_settlement_fact(ServiceSettlementPackage::PartsAssets,VisitSettlementFacts{id:"unrelated",version:1,state:"scheduled",source_valid:true,asset:false,agreement_asset:false,reservation:false,consumption:false,outstanding_reservation:false,terminal_event:false,billing_lineage:false}).is_none());
}

#[test]
fn every_visit_action_has_one_retained_operation_status_and_legal_state_set() {
    use erpx_field_service_server::public::visit::VisitAction;
    let matrix = [
        (
            VisitAction::Schedule,
            "field.order.schedule",
            "scheduled",
            ["open", "scheduled"].as_slice(),
        ),
        (
            VisitAction::Dispatch,
            "field.order.dispatch",
            "dispatched",
            ["scheduled"].as_slice(),
        ),
        (
            VisitAction::Start,
            "field.order.start",
            "in_visit",
            ["dispatched"].as_slice(),
        ),
        (
            VisitAction::Complete,
            "field.order.complete",
            "completed",
            ["in_visit"].as_slice(),
        ),
        (
            VisitAction::Exception,
            "field.order.exception",
            "exception",
            ["dispatched", "in_visit"].as_slice(),
        ),
        (
            VisitAction::Resume,
            "field.order.resume",
            "in_visit",
            ["exception"].as_slice(),
        ),
        (
            VisitAction::Cancel,
            "field.order.cancel",
            "cancelled",
            ["open", "scheduled", "dispatched", "exception"].as_slice(),
        ),
        (
            VisitAction::ReleaseBilling,
            "field.order.release-billing",
            "billed",
            ["completed"].as_slice(),
        ),
    ];
    let all_states = [
        "open",
        "scheduled",
        "dispatched",
        "in_visit",
        "exception",
        "completed",
        "cancelled",
        "billed",
    ];
    for (action, operation, status, allowed) in matrix {
        assert_eq!(action.operation(), operation);
        assert_eq!(action.status(), status);
        for state in all_states {
            assert_eq!(
                action.allows_state(state),
                allowed.contains(&state),
                "{operation} from {state}"
            );
        }
    }
}

#[test]
fn billing_release_requires_the_selected_eligible_reviewer_path() {
    use erpx_field_service_server::public::visit::{VisitAction, VisitAuthorityFacts, require_visit_authority};
    let mut facts = VisitAuthorityFacts {
        technician_user_id: "tech",
        actor_user_id: "tech",
        technician_eligible: true,
        reviewer_eligible: false,
        selected_can_review: false,
        state: "completed",
    };
    let error = require_visit_authority(&facts, VisitAction::ReleaseBilling).unwrap_err();
    assert_eq!(error.code, "INDEPENDENT_BILLING_RELEASE_REQUIRED");
    facts.actor_user_id = "reviewer";
    facts.reviewer_eligible = true;
    facts.selected_can_review = true;
    assert!(require_visit_authority(&facts, VisitAction::ReleaseBilling).is_ok());
    facts.reviewer_eligible = false;
    assert_eq!(
        require_visit_authority(&facts, VisitAction::ReleaseBilling).unwrap_err().code,
        "FIELD_SERVICE_OWNER_REQUIRED"
    );
    facts.reviewer_eligible = true;
    facts.selected_can_review = false;
    assert_eq!(
        require_visit_authority(&facts, VisitAction::ReleaseBilling).unwrap_err().code,
        "FIELD_SERVICE_OWNER_REQUIRED"
    );
}

#[test]
fn field_outbox_projection_covers_every_retained_field_operation() {
    use erpx_field_service_server::public::field_outbox::{ELIGIBLE, QUARANTINE};
    use erpx_field_service_server::public::visit::VisitAction;
    for action in [
        VisitAction::Schedule,
        VisitAction::Dispatch,
        VisitAction::Start,
        VisitAction::Complete,
        VisitAction::Exception,
        VisitAction::Resume,
        VisitAction::Cancel,
        VisitAction::ReleaseBilling,
    ] {
        let operation = action.operation();
        assert!(ELIGIBLE.contains(&format!("'{operation}'")), "{operation}");
    }
    for operation in [
        "field.order.request",
        "field.order.create",
        "field.order.reserve-part",
        "field.order.issue-part",
        "field.agreement.create",
        "field.agreement.activate",
        "field.agreement.reject",
        "field.agreement.retire",
    ] {
        assert!(ELIGIBLE.contains(&format!("'{operation}'")), "{operation}");
    }
    assert!(ELIGIBLE.contains("e.aggregate_type='field_order'"));
    assert!(ELIGIBLE.contains("e.aggregate_type='field_agreement'"));
    for family in ["field.order.%", "field.agreement.%"] {
        assert!(QUARANTINE.contains(&format!("'{family}'")), "{family}");
    }
    assert!(QUARANTINE.starts_with('(') && QUARANTINE.trim_end().ends_with(')'));
}

#[test]
fn field_work_empty_asset_reference_matches_original_typescript_truthiness() {
    use erpx_field_service_server::public::work::{WorkRights, field_service_work_items};
    use serde_json::json;
    // Invoke the actual retired TS function from the immutable native Files
    // cutover parent; no substitute predicate or hand-authored oracle.
    let script=r#"
if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');
const {execFileSync}=await import('node:child_process');
let source;for(const p of ['modules/field-service/server/src/domain/service.ts','packages/server-field_service/src/domain/service.ts']){try{source=execFileSync('git',['show','e4be8bddb^:'+p],{encoding:'utf8'});break}catch{}}if(!source)throw Error('ORIGINAL_FIELD_WORK_SOURCE_MISSING');
const found=source.match(/export function fieldServiceWorkItems\([\s\S]*?\n\}/);if(!found)throw Error('ORIGINAL_FIELD_WORK_SOURCE_MISSING');
const js=new Bun.Transpiler({loader:'ts'}).transformSync(found[0].replace(/^export /,''));
const work=Function(js+'\nreturn fieldServiceWorkItems;')();
const agreement={id:'agreement',status:'draft',created_by:'other',asset_id:null,requires_asset_capability:0,can_review:1,title:'Plan',customer_name:'Customer',start_date:'2026-01-01',end_date:'2026-12-31',updated_at:1};
const order={id:'order',status:'open',technician_id:'actor',created_by:'other',completed_by:null,technician_eligible:1,can_review:0,asset_id:null,requires_asset_capability:0,independent_billing:1,scheduled_at:null,exception_reason:null,ticket_title:'Ticket',site:'Site',customer_name:'Customer',updated_at:2};
const out=[];for(const [asset,required] of [['',0],[null,0],['actual-asset',0],['',1]]){
 const data={agreements:[{...agreement,asset_id:asset,requires_asset_capability:required}],orders:[{...order,asset_id:asset,requires_asset_capability:required}],canWrite:true,canUseParts:false};
 out.push(work(data,'actor',true,[]).map(({queue,canAct})=>({queue,canAct})));
}process.stdout.write(JSON.stringify(out));
"#;
    let output =
        std::process::Command::new(std::env::var("ERPX_BUN_BIN").expect("pinned Bun required"))
            .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."))
            .arg("--conditions=react-server")
            .arg("-e")
            .arg(script)
            .output()
            .unwrap();
    assert!(
        output.status.success(),
        "actual historical Field Work oracle unavailable"
    );
    let oracle: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    for (index, (asset, required)) in [
        (Some(""), 0),
        (None, 0),
        (Some("actual-asset"), 0),
        (Some(""), 1),
    ]
    .into_iter()
    .enumerate()
    {
        let agreement = json!({"id":"agreement","status":"draft","created_by":"other","asset_id":asset,"requires_asset_capability":required,"can_review":1,"title":"Plan","customer_name":"Customer","start_date":"2026-01-01","end_date":"2026-12-31","updated_at":1});
        let order = json!({"id":"order","status":"open","technician_id":"actor","created_by":"other","completed_by":null,"technician_eligible":1,"can_review":0,"asset_id":asset,"requires_asset_capability":required,"independent_billing":1,"scheduled_at":null,"exception_reason":null,"ticket_title":"Ticket","site":"Site","customer_name":"Customer","updated_at":2});
        let items = field_service_work_items(
            &[agreement],
            &[order],
            "actor",
            &[],
            WorkRights {
                can_write: true,
                can_review: true,
                can_parts: false,
                settle: true,
            },
        )
        .unwrap();
        let actual: Vec<_> = items
            .iter()
            .map(|item| json!({"queue":item.queue,"canAct":item.can_act}))
            .collect();
        assert_eq!(json!(actual), oracle[index], "case {index}");
    }
}

#[test]
fn field_detail_visit_file_policy_matches_original_typescript() {
    use erpx_field_service_server::public::detail::can_edit_visit_files;
    // Extract the actual historical expression, including its JS truthiness.
    let script = r#"
if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');
const {execFileSync}=await import('node:child_process');
let source;for(const p of ['modules/field-service/server/src/adapters/service.ts','packages/server-field_service/src/adapters/service.ts']){try{source=execFileSync('git',['show','e4be8bddb^:'+p],{encoding:'utf8'});break}catch{}}if(!source)throw Error('ORIGINAL_FIELD_DETAIL_SOURCE_MISSING');
const found=source.match(/canEditVisitFiles:(.*),\s*\n/);if(!found)throw Error('ORIGINAL_FIELD_DETAIL_SOURCE_MISSING');
const predicate=Function('a','order','visitAccess','partsAccess','hasPermission','return ('+found[1]+');');
const cases=[];
for(const asset of ['',null,'actual-asset'])for(const required of [0,1])
 for(const write of [false,true])for(const visits of [false,true])for(const parts of [false,true])
  for(const status of ['open','billed','cancelled']) {
   const order={asset_id:asset,requires_asset_capability:required,status};
   cases.push(predicate({},order,{settleExisting:visits},{settleExisting:parts},(_a,p)=>p==='records.write'&&write));
  }
process.stdout.write(JSON.stringify(cases));
"#;
    let output =
        std::process::Command::new(std::env::var("ERPX_BUN_BIN").expect("pinned Bun required"))
            .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."))
            .arg("--conditions=react-server")
            .arg("-e")
            .arg(script)
            .output()
            .unwrap();
    assert!(
        output.status.success(),
        "actual historical Field detail oracle unavailable"
    );
    let oracle: Vec<bool> = serde_json::from_slice(&output.stdout).unwrap();
    let mut index = 0;
    for asset in [Some(""), None, Some("actual-asset")] {
        for required in [0, 1] {
            for write in [false, true] {
                for visits in [false, true] {
                    for parts in [false, true] {
                        for status in ["open", "billed", "cancelled"] {
                            let has_asset = asset.is_some_and(|id| !id.is_empty()) || required > 0;
                            assert_eq!(can_edit_visit_files(write, visits, parts, has_asset, status), oracle[index], "case {index}: asset={asset:?}, required={required}, write={write}, visits={visits}, parts={parts}, status={status}");
                            index += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(index, oracle.len());
}
