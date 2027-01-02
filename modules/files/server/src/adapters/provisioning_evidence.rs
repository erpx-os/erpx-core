//! Generic attachment-binding prepare for system-evidence owners
//! (retained TS `prepareAttachmentBinding` in
//! `application/attachments/service.ts`, as called by Platform
//! Administration `system-evidence.ts` for the provisioning target:
//! `{targetType: "people_provision_operation", bindingType:
//! "people_provision_operation_evidence", contexts: [{purposeKey:
//! "sanitized_provisioning_evidence", componentKind: "action",
//! componentRef: "people_provision_operation:evidence"}]}`).
//!
//! The Identity Access `ProvisioningEvidenceFiles` trait lives in
//! that crate (this crate already depends on it, so the reverse edge
//! would cycle); this module mirrors its request fields 1:1 over
//! owned strings and adds only the actor facts the retained prepare
//! reads from `WorkContext`/clock (`company_id`, `actor_id`, `now`)
//! plus the single context's `component_kind`. Composition maps the
//! trait request field-for-field and delegates here, returning
//! [`PreparedAttachmentBinding::manifest_value`] as the trait
//! manifest. Execution mirrors the retained order on the caller's
//! serializable unit: deduped 1-20 selection, generic-target and
//! freeze refusals, contract validation, bundle lock, then per set
//! (selection order) company-scoped `FOR UPDATE` row, legacy-writer
//! guard, target/context/state/version checks, policy lookup,
//! bound owner-subject proof, draft-link + sanitization-attestation
//! checks; finally the retained steps (SR_058 link bind, SR_020 set
//! bind, SR_021 cumulative-manifest `set.bound` event). Queued
//! `command_assertions` guards are realized inline (precedent:
//! `business_evidence`/`leave_evidence`/`rfq_evidence_binding`):
//! the same predicates run as reads plus `state='draft'`-guarded
//! updates, with drift mapped to `ATTACHMENT_BINDING_CHANGED`. The
//! per-set `bind` permission/scope proof (TS `authorizeTarget`:
//! `iam.directory.apply` + Company scope) plus fresh MFA and the
//! command envelope are the caller's (Identity Access executor +
//! composition own them); this executor binds the owner subject
//! from the company-scoped locked set row instead. No V2/compatibility read gate (native
//! precedent): the native unit runs only where native files are
//! wired. It never commits.
use crate::adapters::attachment_features::require_attachment_uploads_not_frozen_binding;
use crate::adapters::business_evidence::lock_business_evidence_sources;
use crate::domain::attachment_policy::{AttachmentPolicy, attachment_policy};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// One `prepareAttachmentBinding` request. The first nine fields
/// mirror Identity Access `EvidencePrepareRequest` 1:1
/// (`target_type`/`binding_type`/`purpose`/`component_ref` are the
/// single retained context; `component_kind` is its kind, always
/// `"action"` for system evidence); `company_id`/`actor_id`/`now`
/// are the retained `WorkContext`/clock facts the trait adapter
/// holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvisioningEvidenceBindingRequest {
    pub attachment_set_ids: Vec<String>,
    pub target_type: String,
    pub binding_type: String,
    pub purpose: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    pub target_id: String,
    pub expected_version: i64,
    pub command_id: String,
    pub binding_id: String,
    pub company_id: String,
    pub actor_id: String,
    pub now: i64,
}

/// One prepared manifest row (retained `AttachmentManifestItem`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentManifestItem {
    pub link_id: String,
    pub source_id: String,
    pub purpose_key: String,
    pub checksum_sha256: String,
    pub media_type: String,
    pub bytes: i64,
}

/// Prepared binding: the cumulative manifest in selection order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedAttachmentBinding {
    pub manifest: Vec<AttachmentManifestItem>,
}

impl PreparedAttachmentBinding {
    /// Manifest as the `ProvisioningEvidenceFiles` trait returns it
    /// (JSON array of `AttachmentManifestItem` images).
    pub fn manifest_value(&self) -> Value {
        serde_json::to_value(&self.manifest).unwrap_or_else(|_| Value::Array(Vec::new()))
    }
}

/// Retained sanitized-evidence targets (`requiresSanitizedEvidenceAttestation`).
const SANITIZED_TARGETS: [&str; 5] = [
    "iam_review",
    "iam_migration",
    "company_release_acceptance",
    "people_provision_operation",
    "company_provisioning",
];

const PROVISIONING_TARGET: &str = "people_provision_operation";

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

/// Deduped 1-20 selection, first-seen order (TS `prepareAttachmentBinding` entry).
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

/// Retained `requireGenericFileTarget`: project files are native-owned.
fn require_generic_target(target_type: &str) -> Result<(), Error> {
    if target_type == "project" {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "NATIVE_PROJECT_FILES_REQUIRED",
            "Project files are served by the native project file service.",
        )
        .into());
    }
    Ok(())
}

/// Retained `bindingContextMatches`: purpose/kind exact, ref trimmed-equal.
fn context_matches(
    purpose: &str,
    component_kind: &str,
    component_ref: Option<&str>,
    set_purpose: &str,
    set_kind: &str,
    set_ref: Option<&str>,
) -> bool {
    purpose == set_purpose
        && component_kind == set_kind
        && component_ref.map(str::trim) == set_ref.map(str::trim)
}

/// Retained `validateBindingContract` for the single context; also
/// resolves the registry policy (TS contract validation looks the
/// purpose up, trimmed, before any set is read).
fn validate_contract(
    request: &ProvisioningEvidenceBindingRequest,
) -> Result<&'static AttachmentPolicy, Error> {
    if request.target_type.trim().is_empty()
        || request.binding_type.trim().is_empty()
        || request.purpose.trim().is_empty()
    {
        return Err(invalid(
            "ATTACHMENT_BINDING_CONTRACT_INVALID",
            "This domain action has no closed attachment binding contract.",
        ));
    }
    let ref_present = request
        .component_ref
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty());
    if matches!(
        request.component_kind.as_str(),
        "action" | "event" | "line" | "message"
    ) && !ref_present
    {
        return Err(invalid(
            "ATTACHMENT_BINDING_CONTRACT_INVALID",
            "This domain action has an invalid or duplicate attachment context.",
        ));
    }
    Ok(attachment_policy(
        &request.target_type,
        request.purpose.trim(),
        &request.component_kind,
    )?)
}

/// TS `set.bound` event id for one set.
fn bind_event_id(command_id: &str, set_id: &str) -> String {
    let hash = hex::encode(Sha256::digest(format!("{command_id}\0{set_id}").as_bytes()));
    format!("attachment-bind-{}", &hash[..32])
}

/// Retained legacy-writer guard (`erpx_files_assert_legacy_writer`):
/// locks the set row and refuses native-owned targets; the
/// field-native constraint maps to the retained 503 (generic-bind precedent).
async fn legacy_writer_guard(c: &mut PgConnection, set_id: &str) -> Result<(), Error> {
    sqlx::query_scalar::<_, bool>("SELECT erpx_files_assert_legacy_writer('set',$1)")
        .bind(set_id)
        .fetch_one(c)
        .await
        .map(|_| ())
        .map_err(|error| {
            if error.as_database_error().and_then(|db| db.constraint())
                == Some("field_file_native_writer")
            {
                PgTransactionError::Business(BusinessError::new(
                    FailureKind::Unavailable,
                    "FIELD_FILES_NATIVE_REQUIRED",
                    "The native Field file service is required.",
                ))
            } else {
                error.into()
            }
        })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SetFacts {
    target_type: String,
    target_id: String,
    purpose_key: String,
    component_kind: String,
    component_ref: Option<String>,
    state: String,
    expected_target_version: i64,
    policy_version: i64,
    required_count: i64,
}

/// Retained `setRow` (`RD_FILES_SET_BY_ID`, needed columns only),
/// locked for the bind; other-Company rows read as missing.
async fn fetch_set(c: &mut PgConnection, id: &str, company_id: &str) -> Result<SetFacts, Error> {
    let row = sqlx::query(
        "SELECT target_type,target_id,purpose_key,component_kind,component_ref,state,\
         expected_target_version,policy_version,required_count \
         FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE",
    )
    .bind(id)
    .bind(company_id)
    .fetch_optional(c)
    .await?
    .ok_or_else(missing)?;
    Ok(SetFacts {
        target_type: row.try_get("target_type")?,
        target_id: row.try_get("target_id")?,
        purpose_key: row.try_get("purpose_key")?,
        component_kind: row.try_get("component_kind")?,
        component_ref: row.try_get("component_ref")?,
        state: row.try_get("state")?,
        expected_target_version: row.try_get("expected_target_version")?,
        policy_version: row.try_get("policy_version")?,
        required_count: row.try_get("required_count")?,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LinkFacts {
    link_id: String,
    attachment_id: Option<String>,
    checksum_sha256: Option<String>,
    media_type: Option<String>,
    bytes: Option<i64>,
    source_state: Option<String>,
}

/// Retained `readAttachmentLinks64` (`RD_FILES_DRAFT_LINK_ROWS`):
/// draft links in creation order with their source facts.
async fn fetch_links(
    c: &mut PgConnection,
    set_id: &str,
    company_id: &str,
) -> Result<Vec<LinkFacts>, Error> {
    let rows = sqlx::query(
        "SELECT l.id link_id,l.attachment_id,a.checksum_sha256,a.media_type,a.bytes,\
         a.source_state FROM attachment_links l \
         JOIN attachment_sets s ON s.id=l.set_id \
         LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id \
         WHERE l.set_id=$1 AND s.company_id=$2 AND l.state='draft' \
         ORDER BY l.created_at,l.id",
    )
    .bind(set_id)
    .bind(company_id)
    .fetch_all(c)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(LinkFacts {
                link_id: row.try_get("link_id")?,
                attachment_id: row.try_get("attachment_id")?,
                checksum_sha256: row.try_get("checksum_sha256")?,
                media_type: row.try_get("media_type")?,
                bytes: row.try_get("bytes")?,
                source_state: row.try_get("source_state")?,
            })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BoundProvisioningSubject {
    company_id: String,
    target_id: String,
    version: i64,
}

fn bound_provisioning_subject(
    set: &SetFacts,
    request: &ProvisioningEvidenceBindingRequest,
    policy: &AttachmentPolicy,
) -> Result<BoundProvisioningSubject, Error> {
    if set.target_type != request.target_type || set.target_id != request.target_id {
        return Err(invalid(
            "ATTACHMENT_SET_TARGET",
            "A file set belongs to another record.",
        ));
    }
    if !context_matches(
        &request.purpose,
        &request.component_kind,
        request.component_ref.as_deref(),
        &set.purpose_key,
        &set.component_kind,
        set.component_ref.as_deref(),
    ) {
        return Err(invalid(
            "ATTACHMENT_BINDING_CONTEXT",
            "Choose only files prepared for this exact domain action and component.",
        ));
    }
    if set.state != "draft" {
        return Err(conflict(
            "ATTACHMENT_SET_LOCKED",
            "A file set was already bound or closed.",
        ));
    }
    if set.expected_target_version != request.expected_version
        || set.policy_version != policy.version
    {
        return Err(conflict(
            "ATTACHMENT_SET_STALE",
            "Create a file set for the current record version.",
        ));
    }
    if request.target_type != PROVISIONING_TARGET {
        return Err(invalid(
            "ATTACHMENT_TARGET_UNSUPPORTED",
            "This file target has no atomic version guard.",
        ));
    }
    Ok(BoundProvisioningSubject {
        company_id: request.company_id.clone(),
        target_id: set.target_id.clone(),
        version: set.expected_target_version,
    })
}

struct PreparedSet {
    set_id: String,
    subject: BoundProvisioningSubject,
    items: Vec<AttachmentManifestItem>,
}

/// Retained-link checks: scan-pending facts first (TS order), then
/// the set's `required_count`. Missing manifest facts fail closed
/// as scan-pending (business-evidence precedent; TS stringifies
/// nulls into the manifest).
fn manifest_items(
    set: &SetFacts,
    links: Vec<LinkFacts>,
) -> Result<Vec<AttachmentManifestItem>, Error> {
    if links.is_empty() {
        return Err(invalid(
            "ATTACHMENT_SET_EMPTY",
            "Bind at least one available file.",
        ));
    }
    let scan_pending = || {
        conflict(
            "ATTACHMENT_SCAN_PENDING",
            "Every active file must pass malware scanning before this action.",
        )
    };
    if links.iter().any(|link| {
        link.source_state.as_deref() != Some("available")
            || link.attachment_id.is_none()
            || link.checksum_sha256.is_none()
            || link.media_type.is_none()
            || link.bytes.is_none()
    }) {
        return Err(scan_pending());
    }
    if (links.len() as i64) < set.required_count {
        return Err(invalid(
            "ATTACHMENT_REQUIRED",
            "The reviewed file set does not meet its required count.",
        ));
    }
    links
        .into_iter()
        .map(|link| {
            Ok(AttachmentManifestItem {
                source_id: link.attachment_id.ok_or_else(scan_pending)?,
                checksum_sha256: link.checksum_sha256.ok_or_else(scan_pending)?,
                media_type: link.media_type.ok_or_else(scan_pending)?,
                bytes: link.bytes.ok_or_else(scan_pending)?,
                link_id: link.link_id,
                purpose_key: set.purpose_key.clone(),
            })
        })
        .collect()
}

/// Prepare and bind every selected draft set on the caller's
/// serializable unit, returning the cumulative manifest. The
/// caller unit must already hold its owner locks (Identity Access
/// locks the provision operation row first, exactly as retained);
/// the Files bundle lock is taken before the first Files read.
/// Any failure leaves the caller's transaction to roll back.
pub async fn prepare_attachment_binding(
    connection: &mut PgConnection,
    request: &ProvisioningEvidenceBindingRequest,
) -> Result<PreparedAttachmentBinding, Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("FILES_TRANSACTION_REQUIRED").into());
    }
    let level: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?;
    if level != "serializable" {
        return Err(PersistenceError::new("FILES_SERIALIZABLE_REQUIRED").into());
    }
    let ids = dedupe_selection(&request.attachment_set_ids)?;
    require_generic_target(&request.target_type)?;
    require_attachment_uploads_not_frozen_binding()?;
    let policy = validate_contract(request)?;
    lock_business_evidence_sources(&mut *connection).await?;

    // Phase A: retained per-set reads/checks in selection order,
    // before any write (TS queues writes until every set checks out).
    let mut prepared_sets: Vec<PreparedSet> = Vec::with_capacity(ids.len());
    for id in &ids {
        let set = fetch_set(&mut *connection, id, &request.company_id).await?;
        require_generic_target(&set.target_type)?;
        legacy_writer_guard(&mut *connection, id).await?;
        let subject = bound_provisioning_subject(&set, request, policy)?;
        let links = fetch_links(&mut *connection, id, &request.company_id).await?;
        let items = manifest_items(&set, links)?;
        if SANITIZED_TARGETS.contains(&set.target_type.as_str()) {
            let attested: Option<i32> = sqlx::query_scalar(
                "SELECT 1 FROM attachment_events attested \
                 WHERE attested.set_id=$1 AND attested.company_id=$2 \
                 AND attested.action='sanitization.attested' \
                 AND attested.created_at>=COALESCE((SELECT max(changed.created_at) \
                 FROM attachment_events changed WHERE changed.set_id=attested.set_id \
                 AND changed.action IN ('file.reserved','link.reused','link.withdrawn')),0) \
                 ORDER BY attested.created_at DESC LIMIT 1",
            )
            .bind(id)
            .bind(&request.company_id)
            .fetch_optional(&mut *connection)
            .await?;
            if attested.is_none() {
                return Err(invalid(
                    "ATTACHMENT_SANITIZATION_ATTESTATION_REQUIRED",
                    "Review the final file list and attest that it contains only sanitized evidence before binding it.",
                ));
            }
        }
        prepared_sets.push(PreparedSet {
            set_id: id.clone(),
            subject,
            items,
        });
    }

    // Phase B: retained steps per set (SR_058 links, SR_020 set,
    // SR_021 event with the cumulative manifest snapshot).
    let mut manifest: Vec<AttachmentManifestItem> = Vec::new();
    for prepared in &prepared_sets {
        if prepared.subject.company_id != request.company_id
            || prepared.subject.target_id != request.target_id
            || prepared.subject.version != request.expected_version
        {
            return Err(changed());
        }
        for item in &prepared.items {
            let updated = sqlx::query(
                "UPDATE attachment_links l SET state='bound',bound_at=$1,\
                 binding_type=$2,binding_id=$3 FROM attachment_sets s \
                 WHERE l.id=$4 AND l.set_id=s.id AND s.company_id=$5 \
                 AND l.state='draft'",
            )
            .bind(request.now)
            .bind(&request.binding_type)
            .bind(&request.binding_id)
            .bind(&item.link_id)
            .bind(&prepared.subject.company_id)
            .execute(&mut *connection)
            .await?
            .rows_affected();
            if updated != 1 {
                return Err(changed());
            }
            manifest.push(item.clone());
        }
        let updated = sqlx::query(
            "UPDATE attachment_sets SET state='bound',bound_at=$1,\
             bound_command_id=$2,updated_at=$3 \
             WHERE id=$4 AND company_id=$5 AND state='draft'",
        )
        .bind(request.now)
        .bind(&request.command_id)
        .bind(request.now)
        .bind(&prepared.set_id)
        .bind(&prepared.subject.company_id)
        .execute(&mut *connection)
        .await?
        .rows_affected();
        if updated != 1 {
            return Err(changed());
        }
        let manifest_json = serde_json::to_string(&manifest).map_err(|_| changed())?;
        let binding_type_json =
            serde_json::to_string(&request.binding_type).map_err(|_| changed())?;
        let binding_id_json = serde_json::to_string(&request.binding_id).map_err(|_| changed())?;
        let details = format!(
            "{{\"bindingType\":{binding_type_json},\"bindingId\":{binding_id_json},\"manifest\":{manifest_json}}}"
        )
        .replace('<', "\\u003c");
        sqlx::query(
            "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,\
             details_json,created_at) VALUES($1,$2,$3,$4,'set.bound',$5,$6)",
        )
        .bind(bind_event_id(&request.command_id, &prepared.set_id))
        .bind(&request.company_id)
        .bind(&prepared.set_id)
        .bind(&request.actor_id)
        .bind(details)
        .bind(request.now)
        .execute(&mut *connection)
        .await?;
    }
    Ok(PreparedAttachmentBinding { manifest })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn request() -> ProvisioningEvidenceBindingRequest {
        ProvisioningEvidenceBindingRequest {
            attachment_set_ids: ids(&["set-1"]),
            target_type: PROVISIONING_TARGET.to_owned(),
            binding_type: "people_provision_operation_evidence".to_owned(),
            purpose: "sanitized_provisioning_evidence".to_owned(),
            component_kind: "action".to_owned(),
            component_ref: Some("people_provision_operation:evidence".to_owned()),
            target_id: "op-1".to_owned(),
            expected_version: 3,
            command_id: "cmd-1".to_owned(),
            binding_id: "op-1:evidence:4".to_owned(),
            company_id: "company-1".to_owned(),
            actor_id: "user-1".to_owned(),
            now: 1_700_000_000_000,
        }
    }

    fn code(error: &Error) -> &'static str {
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error, got {error:?}");
        };
        error.code
    }

    #[test]
    fn selection_dedupes_first_seen_and_bounds_1_to_20() {
        assert_eq!(
            dedupe_selection(&ids(&["a", "b", "a", "c", "b"])).unwrap(),
            ids(&["a", "b", "c"])
        );
        for rejected in [ids(&[]), (0..21).map(|n| format!("s{n}")).collect()] {
            assert_eq!(
                code(&dedupe_selection(&rejected).err().unwrap()),
                "ATTACHMENT_SETS_REQUIRED"
            );
        }
        let twenty: Vec<String> = (0..20).map(|n| format!("s{n}")).collect();
        assert_eq!(dedupe_selection(&twenty).unwrap().len(), 20);
    }

    #[test]
    fn generic_target_refuses_project() {
        assert_eq!(
            code(&require_generic_target("project").err().unwrap()),
            "NATIVE_PROJECT_FILES_REQUIRED"
        );
        assert!(require_generic_target(PROVISIONING_TARGET).is_ok());
    }

    #[test]
    fn context_match_is_exact_with_trimmed_ref() {
        assert!(context_matches(
            "sanitized_provisioning_evidence",
            "action",
            Some(" people_provision_operation:evidence "),
            "sanitized_provisioning_evidence",
            "action",
            Some("people_provision_operation:evidence"),
        ));
        assert!(!context_matches(
            "sanitized_provisioning_evidence ",
            "action",
            Some("people_provision_operation:evidence"),
            "sanitized_provisioning_evidence",
            "action",
            Some("people_provision_operation:evidence"),
        ));
        assert!(!context_matches(
            "sanitized_provisioning_evidence",
            "record",
            Some("people_provision_operation:evidence"),
            "sanitized_provisioning_evidence",
            "action",
            Some("people_provision_operation:evidence"),
        ));
        assert!(context_matches("p", "record", None, "p", "record", None));
        assert!(!context_matches(
            "p",
            "record",
            None,
            "p",
            "record",
            Some("x")
        ));
    }

    #[test]
    fn contract_validation_mirrors_retained_rules() {
        let policy = validate_contract(&request()).unwrap();
        assert_eq!(policy.version, 1);
        assert!(SANITIZED_TARGETS.contains(&PROVISIONING_TARGET));

        let mut blank = request();
        blank.binding_type = "  ".to_owned();
        assert_eq!(
            code(&validate_contract(&blank).err().unwrap()),
            "ATTACHMENT_BINDING_CONTRACT_INVALID"
        );

        let mut no_ref = request();
        no_ref.component_ref = None;
        assert_eq!(
            code(&validate_contract(&no_ref).err().unwrap()),
            "ATTACHMENT_BINDING_CONTRACT_INVALID"
        );

        let mut unknown = request();
        unknown.purpose = "nope".to_owned();
        assert_eq!(
            code(&validate_contract(&unknown).err().unwrap()),
            "ATTACHMENT_POLICY_UNKNOWN"
        );
    }

    #[test]
    fn event_id_is_ts_hash_shape() {
        let first = bind_event_id("cmd-1", "set-1");
        assert_eq!(first, bind_event_id("cmd-1", "set-1"));
        assert_ne!(first, bind_event_id("cmd-1", "set-2"));
        assert_ne!(first, bind_event_id("cmd-2", "set-1"));
        let hash = first.strip_prefix("attachment-bind-").unwrap();
        assert_eq!(hash.len(), 32);
        assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn manifest_value_uses_retained_keys() {
        let prepared = PreparedAttachmentBinding {
            manifest: vec![AttachmentManifestItem {
                link_id: "link-1".to_owned(),
                source_id: "src-1".to_owned(),
                purpose_key: "sanitized_provisioning_evidence".to_owned(),
                checksum_sha256: "abc".to_owned(),
                media_type: "application/pdf".to_owned(),
                bytes: 42,
            }],
        };
        let value = prepared.manifest_value();
        assert_eq!(
            value,
            serde_json::json!([{
                "linkId": "link-1",
                "sourceId": "src-1",
                "purposeKey": "sanitized_provisioning_evidence",
                "checksumSha256": "abc",
                "mediaType": "application/pdf",
                "bytes": 42,
            }])
        );
        let text = serde_json::to_string(&prepared.manifest).unwrap();
        assert!(text.starts_with(r#"[{"linkId":"link-1""#), "{text}");
    }

    #[test]
    fn link_checks_follow_retained_order() {
        let set = SetFacts {
            target_type: PROVISIONING_TARGET.to_owned(),
            target_id: "op-1".to_owned(),
            purpose_key: "sanitized_provisioning_evidence".to_owned(),
            component_kind: "action".to_owned(),
            component_ref: Some("people_provision_operation:evidence".to_owned()),
            state: "draft".to_owned(),
            expected_target_version: 3,
            policy_version: 1,
            required_count: 2,
        };
        let link = |over: &dyn Fn(&mut LinkFacts)| {
            let mut facts = LinkFacts {
                link_id: "link-1".to_owned(),
                attachment_id: Some("src-1".to_owned()),
                checksum_sha256: Some("abc".to_owned()),
                media_type: Some("application/pdf".to_owned()),
                bytes: Some(42),
                source_state: Some("available".to_owned()),
            };
            over(&mut facts);
            facts
        };
        assert_eq!(
            code(&manifest_items(&set, vec![]).err().unwrap()),
            "ATTACHMENT_SET_EMPTY"
        );
        assert_eq!(
            code(
                &manifest_items(
                    &set,
                    vec![link(&|f| f.source_state = Some("scanning".into()))]
                )
                .err()
                .unwrap()
            ),
            "ATTACHMENT_SCAN_PENDING"
        );
        assert_eq!(
            code(&manifest_items(&set, vec![link(&|_| {})]).err().unwrap()),
            "ATTACHMENT_REQUIRED"
        );
        let items = manifest_items(&set, vec![link(&|_| {}), link(&|_| {})]).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].purpose_key, "sanitized_provisioning_evidence");
    }

    #[test]
    fn bound_subject_binds_locked_set_to_requested_owner() {
        let policy = validate_contract(&request()).unwrap();
        let set = |over: &dyn Fn(&mut SetFacts)| {
            let mut facts = SetFacts {
                target_type: PROVISIONING_TARGET.to_owned(),
                target_id: "op-1".to_owned(),
                purpose_key: "sanitized_provisioning_evidence".to_owned(),
                component_kind: "action".to_owned(),
                component_ref: Some("people_provision_operation:evidence".to_owned()),
                state: "draft".to_owned(),
                expected_target_version: 3,
                policy_version: 1,
                required_count: 1,
            };
            over(&mut facts);
            facts
        };
        let subject = bound_provisioning_subject(&set(&|_| {}), &request(), policy).unwrap();
        assert_eq!(subject.company_id, "company-1");
        assert_eq!(subject.target_id, "op-1");
        assert_eq!(subject.version, 3);
        assert_eq!(
            code(
                &bound_provisioning_subject(&set(&|f| f.target_id = "op-2".into()), &request(), policy)
                    .err()
                    .unwrap()
            ),
            "ATTACHMENT_SET_TARGET"
        );
        assert_eq!(
            code(
                &bound_provisioning_subject(
                    &set(&|f| f.expected_target_version = 2),
                    &request(),
                    policy
                )
                .err()
                .unwrap()
            ),
            "ATTACHMENT_SET_STALE"
        );
        assert_eq!(
            code(
                &bound_provisioning_subject(&set(&|f| f.state = "bound".into()), &request(), policy)
                    .err()
                    .unwrap()
            ),
            "ATTACHMENT_SET_LOCKED"
        );
        let mut other = request();
        other.target_type = "other_target".to_owned();
        assert_eq!(
            code(
                &bound_provisioning_subject(
                    &set(&|f| f.target_type = "other_target".into()),
                    &other,
                    policy
                )
                .err()
                .unwrap()
            ),
            "ATTACHMENT_TARGET_UNSUPPORTED"
        );
    }
}
