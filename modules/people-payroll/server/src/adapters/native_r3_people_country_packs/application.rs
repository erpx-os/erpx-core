//! Query/write ports and use cases for the native R3 country-packs slice.
//! No SQL here: the Postgres adapter owns statements and the domain owns
//! validation, DTOs and error codes. The two write use cases mirror the
//! retained TS application functions (`createCountryPack`,
//! `transitionCountryPack` in `application/people-payroll.ts`) in gate
//! order; the store executes reads, the status guard and statements
//! inside the caller's transaction, and the receipt/audit/outbox finish
//! follows the payroll-run writes ledger shape.

use super::domain::{
    CountryPackActor, CountryPackRow, CreateCountryPackInput, CreateCountryPackResult,
    PackReadRow, ReceiptRow, TransitionCountryPackInput, TransitionCountryPackResult,
    allowed_transition, command_key_required, conflict, recognized_pack, recognized_pack_strict,
    require_permission, unavailable, valid_command_key,
};

/// Boxed future returned by the owner reader, writer and store.
pub type CountryPackFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;
use crate::adapters::native_r3_payroll_deferred::sha256_hex;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{future::Future, pin::Pin};

/// Owner reader behind the axum router. Composition injects the Pg-backed
/// implementation; the HTTP layer transports only the bounded Company value.
pub trait CountryPacksRead: Send + Sync {
    fn packs<'a>(&'a self, company: &'a str) -> CountryPackFuture<'a, Vec<CountryPackRow>>;
}

/// Owner write service behind the axum router (one caller transaction per
/// command). Composition binds the Pg-backed implementation per Holding pool.
pub trait CountryPacksWrite: Send + Sync {
    fn create<'a>(
        &'a self,
        actor: &'a CountryPackActor,
        input: &'a CreateCountryPackInput,
        key: &'a str,
    ) -> CountryPackFuture<'a, Value>;

    fn transition<'a>(
        &'a self,
        actor: &'a CountryPackActor,
        pack_id: &'a str,
        input: &'a TransitionCountryPackInput,
        key: &'a str,
    ) -> CountryPackFuture<'a, Value>;
}

/// `people.country-pack.create` insert binds (statement 17 order).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsertPack {
    pub id: String,
    pub country_code: String,
    pub version: String,
    pub rules_json: String,
    pub export_formats_json: String,
    pub user_id: String,
    pub now: i64,
    pub adapter_id: Option<String>,
    pub source_digest: Option<String>,
    pub effective_from: Option<String>,
    pub effective_to: Option<String>,
}

/// Receipt/audit/outbox finish request (payroll-run ledger shape).
#[derive(Clone, Debug)]
pub struct FinishRequest {
    pub key: String,
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub version: i64,
    pub now: i64,
    pub user_id: String,
    pub assignment_id: String,
    pub authority_json: String,
    pub company_id: String,
}

/// Owner store bound to one caller transaction. `current_receipt` reads
/// the workflow command ledger; `legacy_receipt` reads the retained
/// `hr_command_receipts` row the TS `command()` helper treats as a
/// context-free legacy command.
pub trait CountryPackWriteStore: Send {
    fn current_receipt<'a>(&'a mut self, key: &'a str) -> CountryPackFuture<'a, Option<ReceiptRow>>;

    fn legacy_receipt<'a>(&'a mut self, key: &'a str) -> CountryPackFuture<'a, bool>;

    fn finish<'a>(&'a mut self, request: &'a FinishRequest) -> CountryPackFuture<'a, ()>;

    fn insert_pack<'a>(&'a mut self, pack: &'a InsertPack) -> CountryPackFuture<'a, ()>;

    /// Retained statement 4 (`stageReceiptEffect`): hr receipt row.
    fn insert_hr_receipt<'a>(
        &'a mut self,
        key: &'a str,
        operation: &'a str,
        digest: &'a str,
        result_json: &'a str,
        now: i64,
    ) -> CountryPackFuture<'a, ()>;

    fn read_pack<'a>(&'a mut self, pack_id: &'a str) -> CountryPackFuture<'a, Option<PackReadRow>>;

    /// `pp_guard_country_pack_status` EXISTS condition; `fail` is raised
    /// when the guarded row no longer matches.
    fn guard_pack_status<'a>(
        &'a mut self,
        pack_id: &'a str,
        status: &'a str,
        record_version: i64,
        source_digest: Option<&'a str>,
        fail: BusinessError,
    ) -> CountryPackFuture<'a, ()>;

    fn update_pack<'a>(
        &'a mut self,
        status: &'a str,
        proof: &'a str,
        user_id: &'a str,
        now: i64,
        pack_id: &'a str,
    ) -> CountryPackFuture<'a, ()>;

    /// Workflow `decision_evidence` insert (`wf_native_payroll_owner_facts_14`).
    #[allow(clippy::too_many_arguments)]
    fn insert_decision_evidence<'a>(
        &'a mut self,
        id: &'a str,
        command_id: &'a str,
        pack_id: &'a str,
        action: &'a str,
        user_id: &'a str,
        assignment_id: &'a str,
        reviewed_version: i64,
        input_digest: &'a str,
        now: i64,
    ) -> CountryPackFuture<'a, ()>;
}

/// Retained workflow request hash (`native-people-payroll-commit.ts`):
/// sha256 over `{actor,assignment,role,authority,company,branch,
/// department,operation,recordId,input}`. The gateway actor carries no
/// authority object, so `authority` is `null` (documented deviation,
/// shared with the payroll-run writes slice). Keys are sorted by the
/// serde_json map, the same retained-hash deviation as that slice.
pub fn request_hash(
    actor: &CountryPackActor,
    operation: &str,
    record_id: &str,
    input: &Value,
) -> String {
    let image = serde_json::json!({
        "actor": actor.user_id,
        "assignment": actor.assignment_id,
        "role": actor.role,
        "authority": null,
        "company": actor.company_id,
        "branch": actor.branch_id,
        "department": actor.department_id,
        "operation": operation,
        "recordId": record_id,
        "input": input,
    });
    sha256_hex(&image.to_string())
}

/// Retained create digest (`command()` helper in the TS application):
/// sha256 over `{input,userId,assignmentId,role,authority}`.
pub fn command_digest(actor: &CountryPackActor, input: &Value) -> String {
    let image = serde_json::json!({
        "input": input,
        "userId": actor.user_id,
        "assignmentId": actor.assignment_id,
        "role": actor.role,
        "authority": null,
    });
    sha256_hex(&image.to_string())
}

fn key_guard(key: &str) -> Result<(), BusinessError> {
    if valid_command_key(key) {
        Ok(())
    } else {
        Err(command_key_required())
    }
}

struct FinishParts<'a> {
    key: &'a str,
    operation: &'a str,
    record_id: &'a str,
    hash: String,
    result: &'a Value,
    version: i64,
    now: i64,
}

fn finish_request(actor: &CountryPackActor, parts: FinishParts) -> FinishRequest {
    FinishRequest {
        key: parts.key.to_owned(),
        operation: parts.operation.to_owned(),
        record_id: parts.record_id.to_owned(),
        request_hash: parts.hash,
        result: parts.result.clone(),
        version: parts.version,
        now: parts.now,
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        authority_json: actor.authority_json(),
        company_id: actor.company_id.clone(),
    }
}

async fn replay<S: CountryPackWriteStore>(
    store: &mut S,
    actor: &CountryPackActor,
    key: &str,
    operation: &str,
    expected_record_id: Option<&str>,
    input: &Value,
) -> Result<Option<Value>, BusinessError> {
    let Some(row) = store.current_receipt(key).await? else {
        return Ok(None);
    };
    // Replay identity is recomputed against the stored record id, as in
    // the retained `command()`/`replayCommand` flow.
    let hash = request_hash(actor, operation, &row.record_id, input);
    let record_matches = expected_record_id.is_none_or(|expected| expected == row.record_id);
    if !record_matches || hash != row.request_hash {
        return Err(conflict(
            "IDEMPOTENCY_CONFLICT",
            "This command key was already used with different request data.",
        ));
    }
    let result_json = row.result_json.ok_or_else(unavailable)?;
    serde_json::from_str(&result_json)
        .map(Some)
        .map_err(|_| unavailable())
}

/// `createCountryPack`: authorize `payroll.prepare`, command replay,
/// Thai recognition (unsupported maps to null evidence), statement 17
/// insert, statement 4 hr receipt, ledger finish.
pub async fn create_country_pack<S: CountryPackWriteStore>(
    store: &mut S,
    actor: &CountryPackActor,
    input: &CreateCountryPackInput,
    key: &str,
    pack_id: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    require_permission(actor, "payroll.prepare")?;
    key_guard(key)?;
    let operation = "people.country-pack.create";
    let input_value = input.input_value();
    if let Some(previous) = replay(store, actor, key, operation, None, &input_value).await? {
        return Ok(previous);
    }
    if store.legacy_receipt(key).await? {
        return Err(conflict(
            "IDEMPOTENCY_CONFLICT",
            "This legacy command has no work context. Review its result before retrying.",
        ));
    }
    let recognized = recognized_pack(&input.rules, &input.country_code, &input.version)?;
    let result = CreateCountryPackResult {
        id: pack_id.to_owned(),
        country_code: input.country_code.clone(),
        version: input.version.clone(),
        status: "testing".to_owned(),
        record_version: 1,
        adapter_id: recognized.as_ref().map(|pack| pack.adapter_id.clone()),
    };
    let result_value = serde_json::to_value(&result).map_err(|_| unavailable())?;
    let result_json = serde_json::to_string(&result).map_err(|_| unavailable())?;
    let digest = command_digest(actor, &input_value);
    let hash = request_hash(actor, operation, pack_id, &input_value);
    store
        .insert_pack(&InsertPack {
            id: pack_id.to_owned(),
            country_code: input.country_code.clone(),
            version: input.version.clone(),
            rules_json: serde_json::to_string(&input.rules).map_err(|_| unavailable())?,
            export_formats_json: serde_json::to_string(&input.export_formats)
                .map_err(|_| unavailable())?,
            user_id: actor.user_id.clone(),
            now,
            adapter_id: recognized.as_ref().map(|pack| pack.adapter_id.clone()),
            source_digest: recognized.as_ref().map(|pack| pack.source_digest.clone()),
            effective_from: recognized.as_ref().and_then(|pack| pack.effective_from.clone()),
            effective_to: recognized.as_ref().and_then(|pack| pack.effective_to.clone()),
        })
        .await?;
    store
        .insert_hr_receipt(key, operation, &digest, &result_json, now)
        .await?;
    store
        .finish(&finish_request(
            actor,
            FinishParts {
                key,
                operation,
                record_id: pack_id,
                hash,
                result: &result_value,
                version: 1,
                now,
            },
        ))
        .await?;
    Ok(result_value)
}

/// `transitionCountryPack`: authorize `people.compensation.approve`,
/// replay, read pack (404), version (409), self-review (409),
/// progression (409), Thai evidence (unsupported propagates, mismatch
/// 409), status guard, statement 18 update, decision evidence, finish.
pub async fn transition_country_pack<S: CountryPackWriteStore>(
    store: &mut S,
    actor: &CountryPackActor,
    pack_id: &str,
    input: &TransitionCountryPackInput,
    key: &str,
    evidence_id: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    require_permission(actor, "people.compensation.approve")?;
    key_guard(key)?;
    let operation = format!("people.country-pack.{}", input.status);
    let input_value = input.input_value();
    if let Some(previous) =
        replay(store, actor, key, &operation, Some(pack_id), &input_value).await?
    {
        return Ok(previous);
    }
    let pack = store.read_pack(pack_id).await?.ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "COUNTRY_PACK_NOT_FOUND",
            "Country pack not found.",
        )
    })?;
    if pack.record_version != input.expected_version {
        return Err(conflict(
            "COUNTRY_PACK_CHANGED",
            "The rule pack changed. Reload before deciding.",
        ));
    }
    if actor.same_person(pack.created_by.as_deref()) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "A different person must review the statutory rule pack.",
        ));
    }
    if !allowed_transition(&pack.status, &input.status) {
        return Err(conflict(
            "INVALID_COUNTRY_PACK_TRANSITION",
            "Country pack status must progress testing → validated → active.",
        ));
    }
    let rules: Value = serde_json::from_str(&pack.rules_json).map_err(|_| unavailable())?;
    let recognized = recognized_pack_strict(&rules, &pack.country_code, &pack.version)?;
    if pack.source_digest.as_deref() != Some(recognized.source_digest.as_str())
        || pack.adapter_id.as_deref() != Some(recognized.adapter_id.as_str())
    {
        return Err(conflict(
            "PAYROLL_RULE_EVIDENCE_MISSING",
            "Create a new rule revision with its retained source digest.",
        ));
    }
    let result = TransitionCountryPackResult {
        id: pack_id.to_owned(),
        status: input.status.clone(),
        record_version: pack.record_version + 1,
    };
    let result_value = serde_json::to_value(&result).map_err(|_| unavailable())?;
    let hash = request_hash(actor, &operation, pack_id, &input_value);
    store
        .guard_pack_status(
            pack_id,
            &pack.status,
            pack.record_version,
            pack.source_digest.as_deref(),
            conflict(
                "COUNTRY_PACK_CHANGED",
                "The rule pack changed. Reload before deciding.",
            ),
        )
        .await?;
    store
        .update_pack(&input.status, &input.proof, &actor.user_id, now, pack_id)
        .await?;
    store
        .insert_decision_evidence(
            evidence_id,
            key,
            pack_id,
            &operation,
            &actor.user_id,
            &actor.assignment_id,
            pack.record_version,
            &recognized.source_digest,
            now,
        )
        .await?;
    store
        .finish(&finish_request(
            actor,
            FinishParts {
                key,
                operation: &operation,
                record_id: pack_id,
                hash,
                result: &result_value,
                version: result.record_version,
                now,
            },
        ))
        .await?;
    Ok(result_value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_payroll_deferred::THAI_PACK_JSON;
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;

    fn actor(permissions: &[&str]) -> CountryPackActor {
        CountryPackActor {
            company_id: "acme-co".into(),
            user_id: "user-1".into(),
            assignment_id: "assign-1".into(),
            role: "payroll".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            branch_id: None,
            department_id: None,
        }
    }

    fn create_input() -> CreateCountryPackInput {
        CreateCountryPackInput {
            country_code: "SG".into(),
            version: "v1".into(),
            rules: json!({"a": 1}),
            export_formats: vec!["csv".into()],
        }
    }

    #[derive(Default)]
    struct FakeStore {
        current: Option<ReceiptRow>,
        legacy: bool,
        pack: Option<PackReadRow>,
        calls: Vec<String>,
        inserted: Option<InsertPack>,
        hr_receipt: Option<(String, String, String, String, i64)>,
        guard: Option<(String, String, i64, Option<String>)>,
        updated: Option<(String, String, String, i64, String)>,
        evidence: Option<(String, String, String, String, String, String, i64, String, i64)>,
        finished: Option<FinishRequest>,
    }

    impl CountryPackWriteStore for FakeStore {
        fn current_receipt<'a>(&'a mut self, _key: &'a str) -> CountryPackFuture<'a, Option<ReceiptRow>> {
            self.calls.push("current".into());
            let current = self.current.clone();
            Box::pin(async move { Ok(current) })
        }

        fn legacy_receipt<'a>(&'a mut self, _key: &'a str) -> CountryPackFuture<'a, bool> {
            self.calls.push("legacy".into());
            let legacy = self.legacy;
            Box::pin(async move { Ok(legacy) })
        }

        fn finish<'a>(&'a mut self, request: &'a FinishRequest) -> CountryPackFuture<'a, ()> {
            self.calls.push("finish".into());
            self.finished = Some(request.clone());
            Box::pin(async move { Ok(()) })
        }

        fn insert_pack<'a>(&'a mut self, pack: &'a InsertPack) -> CountryPackFuture<'a, ()> {
            self.calls.push("insert_pack".into());
            self.inserted = Some(pack.clone());
            Box::pin(async move { Ok(()) })
        }

        fn insert_hr_receipt<'a>(
            &'a mut self,
            key: &'a str,
            operation: &'a str,
            digest: &'a str,
            result_json: &'a str,
            now: i64,
        ) -> CountryPackFuture<'a, ()> {
            self.calls.push("hr_receipt".into());
            self.hr_receipt = Some((
                key.into(),
                operation.into(),
                digest.into(),
                result_json.into(),
                now,
            ));
            Box::pin(async move { Ok(()) })
        }

        fn read_pack<'a>(&'a mut self, _pack_id: &'a str) -> CountryPackFuture<'a, Option<PackReadRow>> {
            self.calls.push("read_pack".into());
            let pack = self.pack.clone();
            Box::pin(async move { Ok(pack) })
        }

        fn guard_pack_status<'a>(
            &'a mut self,
            pack_id: &'a str,
            status: &'a str,
            record_version: i64,
            source_digest: Option<&'a str>,
            _fail: BusinessError,
        ) -> CountryPackFuture<'a, ()> {
            self.calls.push("guard".into());
            self.guard = Some((
                pack_id.into(),
                status.into(),
                record_version,
                source_digest.map(str::to_owned),
            ));
            Box::pin(async move { Ok(()) })
        }

        fn update_pack<'a>(
            &'a mut self,
            status: &'a str,
            proof: &'a str,
            user_id: &'a str,
            now: i64,
            pack_id: &'a str,
        ) -> CountryPackFuture<'a, ()> {
            self.calls.push("update_pack".into());
            self.updated = Some((
                status.into(),
                proof.into(),
                user_id.into(),
                now,
                pack_id.into(),
            ));
            Box::pin(async move { Ok(()) })
        }

        fn insert_decision_evidence<'a>(
            &'a mut self,
            id: &'a str,
            command_id: &'a str,
            pack_id: &'a str,
            action: &'a str,
            user_id: &'a str,
            assignment_id: &'a str,
            reviewed_version: i64,
            input_digest: &'a str,
            now: i64,
        ) -> CountryPackFuture<'a, ()> {
            self.calls.push("evidence".into());
            self.evidence = Some((
                id.into(),
                command_id.into(),
                pack_id.into(),
                action.into(),
                user_id.into(),
                assignment_id.into(),
                reviewed_version,
                input_digest.into(),
                now,
            ));
            Box::pin(async move { Ok(()) })
        }
    }

    #[tokio::test]
    async fn create_requires_permission_and_valid_key_before_store() {
        let mut store = FakeStore::default();
        let denied = create_country_pack(
            &mut store,
            &actor(&[]),
            &create_input(),
            "cmd-0001",
            "pack-1",
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(denied.code, "PERMISSION_REQUIRED");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        assert!(store.calls.is_empty());

        let bad_key = create_country_pack(
            &mut store,
            &actor(&["payroll.prepare"]),
            &create_input(),
            "short",
            "pack-1",
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(bad_key.code, "COMMAND_KEY_REQUIRED");
        assert!(store.calls.is_empty());
    }

    #[tokio::test]
    async fn create_inserts_testing_pack_receipt_and_finish() {
        let mut store = FakeStore::default();
        let input = create_input();
        let result = create_country_pack(
            &mut store,
            &actor(&["payroll.prepare"]),
            &input,
            "cmd-0001",
            "pack-1",
            100,
        )
        .await
        .unwrap();
        assert_eq!(result["id"], json!("pack-1"));
        assert_eq!(result["countryCode"], json!("SG"));
        assert_eq!(result["status"], json!("testing"));
        assert_eq!(result["recordVersion"], json!(1));
        assert_eq!(result["adapterId"], Value::Null);
        let inserted = store.inserted.expect("insert");
        assert_eq!(inserted.rules_json, r#"{"a":1}"#);
        assert_eq!(inserted.export_formats_json, r#"["csv"]"#);
        assert_eq!(inserted.adapter_id, None);
        let (key, operation, digest, result_json, now) = store.hr_receipt.expect("hr receipt");
        assert_eq!(key, "cmd-0001");
        assert_eq!(operation, "people.country-pack.create");
        assert_eq!(digest, command_digest(&actor(&["payroll.prepare"]), &input.input_value()));
        assert_eq!(
            result_json,
            r#"{"id":"pack-1","countryCode":"SG","version":"v1","status":"testing","recordVersion":1,"adapterId":null}"#
        );
        assert_eq!(now, 100);
        let finished = store.finished.expect("finish");
        assert_eq!(finished.operation, "people.country-pack.create");
        assert_eq!(finished.record_id, "pack-1");
        assert_eq!(finished.version, 1);
        assert_eq!(
            store.calls,
            vec!["current", "legacy", "insert_pack", "hr_receipt", "finish"]
        );
    }

    #[tokio::test]
    async fn create_recognized_thai_pack_binds_evidence() {
        let pack: Value = serde_json::from_str(THAI_PACK_JSON).unwrap();
        let input = CreateCountryPackInput {
            country_code: "TH".into(),
            version: "TH-2026-10-02-r1".into(),
            rules: pack,
            export_formats: vec![],
        };
        let mut store = FakeStore::default();
        let result = create_country_pack(
            &mut store,
            &actor(&["payroll.prepare"]),
            &input,
            "cmd-0002",
            "pack-th",
            200,
        )
        .await
        .unwrap();
        assert_eq!(result["adapterId"], json!("thai-payroll-v1"));
        let inserted = store.inserted.expect("insert");
        assert_eq!(inserted.adapter_id.as_deref(), Some("thai-payroll-v1"));
        assert_eq!(inserted.effective_from.as_deref(), Some("2026-01-01"));
        assert_eq!(inserted.effective_to.as_deref(), Some("2026-12-31"));
        assert!(inserted.source_digest.expect("digest").len() == 64);
    }

    #[tokio::test]
    async fn create_replay_and_legacy_gates() {
        let prepared = actor(&["payroll.prepare"]);
        let input = create_input();
        let hash = request_hash(&prepared, "people.country-pack.create", "pack-orig", &input.input_value());
        let mut store = FakeStore {
            current: Some(ReceiptRow {
                record_id: "pack-orig".into(),
                request_hash: hash,
                result_json: Some(r#"{"id":"pack-orig","status":"testing"}"#.into()),
            }),
            ..FakeStore::default()
        };
        let replayed = create_country_pack(&mut store, &prepared, &input, "cmd-0003", "pack-new", 300)
            .await
            .unwrap();
        assert_eq!(replayed["id"], json!("pack-orig"));
        assert_eq!(store.calls, vec!["current"]);

        let mut mismatch = FakeStore {
            current: Some(ReceiptRow {
                record_id: "pack-orig".into(),
                request_hash: "0".repeat(64),
                result_json: Some("{}".into()),
            }),
            ..FakeStore::default()
        };
        let err = create_country_pack(&mut mismatch, &prepared, &input, "cmd-0003", "pack-new", 300)
            .await
            .unwrap_err();
        assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(err.message, "This command key was already used with different request data.");

        let mut legacy = FakeStore {
            legacy: true,
            ..FakeStore::default()
        };
        let err = create_country_pack(&mut legacy, &prepared, &input, "cmd-0004", "pack-new", 300)
            .await
            .unwrap_err();
        assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(
            err.message,
            "This legacy command has no work context. Review its result before retrying."
        );
        assert_eq!(legacy.calls, vec!["current", "legacy"]);
    }

    fn thai_pack_row() -> PackReadRow {
        let pack: Value = serde_json::from_str(THAI_PACK_JSON).unwrap();
        let recognized = recognized_pack_strict(&pack, "TH", "TH-2026-10-02-r1").unwrap();
        PackReadRow {
            status: "testing".into(),
            country_code: "TH".into(),
            version: "TH-2026-10-02-r1".into(),
            rules_json: pack.to_string(),
            created_by: Some("creator-1".into()),
            record_version: 1,
            source_digest: Some(recognized.source_digest),
            adapter_id: Some(recognized.adapter_id),
        }
    }

    fn transition_input() -> TransitionCountryPackInput {
        TransitionCountryPackInput {
            expected_version: 1,
            status: "validated".into(),
            proof: "proof-1".into(),
        }
    }

    #[tokio::test]
    async fn transition_happy_path_guards_updates_and_finishes() {
        let approver = actor(&["people.compensation.approve"]);
        let pack = thai_pack_row();
        let digest = pack.source_digest.clone().unwrap();
        let mut store = FakeStore {
            pack: Some(pack),
            ..FakeStore::default()
        };
        let result = transition_country_pack(
            &mut store,
            &approver,
            "pack-1",
            &transition_input(),
            "cmd-1001",
            "evidence-1",
            400,
        )
        .await
        .unwrap();
        assert_eq!(result["id"], json!("pack-1"));
        assert_eq!(result["status"], json!("validated"));
        assert_eq!(result["recordVersion"], json!(2));
        assert_eq!(
            store.guard,
            Some(("pack-1".into(), "testing".into(), 1, Some(digest.clone())))
        );
        assert_eq!(
            store.updated,
            Some(("validated".into(), "proof-1".into(), "user-1".into(), 400, "pack-1".into()))
        );
        assert_eq!(
            store.evidence,
            Some((
                "evidence-1".into(),
                "cmd-1001".into(),
                "pack-1".into(),
                "people.country-pack.validated".into(),
                "user-1".into(),
                "assign-1".into(),
                1,
                digest,
                400
            ))
        );
        assert_eq!(store.finished.expect("finish").version, 2);
        assert_eq!(
            store.calls,
            vec!["current", "read_pack", "guard", "update_pack", "evidence", "finish"]
        );
    }

    #[tokio::test]
    async fn transition_gates_in_retained_order() {
        let approver = actor(&["people.compensation.approve"]);
        // Permission first: no store calls.
        let mut store = FakeStore::default();
        let denied = transition_country_pack(&mut store, &actor(&[]), "pack-1", &transition_input(), "cmd-1002", "ev", 1)
            .await
            .unwrap_err();
        assert_eq!(denied.code, "PERMISSION_REQUIRED");
        assert!(store.calls.is_empty());

        // 404.
        let err = transition_country_pack(&mut store, &approver, "pack-1", &transition_input(), "cmd-1002", "ev", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "COUNTRY_PACK_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);

        // Version mismatch. Creator differs from actor here after edit.
        let mut changed = FakeStore {
            pack: Some(PackReadRow { record_version: 2, ..thai_pack_row() }),
            ..FakeStore::default()
        };
        let err = transition_country_pack(&mut changed, &approver, "pack-1", &transition_input(), "cmd-1002", "ev", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "COUNTRY_PACK_CHANGED");

        // Self review (created_by == actor user).
        let mut self_review = FakeStore {
            pack: Some(PackReadRow { created_by: Some("user-1".into()), ..thai_pack_row() }),
            ..FakeStore::default()
        };
        let err = transition_country_pack(&mut self_review, &approver, "pack-1", &transition_input(), "cmd-1002", "ev", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "SELF_REVIEW_FORBIDDEN");

        // Invalid progression testing -> active.
        let mut skip = FakeStore { pack: Some(thai_pack_row()), ..FakeStore::default() };
        let input = TransitionCountryPackInput { status: "active".into(), ..transition_input() };
        let err = transition_country_pack(&mut skip, &approver, "pack-1", &input, "cmd-1002", "ev", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "INVALID_COUNTRY_PACK_TRANSITION");
        assert_eq!(
            err.message,
            "Country pack status must progress testing → validated → active."
        );

        // Evidence mismatch: stored digest differs from recognized.
        let mut evidence = FakeStore {
            pack: Some(PackReadRow { source_digest: Some("0".repeat(64)), ..thai_pack_row() }),
            ..FakeStore::default()
        };
        let err = transition_country_pack(&mut evidence, &approver, "pack-1", &transition_input(), "cmd-1002", "ev", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PAYROLL_RULE_EVIDENCE_MISSING");

        // Unsupported stored rules propagate after progression passes.
        let mut unsupported_store = FakeStore {
            pack: Some(PackReadRow { rules_json: "{}".into(), ..thai_pack_row() }),
            ..FakeStore::default()
        };
        let err = transition_country_pack(&mut unsupported_store, &approver, "pack-1", &transition_input(), "cmd-1002", "ev", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PAYROLL_ADAPTER_RULES_UNSUPPORTED");
        assert_eq!(unsupported_store.calls, vec!["current", "read_pack"]);
    }

    #[tokio::test]
    async fn transition_replay_short_circuits_before_read() {
        let approver = actor(&["people.compensation.approve"]);
        let input = transition_input();
        let hash = request_hash(&approver, "people.country-pack.validated", "pack-1", &input.input_value());
        let mut store = FakeStore {
            current: Some(ReceiptRow {
                record_id: "pack-1".into(),
                request_hash: hash,
                result_json: Some(r#"{"id":"pack-1","status":"validated","recordVersion":2}"#.into()),
            }),
            ..FakeStore::default()
        };
        let result = transition_country_pack(&mut store, &approver, "pack-1", &input, "cmd-1003", "ev", 9)
            .await
            .unwrap();
        assert_eq!(result["recordVersion"], json!(2));
        assert_eq!(store.calls, vec!["current"]);
    }
}
