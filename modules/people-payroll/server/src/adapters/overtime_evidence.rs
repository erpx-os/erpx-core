//! Owner-local overtime evidence binder: the Files half of the
//! retained TS `prepareAttachmentBinding` for the overtime contract
//! (target `overtime_request`, binding `overtime_submission` /
//! `overtime_actuals`, contexts purpose x `action` with ref
//! `request-submission` / `actual-hours`), modeled on the Files
//! `leave_evidence` binder but split into the two phases the
//! overtime command needs: [`prepare_overtime_evidence`] runs every
//! guard inline at the retained guards-first position and COLLECTS
//! the bind steps (`SR_058` link, `SR_020` set, `SR_021` `set.bound`
//! event per set, cumulative manifest); the collected steps execute
//! later at the retained tail position (composition `apply_steps`,
//! or [`PgOvertimeEvidenceBinding`] here). Nothing here commits or
//! opens a transaction; the caller unit must be serializable (the
//! composed overtime command unit always is).
//!
//! Placement: the r15w09 (c.2) spec named a Files public module;
//! this lane is scoped to the people-payroll crate (which has no
//! Files dependency), so the wrapper lives owner-local with the
//! identical public shape. Composition imports it from
//! `erpx_people_payroll_server::public::overtime_evidence` instead
//! of the spec's Files path (one-line delta from (c.1) verbatim).
//!
//! Deliberately not re-derived (leave precedent): the owner
//! permitted/version/company gates and the TS `authorizeTarget`
//! bind check already ran in `create.rs` before this port (the
//! target row is locked `FOR UPDATE` there and version-gated). The
//! TS sanitized-evidence attestation guard does not apply:
//! `overtime_request` is not a sanitized-evidence target (the
//! retained set is iam/company-provisioning targets only). The
//! set/link binding guards (`bindingGuard2` non-historical /
//! `bindingGuard3`) execute inline as CHECK-then-fail queries;
//! drift maps to `ATTACHMENT_BINDING_CHANGED`. The V2/compatibility
//! read gate is absent (native precedent, as the leave binder).
//! `ATTACHMENT_REQUIRED` uses the leave binder's static literal
//! (the TS per-purpose dynamic message cannot ride `BusinessError`).
use crate::adapters::native_r3_overtime_commands::{
    OvertimeAttachmentBindingPort, OvertimeBindingRequest, OvertimeBindingStep,
    OvertimePreparedBinding,
};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const TARGET_TYPE: &str = "overtime_request";

/// Retained bundle lock (`lock_business_evidence_sources`), spelled
/// inline: this crate has no Files dependency.
const SQL_LOCK_BUNDLE: &str = "LOCK TABLE attachments,upload_intents,attachment_sets,attachment_links,attachment_events IN SHARE ROW EXCLUSIVE MODE";
const SQL_SET_ROW: &str = "SELECT id,target_type,target_id,purpose_key,component_kind,component_ref,state,expected_target_version,policy_version,required_count FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE";
/// Retained `RD_FILES_DRAFT_LINK_ROWS` plus `detected_media_type`
/// (the leave-binder media rule: detected, else declared).
const SQL_LINKS: &str = "SELECT l.id link_id,l.attachment_id,a.checksum_sha256,a.media_type,a.detected_media_type,a.bytes,a.source_state FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.set_id=$1 AND s.company_id=$2 AND l.state='draft' ORDER BY l.created_at,l.id";
/// Retained `files_guard_binding_set_version` (non-historical).
const SQL_SET_GUARD: &str = "SELECT EXISTS(SELECT 1 FROM attachment_sets WHERE id=$1 AND company_id=$2 AND target_type='overtime_request' AND target_id=$3 AND state='draft' AND expected_target_version=$4 AND policy_version=$5 AND purpose_key=$6 AND component_kind='action' AND component_ref IS NOT DISTINCT FROM $7)";
/// Retained `files_guard_binding_link_attachment`.
const SQL_LINK_GUARD: &str = "SELECT EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.id=$1 AND l.set_id=$2 AND s.company_id=$3 AND l.state='draft' AND a.source_state='available' AND a.checksum_sha256=$4)";
const SQL_LEGACY_WRITER: &str = "SELECT erpx_files_assert_legacy_writer('set',$1)";
/// Retained `SR_058` (binds: now, binding_type, binding_id, link, company).
const SQL_STEP_LINK: &str = "UPDATE attachment_links l SET state='bound',bound_at=$1,binding_type=$2,binding_id=$3 FROM attachment_sets s WHERE l.id=$4 AND l.set_id=s.id AND s.company_id=$5 AND l.state='draft'";
/// Retained `SR_020` (binds: now, command_id, now, set, company).
const SQL_STEP_SET: &str = "UPDATE attachment_sets SET state='bound',bound_at=$1,bound_command_id=$2,updated_at=$3 WHERE id=$4 AND company_id=$5 AND state='draft'";
/// Retained `SR_021` (binds: id, company, set, actor, action, details, now).
const SQL_STEP_EVENT: &str = "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)";

/// One binding context (`componentKind` is always `"action"` here).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeEvidenceContext {
    pub purpose_key: String,
    pub component_ref: String,
}

/// Flattened overtime bind facts (composition converts the
/// people-payroll `OvertimeBindingRequest` mirror 1:1).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeEvidenceBindingInput {
    pub company_id: String,
    pub actor_id: String,
    pub assignment_id: String,
    pub attachment_set_ids: Vec<String>,
    pub binding_type: String,
    pub contexts: Vec<OvertimeEvidenceContext>,
    pub target_id: String,
    pub expected_version: i64,
    pub command_id: String,
    pub binding_id: String,
    pub now: i64,
}

/// One collected bind step: `$n` SQL plus ordered binds, executed
/// verbatim at the retained tail position.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeEvidenceStep {
    pub sql: String,
    pub binds: Vec<Value>,
}

/// Collected bind steps in retained order (per set: link steps,
/// set step, `set.bound` event step).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OvertimeEvidencePrepared {
    pub steps: Vec<OvertimeEvidenceStep>,
}

/// One manifest row (retained `AttachmentManifestItem`, TS field
/// order for byte-identical event payloads).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct ManifestItem {
    #[serde(rename = "linkId")]
    link_id: String,
    #[serde(rename = "sourceId")]
    source_id: String,
    #[serde(rename = "purposeKey")]
    purpose_key: String,
    #[serde(rename = "checksumSha256")]
    checksum_sha256: String,
    #[serde(rename = "mediaType")]
    media_type: String,
    bytes: i64,
}

fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_BINDING_CHANGED",
        "The original file set changed. Reload the files and try again.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::InvalidInput, code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn missing() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_SET_NOT_FOUND",
        "Attachment set not found.",
    )
    .into()
}

/// Deduped 1-20 selection, first-seen order (TS `prepareAttachmentBinding`
/// entry; `create.rs` enforces the same rule before delegation).
fn dedupe_selection(ids: &[String]) -> Result<Vec<String>, Error> {
    let mut out: Vec<String> = Vec::with_capacity(ids.len());
    for id in ids {
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    if out.is_empty() || out.len() > 20 {
        return Err(invalid(
            "ATTACHMENT_SETS_REQUIRED",
            "Choose one to twenty file sets.",
        ));
    }
    Ok(out)
}

/// Retained binding freeze throw (`ERPX_ATTACHMENT_UPLOAD_FREEZE`),
/// spelled inline (no Files dependency); the lookup is injected
/// (the Files domain precedent) so the verdict stays unit-testable
/// under the workspace `unsafe_code = "forbid"` lint.
fn uploads_frozen_with(lookup: &dyn Fn(&str) -> Option<String>) -> Result<(), Error> {
    if lookup("ERPX_ATTACHMENT_UPLOAD_FREEZE").as_deref() == Some("true") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "ATTACHMENT_UPLOAD_FREEZE",
            "File binding is briefly paused for storage reconciliation.",
        )
        .into());
    }
    Ok(())
}

fn uploads_frozen() -> Result<(), Error> {
    uploads_frozen_with(&|key| std::env::var(key).ok())
}

/// TS `bindingContextMatches` for the overtime contract: some
/// context with equal purpose, kind `action`, ref trimmed-equal.
fn context_matches(
    contexts: &[OvertimeEvidenceContext],
    purpose: &str,
    kind: &str,
    component_ref: Option<&str>,
) -> bool {
    kind == "action"
        && contexts.iter().any(|context| {
            context.purpose_key == purpose
                && component_ref.is_some_and(|value| value.trim() == context.component_ref.trim())
        })
}

/// TS `set.bound` event id for one set; sha256 hex without a hex
/// crate (the `create.rs` encoding precedent).
fn bind_event_id(command_id: &str, set_id: &str) -> String {
    let hash = Sha256::digest(format!("{command_id}\0{set_id}").as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!("attachment-bind-{}", &hash[..32])
}

fn file_bytes(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, Error> {
    row.try_get::<i64, _>(column)
        .or_else(|_| row.try_get::<i32, _>(column).map(i64::from))
        .map_err(Error::from)
}

/// Retained `safeJson({bindingType, bindingId, manifest})`:
/// `JSON.stringify` in TS field order with `<` escaped.
fn details_json(
    binding_type: &str,
    binding_id: &str,
    manifest: &[ManifestItem],
) -> Result<String, Error> {
    let manifest = serde_json::to_string(manifest).map_err(|_| changed())?;
    let binding_type = serde_json::to_string(binding_type).map_err(|_| changed())?;
    let binding_id = serde_json::to_string(binding_id).map_err(|_| changed())?;
    Ok(format!(
        "{{\"bindingType\":{binding_type},\"bindingId\":{binding_id},\"manifest\":{manifest}}}"
    )
    .replace('<', "\\u003c"))
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

/// Validate every selected set at the retained guards-first
/// position and collect the bind steps (nothing executes here).
/// Per set, in selection order (TS checks): row by id+company,
/// legacy-writer guard, target match, context match, `draft`,
/// exact expected version (overtime is not historical-leave),
/// non-empty draft links, every source `available` with manifest
/// facts, `required_count`, then the inline set/link guards.
pub async fn prepare_overtime_evidence(
    connection: &mut PgConnection,
    input: &OvertimeEvidenceBindingInput,
) -> Result<OvertimeEvidencePrepared, Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("FILES_TRANSACTION_REQUIRED").into());
    }
    let level: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?;
    if level != "serializable" {
        return Err(PersistenceError::new("FILES_SERIALIZABLE_REQUIRED").into());
    }
    let ids = dedupe_selection(&input.attachment_set_ids)?;
    uploads_frozen()?;
    sqlx::query(SQL_LOCK_BUNDLE)
        .execute(&mut *connection)
        .await?;

    let mut manifest: Vec<ManifestItem> = Vec::new();
    let mut steps: Vec<OvertimeEvidenceStep> = Vec::new();
    for id in &ids {
        let row = sqlx::query(SQL_SET_ROW)
            .bind(id)
            .bind(&input.company_id)
            .fetch_optional(&mut *connection)
            .await?
            .ok_or_else(missing)?;
        // Retained legacy-writer guard (also re-locks the set row).
        sqlx::query_scalar::<_, bool>(SQL_LEGACY_WRITER)
            .bind(id)
            .fetch_one(&mut *connection)
            .await?;
        let target_type: String = row.try_get("target_type")?;
        let target_id: String = row.try_get("target_id")?;
        let purpose: String = row.try_get("purpose_key")?;
        let kind: String = row.try_get("component_kind")?;
        let component_ref: Option<String> = row.try_get("component_ref")?;
        let state: String = row.try_get("state")?;
        let version: i64 = row.try_get("expected_target_version")?;
        let policy_version: i64 = row.try_get("policy_version")?;
        let required: i64 = row.try_get("required_count")?;
        if target_type != TARGET_TYPE || target_id != input.target_id {
            return Err(invalid(
                "ATTACHMENT_SET_TARGET",
                "A file set belongs to another record.",
            ));
        }
        if !context_matches(&input.contexts, &purpose, &kind, component_ref.as_deref()) {
            return Err(invalid(
                "ATTACHMENT_BINDING_CONTEXT",
                "Choose only files prepared for this exact domain action and component.",
            ));
        }
        if state != "draft" {
            return Err(conflict(
                "ATTACHMENT_SET_LOCKED",
                "A file set was already bound or closed.",
            ));
        }
        if version != input.expected_version {
            return Err(conflict(
                "ATTACHMENT_SET_STALE",
                "Create a file set for the current record version.",
            ));
        }
        let links = sqlx::query(SQL_LINKS)
            .bind(id)
            .bind(&input.company_id)
            .fetch_all(&mut *connection)
            .await?;
        if links.is_empty() {
            return Err(invalid(
                "ATTACHMENT_SET_EMPTY",
                "Bind at least one available file.",
            ));
        }
        let mut items: Vec<ManifestItem> = Vec::with_capacity(links.len());
        for link in &links {
            let scan_pending = || {
                conflict(
                    "ATTACHMENT_SCAN_PENDING",
                    "Every active file must pass malware scanning before this action.",
                )
            };
            let source_state: Option<String> = link.try_get("source_state")?;
            if source_state.as_deref() != Some("available") {
                return Err(scan_pending());
            }
            // Leave-binder media rule: detected, else declared.
            let media_type: Option<String> = link
                .try_get::<Option<String>, _>("detected_media_type")?
                .or_else(|| {
                    link.try_get::<Option<String>, _>("media_type")
                        .ok()
                        .flatten()
                });
            let (Some(source_id), Some(checksum), Some(media_type)) = (
                link.try_get::<Option<String>, _>("attachment_id")?,
                link.try_get::<Option<String>, _>("checksum_sha256")?,
                media_type,
            ) else {
                return Err(scan_pending());
            };
            items.push(ManifestItem {
                link_id: link.try_get("link_id")?,
                source_id,
                purpose_key: purpose.clone(),
                checksum_sha256: checksum,
                media_type,
                bytes: file_bytes(link, "bytes")?,
            });
        }
        if (links.len() as i64) < required {
            return Err(invalid(
                "ATTACHMENT_REQUIRED",
                "The reviewed file set does not meet its required count.",
            ));
        }
        // Inline set guard (retained `bindingGuard2`, exact version).
        let set_ok: bool = sqlx::query_scalar(SQL_SET_GUARD)
            .bind(id)
            .bind(&input.company_id)
            .bind(&input.target_id)
            .bind(input.expected_version)
            .bind(policy_version)
            .bind(&purpose)
            .bind(&component_ref)
            .fetch_one(&mut *connection)
            .await?;
        if !set_ok {
            return Err(changed());
        }
        for item in &items {
            // Inline link guard (retained `bindingGuard3`).
            let link_ok: bool = sqlx::query_scalar(SQL_LINK_GUARD)
                .bind(&item.link_id)
                .bind(id)
                .bind(&input.company_id)
                .bind(&item.checksum_sha256)
                .fetch_one(&mut *connection)
                .await?;
            if !link_ok {
                return Err(changed());
            }
            steps.push(OvertimeEvidenceStep {
                sql: SQL_STEP_LINK.to_owned(),
                binds: vec![
                    Value::Number(input.now.into()),
                    text(&input.binding_type),
                    text(&input.binding_id),
                    text(&item.link_id),
                    text(&input.company_id),
                ],
            });
            manifest.push(item.clone());
        }
        steps.push(OvertimeEvidenceStep {
            sql: SQL_STEP_SET.to_owned(),
            binds: vec![
                Value::Number(input.now.into()),
                text(&input.command_id),
                Value::Number(input.now.into()),
                text(id),
                text(&input.company_id),
            ],
        });
        // Cumulative manifest snapshot into this set's event.
        let details = details_json(&input.binding_type, &input.binding_id, &manifest)?;
        steps.push(OvertimeEvidenceStep {
            sql: SQL_STEP_EVENT.to_owned(),
            binds: vec![
                text(&bind_event_id(&input.command_id, id)),
                text(&input.company_id),
                text(id),
                text(&input.actor_id),
                text("set.bound"),
                text(&details),
                Value::Number(input.now.into()),
            ],
        });
    }
    Ok(OvertimeEvidencePrepared { steps })
}

/// Ready-made [`OvertimeAttachmentBindingPort`]: `prepare` maps the
/// command request 1:1 onto [`prepare_overtime_evidence`];
/// `apply_steps` executes the collected steps verbatim at the tail
/// position, requiring exactly one affected row per step (the
/// retained `state='draft'` predicates; drift is
/// `ATTACHMENT_BINDING_CHANGED`). Composition may bind this
/// directly instead of re-implementing the mapping adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgOvertimeEvidenceBinding;

async fn exec_step(connection: &mut PgConnection, step: &OvertimeBindingStep) -> Result<(), Error> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(step.sql.clone()));
    for value in &step.binds {
        query = match value {
            Value::String(text) => query.bind(text.clone()),
            Value::Number(number) => query.bind(number.as_i64().unwrap_or_default()),
            Value::Null => query.bind(Option::<String>::None),
            Value::Bool(flag) => query.bind(flag),
            _ => query.bind(Option::<String>::None),
        };
    }
    let updated = query.execute(&mut *connection).await?.rows_affected();
    if updated != 1 {
        return Err(changed());
    }
    Ok(())
}

impl OvertimeAttachmentBindingPort for PgOvertimeEvidenceBinding {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a OvertimeBindingRequest,
    ) -> PgWorkFuture<'a, OvertimePreparedBinding, BusinessError> {
        Box::pin(async move {
            let input = OvertimeEvidenceBindingInput {
                company_id: request.company_id.clone(),
                actor_id: request.user_id.clone(),
                assignment_id: request.assignment_id.clone(),
                attachment_set_ids: request.attachment_set_ids.clone(),
                binding_type: request.binding_type.clone(),
                contexts: request
                    .contexts
                    .iter()
                    .map(|context| OvertimeEvidenceContext {
                        purpose_key: context.purpose_key.clone(),
                        component_ref: context.component_ref.clone(),
                    })
                    .collect(),
                target_id: request.target_id.clone(),
                expected_version: request.expected_target_version,
                command_id: request.command_id.clone(),
                binding_id: request.binding_id.clone(),
                now: request.now,
            };
            let prepared = prepare_overtime_evidence(connection, &input).await?;
            Ok(OvertimePreparedBinding {
                step_statements: prepared
                    .steps
                    .into_iter()
                    .map(|step| OvertimeBindingStep {
                        sql: step.sql,
                        binds: step.binds,
                    })
                    .collect(),
            })
        })
    }

    fn apply_steps<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _request: &'a OvertimeBindingRequest,
        prepared: &'a OvertimePreparedBinding,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            for step in &prepared.step_statements {
                exec_step(connection, step).await?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_overtime_commands::OvertimeBindingContext;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn business(error: &Error) -> (String, FailureKind, &'static str) {
        let PgTransactionError::Business(error) = error else {
            panic!("failure must be business, got {error:?}");
        };
        (error.code.to_owned(), error.kind, error.message)
    }

    #[test]
    fn overtime_evidence_selection_dedupes_first_seen_and_bounds_1_to_20() {
        assert_eq!(
            dedupe_selection(&ids(&["a", "b", "a", "c", "b"])).unwrap(),
            ids(&["a", "b", "c"])
        );
        for rejected in [ids(&[]), (0..21).map(|n| format!("s{n}")).collect()] {
            let error = dedupe_selection(&rejected).err().unwrap();
            let (code, kind, _) = business(&error);
            assert_eq!(code, "ATTACHMENT_SETS_REQUIRED");
            assert_eq!(kind, FailureKind::InvalidInput);
        }
        let twenty: Vec<String> = (0..20).map(|n| format!("s{n}")).collect();
        assert_eq!(dedupe_selection(&twenty).unwrap().len(), 20);
    }

    #[test]
    fn overtime_evidence_contexts_are_action_only_and_trimmed() {
        let contexts = vec![
            OvertimeEvidenceContext {
                purpose_key: "planned_evidence".into(),
                component_ref: "request-submission".into(),
            },
            OvertimeEvidenceContext {
                purpose_key: "actual_evidence".into(),
                component_ref: " actual-hours ".into(),
            },
        ];
        assert!(context_matches(
            &contexts,
            "planned_evidence",
            "action",
            Some("request-submission")
        ));
        assert!(context_matches(
            &contexts,
            "actual_evidence",
            "action",
            Some("actual-hours")
        ));
        assert!(!context_matches(
            &contexts,
            "planned_evidence",
            "record",
            Some("request-submission")
        ));
        assert!(!context_matches(
            &contexts,
            "planned_evidence",
            "action",
            None
        ));
        assert!(!context_matches(
            &contexts,
            "exception_evidence",
            "action",
            Some("request-submission")
        ));
        assert!(!context_matches(
            &contexts,
            "planned_evidence",
            "action",
            Some("actual-hours")
        ));
    }

    #[test]
    fn overtime_evidence_upload_freeze_verdict_is_exact_true() {
        let frozen = uploads_frozen_with(&|_| Some("true".into())).unwrap_err();
        let (code, kind, message) = business(&frozen);
        assert_eq!(code, "ATTACHMENT_UPLOAD_FREEZE");
        assert_eq!(kind, FailureKind::Unavailable);
        assert_eq!(
            message,
            "File binding is briefly paused for storage reconciliation."
        );
        for value in [None, Some("false".to_owned()), Some("TRUE".to_owned())] {
            assert!(uploads_frozen_with(&|_| value.clone()).is_ok());
        }
    }

    #[test]
    fn overtime_evidence_event_id_and_details_match_ts_shape() {
        let first = bind_event_id("cmd-1", "set-1");
        assert_eq!(first, bind_event_id("cmd-1", "set-1"));
        assert_ne!(first, bind_event_id("cmd-1", "set-2"));
        assert_ne!(first, bind_event_id("cmd-2", "set-1"));
        let hash = first.strip_prefix("attachment-bind-").unwrap();
        assert_eq!(hash.len(), 32);
        assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));

        let item = ManifestItem {
            link_id: "link-<1>".into(),
            source_id: "att-1".into(),
            purpose_key: "planned_evidence".into(),
            checksum_sha256: "aa".into(),
            media_type: "application/pdf".into(),
            bytes: 10,
        };
        let details = details_json("overtime_submission", "ot-1:submit:4", &[item]).unwrap();
        assert_eq!(
            details,
            "{\"bindingType\":\"overtime_submission\",\"bindingId\":\"ot-1:submit:4\",\"manifest\":[{\"linkId\":\"link-\\u003c1>\",\"sourceId\":\"att-1\",\"purposeKey\":\"planned_evidence\",\"checksumSha256\":\"aa\",\"mediaType\":\"application/pdf\",\"bytes\":10}]}"
        );
    }

    fn input(set_ids: Vec<String>) -> OvertimeEvidenceBindingInput {
        OvertimeEvidenceBindingInput {
            company_id: "company".into(),
            actor_id: "requester-user".into(),
            assignment_id: "a-req".into(),
            attachment_set_ids: set_ids,
            binding_type: "overtime_submission".into(),
            contexts: vec![
                OvertimeEvidenceContext {
                    purpose_key: "planned_evidence".into(),
                    component_ref: "request-submission".into(),
                },
                OvertimeEvidenceContext {
                    purpose_key: "actual_evidence".into(),
                    component_ref: "request-submission".into(),
                },
            ],
            target_id: "ot-1".into(),
            expected_version: 3,
            command_id: "cmd-key-1".into(),
            binding_id: "ot-1:submit:4".into(),
            now: 5000,
        }
    }

    #[tokio::test]
    async fn overtime_evidence_prepare_collects_steps_and_port_binds() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            use erpx_platform_runtime_server::public::postgres::{
                MigrationTrack, load_migrations, migrate_database,
            };
            let root =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
            let files = load_migrations(&root, MigrationTrack::HoldingWrite)
                .await
                .unwrap();
            migrate_database(&pool, MigrationTrack::HoldingWrite, &files)
                .await
                .unwrap();
            // Draft sets/links/sources (generic-bind seed shape):
            // set-1 planned x2 links, set-2 actual x1, set-stale
            // (version 4), set-wrong (ref), set-pend (link without
            // source), set-c (port path, target ot-2).
            sqlx::raw_sql(
                "INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,bound_at,bound_command_id,created_by,created_at,updated_at) VALUES \
                 ('set-1','company','branch-1','dept-a','overtime_request','ot-1','action','request-submission','planned_evidence',3,1,'internal','{}',1,10,'draft',NULL,NULL,'requester-user',1000,1000),\
                 ('set-2','company','branch-1','dept-a','overtime_request','ot-1','action','request-submission','actual_evidence',3,1,'internal','{}',1,10,'draft',NULL,NULL,'requester-user',1000,1000),\
                 ('set-stale','company','branch-1','dept-a','overtime_request','ot-1','action','request-submission','planned_evidence',4,1,'internal','{}',1,10,'draft',NULL,NULL,'requester-user',1000,1000),\
                 ('set-wrong','company','branch-1','dept-a','overtime_request','ot-1','action','wrong-ref','planned_evidence',3,1,'internal','{}',1,10,'draft',NULL,NULL,'requester-user',1000,1000),\
                 ('set-pend','company','branch-1','dept-a','overtime_request','ot-1','action','request-submission','actual_evidence',3,1,'internal','{}',1,10,'draft',NULL,NULL,'other-actor',1000,1000),\
                 ('set-c','company','branch-1','dept-a','overtime_request','ot-2','action','request-submission','planned_evidence',1,1,'internal','{}',1,10,'draft',NULL,NULL,'requester-user',1000,1000);\
                 INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) VALUES \
                 ('up-1','overtime_request','ot-1','planned_evidence','e.pdf','application/pdf',10,'st-1','ready','requester-user',9000,1000,1000),\
                 ('up-2','overtime_request','ot-1','planned_evidence','e.pdf','application/pdf',10,'st-2','ready','requester-user',9000,1000,1000),\
                 ('up-3','overtime_request','ot-1','actual_evidence','e.pdf','application/pdf',10,'st-3','ready','requester-user',9000,1000,1000),\
                 ('up-p','overtime_request','ot-1','actual_evidence','e.pdf','application/pdf',10,'st-p','ready','other-actor',9000,1000,1000),\
                 ('up-c','overtime_request','ot-2','planned_evidence','e.pdf','application/pdf',10,'st-c','ready','requester-user',9000,1000,1000);\
                 INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) VALUES \
                 ('att-1','up-1','overtime_request','ot-1','planned_evidence','object-1',1,'e.pdf','application/pdf',10,repeat('a',64),'requester-user',1000,'company','application/pdf','available',1100,1100),\
                 ('att-2','up-2','overtime_request','ot-1','planned_evidence','object-2',1,'e.pdf','application/pdf',10,repeat('b',64),'requester-user',1000,'company','application/pdf','available',1100,1100),\
                 ('att-3','up-3','overtime_request','ot-1','actual_evidence','object-3',1,'e.pdf','application/pdf',10,repeat('c',64),'requester-user',1000,'company','application/pdf','available',1100,1100),\
                 ('att-c','up-c','overtime_request','ot-2','planned_evidence','object-c',1,'e.pdf','application/pdf',10,repeat('d',64),'requester-user',1000,'company','application/pdf','available',1100,1100);\
                 INSERT INTO attachment_links(id,set_id,attachment_id,upload_intent_id,state,created_by,created_at,expires_at) VALUES \
                 ('link-1','set-1','att-1','up-1','draft','requester-user',1000,9000),\
                 ('link-2','set-1','att-2','up-2','draft','requester-user',1001,9000),\
                 ('link-3','set-2','att-3','up-3','draft','requester-user',1000,9000),\
                 ('link-p','set-pend',NULL,'up-p','draft','other-actor',1000,9000),\
                 ('link-c','set-c','att-c','up-c','draft','requester-user',1000,9000)",
            )
            .execute(pool.raw())
            .await
            .unwrap();

            // Guards + collected steps, nothing executed. Scoped
            // blocks drop each connection before the next acquire
            // (the fixture pool allows two).
            {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let prepared = prepare_overtime_evidence(
                &mut tx,
                &input(ids(&["set-1", "set-1", "set-2"])),
            )
            .await
            .unwrap();
            assert_eq!(prepared.steps.len(), 7);
            assert_eq!(prepared.steps[0].sql, SQL_STEP_LINK);
            assert_eq!(
                prepared.steps[0].binds,
                vec![
                    Value::Number(5000.into()),
                    text("overtime_submission"),
                    text("ot-1:submit:4"),
                    text("link-1"),
                    text("company"),
                ]
            );
            assert_eq!(prepared.steps[1].binds[3], text("link-2"));
            assert_eq!(prepared.steps[2].sql, SQL_STEP_SET);
            assert_eq!(prepared.steps[2].binds[1], text("cmd-key-1"));
            assert_eq!(prepared.steps[3].sql, SQL_STEP_EVENT);
            assert_eq!(prepared.steps[3].binds[4], text("set.bound"));
            let event_id = prepared.steps[3].binds[0].as_str().unwrap();
            assert!(event_id.starts_with("attachment-bind-"));
            assert_eq!(event_id.len(), "attachment-bind-".len() + 32);
            let first_details: Value =
                serde_json::from_str(prepared.steps[3].binds[5].as_str().unwrap()).unwrap();
            assert_eq!(first_details["bindingType"], "overtime_submission");
            assert_eq!(first_details["bindingId"], "ot-1:submit:4");
            assert_eq!(first_details["manifest"].as_array().unwrap().len(), 2);
            assert_eq!(first_details["manifest"][0]["linkId"], "link-1");
            assert_eq!(first_details["manifest"][0]["purposeKey"], "planned_evidence");
            let second_details: Value =
                serde_json::from_str(prepared.steps[6].binds[5].as_str().unwrap()).unwrap();
            assert_eq!(second_details["manifest"].as_array().unwrap().len(), 3);
            assert_eq!(second_details["manifest"][2]["linkId"], "link-3");

            let expect = |prepared_result: Result<OvertimeEvidencePrepared, Error>| {
                let (code, kind, message) = business(&prepared_result.err().unwrap());
                (code, kind, message)
            };
            let (code, kind, _) = expect(
                prepare_overtime_evidence(&mut tx, &input(Vec::new())).await,
            );
            assert_eq!((code.as_str(), kind), ("ATTACHMENT_SETS_REQUIRED", FailureKind::InvalidInput));
            let (code, kind, message) = expect(
                prepare_overtime_evidence(&mut tx, &input(ids(&["set-stale"]))).await,
            );
            assert_eq!((code.as_str(), kind), ("ATTACHMENT_SET_STALE", FailureKind::Conflict));
            assert_eq!(message, "Create a file set for the current record version.");
            let (code, kind, _) = expect(
                prepare_overtime_evidence(&mut tx, &input(ids(&["set-wrong"]))).await,
            );
            assert_eq!(
                (code.as_str(), kind),
                ("ATTACHMENT_BINDING_CONTEXT", FailureKind::InvalidInput)
            );
            let (code, kind, _) = expect(
                prepare_overtime_evidence(&mut tx, &input(ids(&["set-pend"]))).await,
            );
            assert_eq!(
                (code.as_str(), kind),
                ("ATTACHMENT_SCAN_PENDING", FailureKind::Conflict)
            );
            let (code, kind, _) = expect(
                prepare_overtime_evidence(&mut tx, &input(ids(&["missing-set"]))).await,
            );
            assert_eq!(
                (code.as_str(), kind),
                ("ATTACHMENT_SET_NOT_FOUND", FailureKind::NotFound)
            );
            tx.rollback().await.unwrap();
            }

            // Port path: prepare maps 1:1, apply executes the steps.
            let request = OvertimeBindingRequest {
                company_id: "company".into(),
                user_id: "requester-user".into(),
                assignment_id: "a-req".into(),
                attachment_set_ids: ids(&["set-c"]),
                binding_type: "overtime_submission".into(),
                contexts: vec![OvertimeBindingContext {
                    purpose_key: "planned_evidence".into(),
                    component_ref: "request-submission".into(),
                }],
                target_id: "ot-2".into(),
                expected_target_version: 1,
                command_id: "cmd-key-2".into(),
                binding_id: "ot-2:submit:2".into(),
                now: 6000,
            };
            {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let port = PgOvertimeEvidenceBinding;
            let prepared = port.prepare(&mut tx, &request).await.unwrap();
            assert_eq!(prepared.step_statements.len(), 3);
            port.apply_steps(&mut tx, &request, &prepared).await.unwrap();
            tx.commit().await.unwrap();
            }

            let set_row = sqlx::query(
                "SELECT state,bound_command_id,bound_at FROM attachment_sets WHERE id='set-c'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(set_row.try_get::<String, _>("state").unwrap(), "bound");
            assert_eq!(
                set_row.try_get::<String, _>("bound_command_id").unwrap(),
                "cmd-key-2"
            );
            assert_eq!(set_row.try_get::<i64, _>("bound_at").unwrap(), 6000);
            let link_row = sqlx::query(
                "SELECT state,binding_type,binding_id,bound_at FROM attachment_links WHERE id='link-c'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(link_row.try_get::<String, _>("state").unwrap(), "bound");
            assert_eq!(
                link_row.try_get::<String, _>("binding_type").unwrap(),
                "overtime_submission"
            );
            assert_eq!(
                link_row.try_get::<String, _>("binding_id").unwrap(),
                "ot-2:submit:2"
            );
            let details: Value = serde_json::from_str(
                &sqlx::query_scalar::<_, String>(
                    "SELECT details_json FROM attachment_events WHERE set_id='set-c' AND action='set.bound'",
                )
                .fetch_one(pool.raw())
                .await
                .unwrap(),
            )
            .unwrap();
            assert_eq!(details["manifest"].as_array().unwrap().len(), 1);
            assert_eq!(details["manifest"][0]["linkId"], "link-c");
            // Prepared-only sets stayed draft (steps never executed).
            let drafts: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM attachment_sets WHERE id IN ('set-1','set-2') AND state='draft'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(drafts, 2);
        })
        .await;
    }
}
