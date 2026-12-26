//! Native Legal law-corpus commands: official source registration, law
//! revision and knowledge-text import, applicability proposal/approval and
//! independent source review.
//!
//! Faithful port of the retained application
//! (`modules/legal/server/src/application/law-corpus.ts`) over the native
//! auxiliary actor. The owner unit stays in the adapter: replay is checked
//! first, item guards are re-checked, and receipt/audit/outbox/version
//! advance/event are written in the same serializable transaction.
use crate::domain::{
    auxiliary::{LegalAuxiliaryActor, validate_reason},
    legal_features::{legal_invalid, valid_calendar_date},
    legal_lawcorpus::{
        CHUNKS_PER_IMPORT_MAX, IMPORT_TEXT_MAX, LawChunk, LawCorpusAction, normalize_chunk,
        official_law_url,
    },
    legal_records::sha256_hex,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, IdentifierSource,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;

pub type LawCorpusError = PgTransactionError<BusinessError>;
pub type LawCorpusFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, LawCorpusError>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LawItemRow {
    pub kind: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LawDocumentRow {
    pub id: String,
    pub item_id: String,
    pub checksum: String,
    pub media_type: String,
    pub attachment_link_id: Option<String>,
    pub object_key: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LawApplicabilityRow {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub created_by: String,
}

/// One pending/approved source review row (law revision or text review).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LawReviewRow {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub created_by: String,
    pub document_id: String,
    pub document_checksum: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChunkWire {
    page: i64,
    #[serde(default)]
    page_mapping: Option<bool>,
    #[serde(default)]
    section: Option<String>,
    text: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LawCorpusWire {
    action: String,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    expected_version: Option<i64>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    source_url: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    document_id: Option<String>,
    #[serde(default)]
    extraction_method: Option<String>,
    #[serde(default)]
    inspection_id: Option<String>,
    #[serde(default)]
    chunks: Option<Vec<ChunkWire>>,
    #[serde(default)]
    source_id: Option<String>,
    #[serde(default)]
    source_check_id: Option<String>,
    #[serde(default)]
    revision_label: Option<String>,
    #[serde(default)]
    published_on: Option<String>,
    #[serde(default)]
    effective_from: Option<String>,
    #[serde(default)]
    effective_until: Option<String>,
    #[serde(default)]
    revision_id: Option<String>,
    #[serde(default)]
    applies: Option<bool>,
    #[serde(default)]
    basis: Option<String>,
    #[serde(default)]
    applicability_id: Option<String>,
    #[serde(default)]
    applicability_version: Option<i64>,
    #[serde(default)]
    revision_version: Option<i64>,
    #[serde(default)]
    text_review_id: Option<String>,
    #[serde(default)]
    text_review_version: Option<i64>,
    #[serde(default)]
    original_verified: Option<bool>,
    #[serde(default)]
    dates_verified: Option<bool>,
    #[serde(default)]
    text_verified: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct LawCorpusCommand {
    pub action: LawCorpusAction,
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
    pub source_url: Option<String>,
    pub title: Option<String>,
    pub document_id: Option<String>,
    pub extraction_method: Option<String>,
    pub inspection_id: Option<String>,
    pub chunks: Vec<LawChunk>,
    pub source_id: Option<String>,
    pub source_check_id: Option<String>,
    pub revision_label: Option<String>,
    pub published_on: Option<String>,
    pub effective_from: Option<String>,
    pub effective_until: Option<String>,
    pub revision_id: Option<String>,
    pub applies: Option<bool>,
    pub basis: Option<String>,
    pub applicability_id: Option<String>,
    pub applicability_version: Option<i64>,
    pub revision_version: Option<i64>,
    pub text_review_id: Option<String>,
    pub text_review_version: Option<i64>,
    pub original_verified: Option<bool>,
    pub dates_verified: Option<bool>,
    pub text_verified: Option<bool>,
}

/// One serializable Legal law-corpus unit. Every method borrows the caller's
/// connection; none opens an independent transaction or performs provider work.
#[allow(clippy::too_many_arguments)]
pub trait LegalLawCorpusPorts {
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        raw: &'a Value,
    ) -> LawCorpusFuture<'a, Option<Value>>;
    fn item<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> LawCorpusFuture<'a, Option<LawItemRow>>;
    /// Retained item guards: advisory locks, preparation-only for Company
    /// law work by a manager, no executing/completed destruction, settings
    /// enabled, and the visible item still at the expected version (with an
    /// editor membership when `edit`).
    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        expected_version: i64,
        edit: bool,
        preparation: bool,
    ) -> LawCorpusFuture<'a, ()>;
    /// Document-access read (`legal_rd_document` plus disposed/destroying
    /// failures); `None` when the document is unavailable.
    fn source_document<'a>(
        &'a mut self,
        document_id: &'a str,
    ) -> LawCorpusFuture<'a, Option<LawDocumentRow>>;
    /// Files-owner clean-source link fact (`RD_LEGAL_CORPUS_SOURCE_LINK`).
    fn clean_source_link<'a>(
        &'a mut self,
        attachment_link_id: Option<&'a str>,
        company: &'a str,
        checksum: &'a str,
    ) -> LawCorpusFuture<'a, bool>;
    fn corpus_source_guard<'a>(
        &'a mut self,
        document_id: &'a str,
        item_id: &'a str,
        company: &'a str,
        checksum: &'a str,
    ) -> LawCorpusFuture<'a, ()>;
    fn inspection_result<'a>(
        &'a mut self,
        inspection_id: &'a str,
        document_id: &'a str,
    ) -> LawCorpusFuture<'a, Option<String>>;
    fn register_source<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a str,
        item_id: &'a str,
        title: &'a str,
        source_url: &'a str,
        now: i64,
    ) -> LawCorpusFuture<'a, ()>;
    fn registered_source<'a>(
        &'a mut self,
        source_id: &'a str,
        item_id: &'a str,
        company: &'a str,
    ) -> LawCorpusFuture<'a, bool>;
    fn pending_check<'a>(
        &'a mut self,
        check_id: &'a str,
        source_id: &'a str,
        company: &'a str,
        checksum: &'a str,
    ) -> LawCorpusFuture<'a, bool>;
    fn law_source_guard<'a>(
        &'a mut self,
        source_id: &'a str,
        company: &'a str,
        item_id: &'a str,
    ) -> LawCorpusFuture<'a, ()>;
    #[allow(clippy::too_many_arguments)]
    fn import_revision<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a str,
        item_id: &'a str,
        source_id: &'a str,
        document_id: &'a str,
        checksum: &'a str,
        label: &'a str,
        published_on: &'a str,
        effective_from: &'a str,
        effective_until: Option<&'a str>,
        method: &'a str,
        inspection_id: Option<&'a str>,
        now: i64,
    ) -> LawCorpusFuture<'a, ()>;
    #[allow(clippy::too_many_arguments)]
    fn insert_chunk<'a>(
        &'a mut self,
        chunk_id: &'a str,
        company: &'a str,
        item_id: &'a str,
        document_id: &'a str,
        checksum: &'a str,
        revision_id: Option<&'a str>,
        review_id: Option<&'a str>,
        chunk: &'a LawChunk,
        text_checksum: &'a str,
    ) -> LawCorpusFuture<'a, ()>;
    fn source_check_guard<'a>(
        &'a mut self,
        check_id: &'a str,
        checksum: &'a str,
    ) -> LawCorpusFuture<'a, ()>;
    fn bind_source_check<'a>(
        &'a mut self,
        key: &'a str,
        check_id: &'a str,
    ) -> LawCorpusFuture<'a, ()>;
    fn import_document_text<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a str,
        item_id: &'a str,
        document_id: &'a str,
        checksum: &'a str,
        method: &'a str,
        inspection_id: Option<&'a str>,
        now: i64,
    ) -> LawCorpusFuture<'a, ()>;
    fn approved_revision<'a>(
        &'a mut self,
        revision_id: &'a str,
        item_id: &'a str,
        company: &'a str,
    ) -> LawCorpusFuture<'a, bool>;
    fn law_revision_guard<'a>(
        &'a mut self,
        revision_id: &'a str,
        item_id: &'a str,
    ) -> LawCorpusFuture<'a, ()>;
    fn propose_applicability<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a str,
        item_id: &'a str,
        revision_id: &'a str,
        applies: bool,
        basis: &'a str,
        now: i64,
    ) -> LawCorpusFuture<'a, ()>;
    fn applicability_row<'a>(
        &'a mut self,
        applicability_id: &'a str,
        item_id: &'a str,
        company: &'a str,
    ) -> LawCorpusFuture<'a, Option<LawApplicabilityRow>>;
    fn applicability_guard<'a>(
        &'a mut self,
        applicability_id: &'a str,
        version: i64,
        actor_user: &'a str,
        company: &'a str,
    ) -> LawCorpusFuture<'a, ()>;
    fn approve_applicability<'a>(
        &'a mut self,
        applicability_id: &'a str,
        version: i64,
        actor_user: &'a str,
        now: i64,
    ) -> LawCorpusFuture<'a, ()>;
    fn review_row<'a>(
        &'a mut self,
        law: bool,
        review_id: &'a str,
        item_id: &'a str,
        company: &'a str,
    ) -> LawCorpusFuture<'a, Option<LawReviewRow>>;
    fn review_guard<'a>(
        &'a mut self,
        law: bool,
        retiring: bool,
        review_id: &'a str,
        version: i64,
        state: &'a str,
        actor_user: Option<&'a str>,
        company: &'a str,
    ) -> LawCorpusFuture<'a, ()>;
    #[allow(clippy::too_many_arguments)]
    fn decide_review<'a>(
        &'a mut self,
        law: bool,
        state: &'a str,
        actor_user: &'a str,
        now: i64,
        reason: &'a str,
        review_id: &'a str,
        version: i64,
        expected_state: &'a str,
    ) -> LawCorpusFuture<'a, ()>;
    fn review_source_check<'a>(&'a mut self, revision_id: &'a str) -> LawCorpusFuture<'a, ()>;
    /// Writes receipt, audit, outbox, the item version advance
    /// (compare-and-swap on the expected version) and the event in the
    /// caller's transaction.
    #[allow(clippy::too_many_arguments)]
    fn commit<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        version: i64,
        expected_version: i64,
        event_id: &'a str,
        note: &'a str,
        result: Value,
        now: i64,
    ) -> LawCorpusFuture<'a, Value>;
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("LEGAL_REQUEST_INVALID", message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn required(value: Option<String>) -> Result<String, BusinessError> {
    value.ok_or_else(|| invalid("Supply every required Legal law field."))
}

fn positive(value: Option<i64>) -> Result<i64, BusinessError> {
    value
        .filter(|v| *v > 0)
        .ok_or_else(|| invalid("Use a current Legal record version."))
}

fn required_date(value: Option<String>) -> Result<String, BusinessError> {
    let value = required(value)?;
    if !valid_calendar_date(&value) {
        return Err(invalid("Use valid calendar dates."));
    }
    Ok(value)
}

/// Parse and shape-check one law-corpus command body against the retained
/// zod schemas (base schema first, then the per-action branch schemas).
pub fn parse_lawcorpus_command(raw: &Value) -> Result<LawCorpusCommand, BusinessError> {
    let wire: LawCorpusWire = serde_json::from_value(raw.clone())
        .map_err(|_| invalid("Use a current Legal law action."))?;
    let action = LawCorpusAction::parse(&wire.action)
        .ok_or_else(|| invalid("Use a current Legal law action."))?;
    let id = required(wire.id.clone())?;
    if id.is_empty() {
        return Err(invalid("Choose the current Legal record."));
    }
    let expected_version = positive(wire.expected_version)?;
    let reason = validate_reason(wire.reason.as_deref().unwrap_or_default())?;
    let mut command = LawCorpusCommand {
        action,
        id,
        expected_version,
        reason,
        source_url: wire.source_url.clone(),
        title: None,
        document_id: wire.document_id.clone(),
        extraction_method: wire.extraction_method.clone(),
        inspection_id: wire.inspection_id.clone(),
        chunks: Vec::new(),
        source_id: wire.source_id.clone(),
        source_check_id: wire.source_check_id.clone(),
        revision_label: None,
        published_on: None,
        effective_from: None,
        effective_until: wire.effective_until.clone(),
        revision_id: wire.revision_id.clone(),
        applies: wire.applies,
        basis: None,
        applicability_id: wire.applicability_id.clone(),
        applicability_version: wire.applicability_version,
        revision_version: wire.revision_version,
        text_review_id: wire.text_review_id.clone(),
        text_review_version: wire.text_review_version,
        original_verified: wire.original_verified,
        dates_verified: wire.dates_verified,
        text_verified: wire.text_verified,
    };
    match action {
        LawCorpusAction::SourceRegister => {
            let url = required(wire.source_url.clone())?;
            if url.chars().count() > 2000 {
                return Err(invalid("Use a current official source URL."));
            }
            let title = wire.title.as_deref().unwrap_or_default().trim().to_owned();
            if !(3..=300).contains(&title.chars().count()) {
                return Err(invalid("Name the official source in 3 to 300 characters."));
            }
            command.title = Some(title);
        }
        LawCorpusAction::RevisionImport | LawCorpusAction::KnowledgeImport => {
            required(wire.document_id.clone())?;
            match wire.extraction_method.as_deref() {
                Some("manual") | Some("ocr") => {}
                _ => return Err(invalid("Choose a supported extraction method.")),
            }
            let wire_chunks = wire
                .chunks
                .clone()
                .filter(|c| (1..=CHUNKS_PER_IMPORT_MAX).contains(&c.len()))
                .ok_or_else(|| invalid("Review 1 to 300 source text chunks."))?;
            let mut chunks = Vec::with_capacity(wire_chunks.len());
            for chunk in &wire_chunks {
                chunks.push(normalize_chunk(
                    chunk.page,
                    chunk.page_mapping,
                    chunk.section.clone(),
                    chunk.text.clone(),
                )?);
            }
            if chunks.iter().map(|c| c.text.chars().count()).sum::<usize>() > IMPORT_TEXT_MAX {
                return Err(invalid(
                    "Reviewed text is limited to 200,000 characters per import.",
                ));
            }
            command.chunks = chunks;
            if action == LawCorpusAction::RevisionImport {
                required(wire.source_id.clone())?;
                let label = wire
                    .revision_label
                    .as_deref()
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                if !(1..=200).contains(&label.chars().count()) {
                    return Err(invalid("Name the law revision in 1 to 200 characters."));
                }
                command.revision_label = Some(label);
                command.published_on = Some(required_date(wire.published_on.clone())?);
                command.effective_from = Some(required_date(wire.effective_from.clone())?);
                if let Some(until) = &wire.effective_until
                    && !valid_calendar_date(until) {
                        return Err(invalid("Use valid calendar dates."));
                    }
            }
        }
        LawCorpusAction::ApplicabilityPropose => {
            required(wire.revision_id.clone())?;
            if wire.applies.is_none() {
                return Err(invalid("State whether the revision applies."));
            }
            let basis = wire.basis.as_deref().unwrap_or_default().trim().to_owned();
            if !(10..=12000).contains(&basis.chars().count()) {
                return Err(invalid("Explain applicability in 10 to 12,000 characters."));
            }
            command.basis = Some(basis);
        }
        LawCorpusAction::ApplicabilityApprove => {
            required(wire.applicability_id.clone())?;
            positive(wire.applicability_version)?;
        }
        LawCorpusAction::RevisionApprove | LawCorpusAction::RevisionRetire => {
            required(wire.revision_id.clone())?;
            positive(wire.revision_version)?;
        }
        LawCorpusAction::KnowledgeApprove => {
            required(wire.text_review_id.clone())?;
            positive(wire.text_review_version)?;
        }
    }
    Ok(command)
}

fn same_person(actor: &LegalAuxiliaryActor, user_id: &str) -> bool {
    actor.user_id.as_str() == user_id
}

async fn readable_document<P: LegalLawCorpusPorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    document_id: &str,
    item_id: &str,
) -> Result<LawDocumentRow, LawCorpusError> {
    let document = ports.source_document(document_id).await?.ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "LEGAL_NOT_FOUND",
            "Document unavailable.",
        )
    })?;
    if document.item_id != item_id {
        return Err(legal_invalid("Choose an immutable document from this record.").into());
    }
    let has_object = document
        .object_key
        .as_deref()
        .is_some_and(|value| !value.is_empty());
    if has_object
        && !ports
            .clean_source_link(
                document.attachment_link_id.as_deref(),
                actor.company_id.as_str(),
                &document.checksum,
            )
            .await?
    {
        return Err(conflict(
            "LEGAL_SOURCE_QUARANTINED",
            "The original must pass quarantine and scanning before its text can be reviewed.",
        )
        .into());
    }
    Ok(document)
}

/// Retained `extractionEvidence`: returns the inspection page-mapping flag.
async fn extraction_page_mapping<P: LegalLawCorpusPorts>(
    ports: &mut P,
    document: &LawDocumentRow,
    method: &str,
    inspection_id: Option<&str>,
) -> Result<bool, LawCorpusError> {
    if method == "ocr" && inspection_id.is_none() {
        return Err(
            legal_invalid("Select the extraction inspection for this immutable original.").into(),
        );
    }
    let Some(inspection_id) = inspection_id else {
        return Ok(false);
    };
    let result = ports
        .inspection_result(inspection_id, &document.id)
        .await?
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let checksum_ok = result
        .as_ref()
        .and_then(|value| value.get("checksum"))
        .and_then(Value::as_str)
        == Some(document.checksum.as_str());
    if !checksum_ok {
        return Err(conflict(
            "LEGAL_SOURCE_CHECKSUM",
            "The extraction does not match this immutable original.",
        )
        .into());
    }
    Ok(result
        .and_then(|value| value.get("pageMapping").and_then(Value::as_bool))
        .unwrap_or(false))
}

struct ChunkInsert<'a> {
    company: &'a str,
    item_id: &'a str,
    document: &'a LawDocumentRow,
    chunks: &'a [LawChunk],
    revision_id: Option<&'a str>,
    review_id: Option<&'a str>,
}

async fn insert_chunks<P: LegalLawCorpusPorts>(
    ports: &mut P,
    identifiers: &mut impl IdentifierSource,
    req: ChunkInsert<'_>,
) -> Result<(), LawCorpusError> {
    let ChunkInsert {
        company,
        item_id,
        document,
        chunks,
        revision_id,
        review_id,
    } = req;
    for chunk in chunks {
        let chunk_id = identifiers.next().as_str().to_owned();
        let text_checksum = sha256_hex(chunk.text.as_bytes());
        ports
            .insert_chunk(
                &chunk_id,
                company,
                item_id,
                &document.id,
                &document.checksum,
                revision_id,
                review_id,
                chunk,
                &text_checksum,
            )
            .await?;
    }
    Ok(())
}

const DOCX_MEDIA_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

/// Execute one law-corpus command. `request_hash` is the exact body hash
/// used by the retained receipt, so a lost response replays the result.
#[allow(clippy::too_many_arguments)]
pub async fn execute_lawcorpus_command<P: LegalLawCorpusPorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    identifiers: &mut impl IdentifierSource,
    now: i64,
) -> Result<Value, LawCorpusError> {
    let command = parse_lawcorpus_command(raw)?;
    let operation = command.action.operation();
    if !actor.can(command.action.permission()) {
        return Err(forbidden(
            "PERMISSION_REQUIRED",
            "Your selected role cannot run this Legal law command.",
        )
        .into());
    }
    if command.action.is_law() && !actor.company_scoped() {
        return Err(forbidden(
            "LEGAL_COMPANY_SCOPE",
            "Manage the law corpus through a Company assignment.",
        )
        .into());
    }
    let item_id = command.id.clone();
    let Some(item) = ports.item(actor, &item_id).await? else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "LEGAL_NOT_FOUND",
            "Legal record is unavailable in your current scope.",
        )
        .into());
    };
    if command.action.is_law() && item.kind != "rule" {
        return Err(legal_invalid("Attach official law evidence to a jurisdiction rule.").into());
    }
    if !command.action.is_law() && item.kind == "rule" {
        return Err(legal_invalid(
            "Official law text requires a law revision and a separate Company applicability review.",
        )
        .into());
    }
    if let Some(prior) = ports
        .replay(actor, key, request_hash, operation, &item_id, raw)
        .await?
    {
        return Ok(prior);
    }
    if item.version != command.expected_version {
        return Err(conflict(
            "LEGAL_VERSION_CONFLICT",
            "The record changed. Refresh first.",
        )
        .into());
    }
    ports
        .guard_changes(
            actor,
            &item_id,
            command.expected_version,
            !command.action.approving(),
            command.action.is_law(),
        )
        .await?;
    let company = actor.company_id.as_str().to_owned();
    let actor_user = actor.user_id.as_str().to_owned();
    let mut evidence_id = key.as_str().to_owned();
    match command.action {
        LawCorpusAction::SourceRegister => {
            let url = official_law_url(command.source_url.as_deref().unwrap_or_default())?;
            ports
                .register_source(
                    actor,
                    key.as_str(),
                    &item_id,
                    command.title.as_deref().unwrap_or_default(),
                    &url,
                    now,
                )
                .await?;
        }
        LawCorpusAction::RevisionImport | LawCorpusAction::KnowledgeImport => {
            let document_id = command.document_id.as_deref().unwrap_or_default();
            let method = command.extraction_method.as_deref().unwrap_or_default();
            let document = readable_document(ports, actor, document_id, &item_id).await?;
            ports
                .corpus_source_guard(&document.id, &item_id, &company, &document.checksum)
                .await?;
            let page_mapping =
                extraction_page_mapping(ports, &document, method, command.inspection_id.as_deref())
                    .await?;
            let mut chunks = command.chunks.clone();
            if (method == "ocr" && !page_mapping) || document.media_type == DOCX_MEDIA_TYPE {
                for chunk in &mut chunks {
                    chunk.page_mapping = false;
                }
            }
            if command.action == LawCorpusAction::RevisionImport {
                let effective_from = command.effective_from.as_deref().unwrap_or_default();
                if let Some(until) = command.effective_until.as_deref()
                    && until <= effective_from {
                        return Err(legal_invalid("Effective date range is reversed.").into());
                    }
                let source_id = command.source_id.as_deref().unwrap_or_default();
                if !ports
                    .registered_source(source_id, &item_id, &company)
                    .await?
                {
                    return Err(
                        legal_invalid("Choose this rule's registered official source.").into(),
                    );
                }
                if let Some(check_id) = command.source_check_id.as_deref()
                    && !ports
                        .pending_check(check_id, source_id, &company, &document.checksum)
                        .await?
                    {
                        return Err(conflict(
                            "LEGAL_SOURCE_CHECKSUM",
                            "The uploaded original must match the pending official-source download checksum.",
                        )
                        .into());
                    }
                ports
                    .law_source_guard(source_id, &company, &item_id)
                    .await?;
                ports
                    .import_revision(
                        actor,
                        key.as_str(),
                        &item_id,
                        source_id,
                        &document.id,
                        &document.checksum,
                        command.revision_label.as_deref().unwrap_or_default(),
                        command.published_on.as_deref().unwrap_or_default(),
                        effective_from,
                        command.effective_until.as_deref(),
                        method,
                        command.inspection_id.as_deref(),
                        now,
                    )
                    .await?;
                insert_chunks(
                    ports,
                    identifiers,
                    ChunkInsert {
                        company: &company,
                        item_id: &item_id,
                        document: &document,
                        chunks: &chunks,
                        revision_id: Some(key.as_str()),
                        review_id: None,
                    },
                )
                .await?;
                if let Some(check_id) = command.source_check_id.as_deref() {
                    ports
                        .source_check_guard(check_id, &document.checksum)
                        .await?;
                    ports.bind_source_check(key.as_str(), check_id).await?;
                }
            } else {
                ports
                    .import_document_text(
                        actor,
                        key.as_str(),
                        &item_id,
                        &document.id,
                        &document.checksum,
                        method,
                        command.inspection_id.as_deref(),
                        now,
                    )
                    .await?;
                insert_chunks(
                    ports,
                    identifiers,
                    ChunkInsert {
                        company: &company,
                        item_id: &item_id,
                        document: &document,
                        chunks: &chunks,
                        revision_id: None,
                        review_id: Some(key.as_str()),
                    },
                )
                .await?;
            }
        }
        LawCorpusAction::ApplicabilityPropose => {
            let revision_id = command.revision_id.as_deref().unwrap_or_default();
            if !ports
                .approved_revision(revision_id, &item_id, &company)
                .await?
            {
                return Err(legal_invalid("Assess an independently approved law revision.").into());
            }
            ports.law_revision_guard(revision_id, &item_id).await?;
            ports
                .propose_applicability(
                    actor,
                    key.as_str(),
                    &item_id,
                    revision_id,
                    command.applies.unwrap_or(false),
                    command.basis.as_deref().unwrap_or_default(),
                    now,
                )
                .await?;
        }
        LawCorpusAction::ApplicabilityApprove => {
            let applicability_id = command.applicability_id.as_deref().unwrap_or_default();
            let version = command.applicability_version.unwrap_or_default();
            let row = ports
                .applicability_row(applicability_id, &item_id, &company)
                .await?;
            let Some(row) = row else {
                return Err(
                    conflict("LEGAL_VERSION_CONFLICT", "Applicability changed. Refresh.").into(),
                );
            };
            if row.version != version || row.state != "pending" {
                return Err(
                    conflict("LEGAL_VERSION_CONFLICT", "Applicability changed. Refresh.").into(),
                );
            }
            if same_person(actor, &row.created_by) {
                return Err(forbidden(
                    "LEGAL_INDEPENDENT_REVIEW",
                    "An independent reviewer must verify Company applicability.",
                )
                .into());
            }
            evidence_id = row.id.clone();
            ports
                .applicability_guard(&row.id, row.version, &actor_user, &company)
                .await?;
            ports
                .approve_applicability(&row.id, row.version, &actor_user, now)
                .await?;
        }
        LawCorpusAction::RevisionApprove
        | LawCorpusAction::RevisionRetire
        | LawCorpusAction::KnowledgeApprove => {
            let law = command.action.is_law();
            let retiring = command.action.retiring();
            let review_id = if law {
                command.revision_id.as_deref().unwrap_or_default()
            } else {
                command.text_review_id.as_deref().unwrap_or_default()
            };
            let version = if law {
                command.revision_version.unwrap_or_default()
            } else {
                command.text_review_version.unwrap_or_default()
            };
            let expected_state = if retiring { "approved" } else { "pending" };
            let row = ports.review_row(law, review_id, &item_id, &company).await?;
            let Some(row) = row else {
                return Err(conflict(
                    "LEGAL_VERSION_CONFLICT",
                    "The source review changed. Refresh.",
                )
                .into());
            };
            if row.version != version || row.state != expected_state {
                return Err(conflict(
                    "LEGAL_VERSION_CONFLICT",
                    "The source review changed. Refresh.",
                )
                .into());
            }
            if !retiring {
                let literals_ok = if law {
                    command.original_verified == Some(true)
                        && command.dates_verified == Some(true)
                        && command.text_verified == Some(true)
                } else {
                    command.text_verified == Some(true)
                };
                if !literals_ok {
                    return Err(
                        legal_invalid("Confirm every source verification statement.").into(),
                    );
                }
                if same_person(actor, &row.created_by) {
                    return Err(forbidden(
                        "LEGAL_INDEPENDENT_REVIEW",
                        "An independent reviewer must verify the original, extracted text and dates.",
                    )
                    .into());
                }
                let document = readable_document(ports, actor, &row.document_id, &item_id).await?;
                if document.checksum != row.document_checksum {
                    return Err(
                        conflict("LEGAL_SOURCE_CHECKSUM", "The source checksum changed.").into(),
                    );
                }
                ports
                    .corpus_source_guard(&document.id, &item_id, &company, &document.checksum)
                    .await?;
            }
            evidence_id = row.id.clone();
            ports
                .review_guard(
                    law,
                    retiring,
                    &row.id,
                    row.version,
                    &row.state,
                    if retiring {
                        None
                    } else {
                        Some(actor_user.as_str())
                    },
                    &company,
                )
                .await?;
            ports
                .decide_review(
                    law,
                    if retiring { "retired" } else { "approved" },
                    &actor_user,
                    now,
                    &command.reason,
                    &row.id,
                    row.version,
                    expected_state,
                )
                .await?;
            if law && !retiring {
                ports.review_source_check(&row.id).await?;
            }
        }
    }
    let next_version = item.version + 1;
    let result = json!({
        "id": item_id,
        "evidenceId": evidence_id,
        "version": next_version,
        "state": if command.action.approving() {
            if command.action.retiring() { "retired" } else { "approved" }
        } else {
            "pending"
        },
    });
    let event_id = identifiers.next().as_str().to_owned();
    ports
        .commit(
            actor,
            key,
            request_hash,
            operation,
            &item_id,
            next_version,
            command.expected_version,
            &event_id,
            &command.reason,
            result,
            now,
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::legal_lawcorpus::LawChunk;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, RecordId, UserId,
    };
    use std::collections::VecDeque;

    fn actor(permissions: &[&str]) -> LegalAuxiliaryActor {
        actor_scoped(permissions, false)
    }

    fn actor_scoped(permissions: &[&str], branch: bool) -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user-one").unwrap(),
            assignment_id: AssignmentId::new("assignment-one").unwrap(),
            holding_id: HoldingId::new("holding-one").unwrap(),
            company_id: CompanyId::new("company-one").unwrap(),
            branch_id: branch.then(|| RecordId::new("branch-one").unwrap()),
            department_id: None,
            role: "legal_manager".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    struct Ids(VecDeque<&'static str>);
    impl IdentifierSource for Ids {
        fn next(&mut self) -> RecordId {
            RecordId::new(self.0.pop_front().unwrap_or("event-fallback")).unwrap()
        }
    }

    macro_rules! ok {
        ($value:expr) => {
            Box::pin(async move { Ok($value) })
        };
    }

    #[derive(Default)]
    struct Fake {
        replay: Option<Value>,
        item: Option<LawItemRow>,
        document: Option<LawDocumentRow>,
        clean: bool,
        inspection: Option<String>,
        registered: bool,
        pending: bool,
        approved: bool,
        applicability: Option<LawApplicabilityRow>,
        review: Option<LawReviewRow>,
        committed: Option<Value>,
        chunks: Vec<(String, bool)>,
        registered_url: Option<String>,
        decided: Option<String>,
        replay_actor: Option<LegalAuxiliaryActor>,
        replay_operation: Option<String>,
        replay_aggregate: Option<String>,
        commit_operation: Option<String>,
        commit_aggregate: Option<String>,
    }

    fn rule_item() -> LawItemRow {
        LawItemRow {
            kind: "rule".into(),
            state: "active".into(),
            version: 2,
        }
    }

    fn source_document() -> LawDocumentRow {
        LawDocumentRow {
            id: "document-one".into(),
            item_id: "item-one".into(),
            checksum: "sum-one".into(),
            media_type: "text/plain".into(),
            attachment_link_id: Some("link-one".into()),
            object_key: Some("objects/document-one".into()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    impl LegalLawCorpusPorts for Fake {
        fn replay<'a>(
            &'a mut self,
            actor: &'a LegalAuxiliaryActor,
            _k: &'a CommandKey,
            _h: &'a str,
            operation: &'a str,
            aggregate: &'a str,
            _r: &'a Value,
        ) -> LawCorpusFuture<'a, Option<Value>> {
            self.replay_actor = Some(actor.clone());
            self.replay_operation = Some(operation.to_owned());
            self.replay_aggregate = Some(aggregate.to_owned());
            ok!(self.replay.clone())
        }
        fn item<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _i: &'a str,
        ) -> LawCorpusFuture<'a, Option<LawItemRow>> {
            ok!(self.item.clone())
        }
        fn guard_changes<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _i: &'a str,
            _v: i64,
            _e: bool,
            _p: bool,
        ) -> LawCorpusFuture<'a, ()> {
            ok!(())
        }
        fn source_document<'a>(
            &'a mut self,
            _d: &'a str,
        ) -> LawCorpusFuture<'a, Option<LawDocumentRow>> {
            ok!(self.document.clone())
        }
        fn clean_source_link<'a>(
            &'a mut self,
            _l: Option<&'a str>,
            _c: &'a str,
            _s: &'a str,
        ) -> LawCorpusFuture<'a, bool> {
            ok!(self.clean)
        }
        fn corpus_source_guard<'a>(
            &'a mut self,
            _d: &'a str,
            _i: &'a str,
            _c: &'a str,
            _s: &'a str,
        ) -> LawCorpusFuture<'a, ()> {
            ok!(())
        }
        fn inspection_result<'a>(
            &'a mut self,
            _i: &'a str,
            _d: &'a str,
        ) -> LawCorpusFuture<'a, Option<String>> {
            ok!(self.inspection.clone())
        }
        fn register_source<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _k: &'a str,
            _i: &'a str,
            _t: &'a str,
            url: &'a str,
            _n: i64,
        ) -> LawCorpusFuture<'a, ()> {
            self.registered_url = Some(url.to_owned());
            ok!(())
        }
        fn registered_source<'a>(
            &'a mut self,
            _s: &'a str,
            _i: &'a str,
            _c: &'a str,
        ) -> LawCorpusFuture<'a, bool> {
            ok!(self.registered)
        }
        fn pending_check<'a>(
            &'a mut self,
            _c: &'a str,
            _s: &'a str,
            _co: &'a str,
            _s2: &'a str,
        ) -> LawCorpusFuture<'a, bool> {
            ok!(self.pending)
        }
        fn law_source_guard<'a>(
            &'a mut self,
            _s: &'a str,
            _c: &'a str,
            _i: &'a str,
        ) -> LawCorpusFuture<'a, ()> {
            ok!(())
        }
        #[allow(clippy::too_many_arguments)]
        fn import_revision<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _k: &'a str,
            _i: &'a str,
            _s: &'a str,
            _d: &'a str,
            _c: &'a str,
            _l: &'a str,
            _p: &'a str,
            _f: &'a str,
            _u: Option<&'a str>,
            _m: &'a str,
            _in: Option<&'a str>,
            _n: i64,
        ) -> LawCorpusFuture<'a, ()> {
            ok!(())
        }
        #[allow(clippy::too_many_arguments)]
        fn insert_chunk<'a>(
            &'a mut self,
            _id: &'a str,
            _c: &'a str,
            _i: &'a str,
            _d: &'a str,
            _cs: &'a str,
            _r: Option<&'a str>,
            _rv: Option<&'a str>,
            chunk: &'a LawChunk,
            _t: &'a str,
        ) -> LawCorpusFuture<'a, ()> {
            self.chunks.push((chunk.text.clone(), chunk.page_mapping));
            ok!(())
        }
        fn source_check_guard<'a>(
            &'a mut self,
            _c: &'a str,
            _s: &'a str,
        ) -> LawCorpusFuture<'a, ()> {
            ok!(())
        }
        fn bind_source_check<'a>(
            &'a mut self,
            _k: &'a str,
            _c: &'a str,
        ) -> LawCorpusFuture<'a, ()> {
            ok!(())
        }
        fn import_document_text<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _k: &'a str,
            _i: &'a str,
            _d: &'a str,
            _c: &'a str,
            _m: &'a str,
            _in: Option<&'a str>,
            _n: i64,
        ) -> LawCorpusFuture<'a, ()> {
            ok!(())
        }
        fn approved_revision<'a>(
            &'a mut self,
            _r: &'a str,
            _i: &'a str,
            _c: &'a str,
        ) -> LawCorpusFuture<'a, bool> {
            ok!(self.approved)
        }
        fn law_revision_guard<'a>(
            &'a mut self,
            _r: &'a str,
            _i: &'a str,
        ) -> LawCorpusFuture<'a, ()> {
            ok!(())
        }
        fn propose_applicability<'a>(
            &'a mut self,
            _a2: &'a LegalAuxiliaryActor,
            _k: &'a str,
            _i: &'a str,
            _r: &'a str,
            _a: bool,
            _b: &'a str,
            _n: i64,
        ) -> LawCorpusFuture<'a, ()> {
            ok!(())
        }
        fn applicability_row<'a>(
            &'a mut self,
            _a: &'a str,
            _i: &'a str,
            _c: &'a str,
        ) -> LawCorpusFuture<'a, Option<LawApplicabilityRow>> {
            ok!(self.applicability.clone())
        }
        fn applicability_guard<'a>(
            &'a mut self,
            _a: &'a str,
            _v: i64,
            _u: &'a str,
            _c: &'a str,
        ) -> LawCorpusFuture<'a, ()> {
            ok!(())
        }
        fn approve_applicability<'a>(
            &'a mut self,
            _a: &'a str,
            _v: i64,
            _u: &'a str,
            _n: i64,
        ) -> LawCorpusFuture<'a, ()> {
            ok!(())
        }
        fn review_row<'a>(
            &'a mut self,
            _l: bool,
            _r: &'a str,
            _i: &'a str,
            _c: &'a str,
        ) -> LawCorpusFuture<'a, Option<LawReviewRow>> {
            ok!(self.review.clone())
        }
        #[allow(clippy::too_many_arguments)]
        fn review_guard<'a>(
            &'a mut self,
            _l: bool,
            _r: bool,
            _id: &'a str,
            _v: i64,
            _s: &'a str,
            _u: Option<&'a str>,
            _c: &'a str,
        ) -> LawCorpusFuture<'a, ()> {
            ok!(())
        }
        #[allow(clippy::too_many_arguments)]
        fn decide_review<'a>(
            &'a mut self,
            _l: bool,
            state: &'a str,
            _u: &'a str,
            _n: i64,
            _r: &'a str,
            _id: &'a str,
            _v: i64,
            _e: &'a str,
        ) -> LawCorpusFuture<'a, ()> {
            self.decided = Some(state.to_owned());
            ok!(())
        }
        fn review_source_check<'a>(&'a mut self, _r: &'a str) -> LawCorpusFuture<'a, ()> {
            ok!(())
        }
        #[allow(clippy::too_many_arguments)]
        fn commit<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _k: &'a CommandKey,
            _h: &'a str,
            operation: &'a str,
            aggregate: &'a str,
            _v: i64,
            _e: i64,
            _ev: &'a str,
            _n: &'a str,
            result: Value,
            _now: i64,
        ) -> LawCorpusFuture<'a, Value> {
            self.commit_operation = Some(operation.to_owned());
            self.commit_aggregate = Some(aggregate.to_owned());
            self.committed = Some(result.clone());
            ok!(result)
        }
    }

    fn run(
        fake: &mut Fake,
        actor: &LegalAuxiliaryActor,
        raw: Value,
    ) -> Result<Value, BusinessError> {
        let key = CommandKey::new("command-key-one").unwrap();
        let mut ids = Ids(VecDeque::from(["event-one", "chunk-one", "chunk-two"]));
        let result = futures_block_on(execute_lawcorpus_command(
            fake,
            actor,
            &key,
            "hash",
            &raw,
            &mut ids,
            1_767_225_600_000,
        ));
        match result {
            Ok(value) => Ok(value),
            Err(PgTransactionError::Business(error)) => Err(error),
            Err(PgTransactionError::Persistence(error)) => {
                panic!("unexpected persistence error: {error:?}")
            }
        }
    }

    fn futures_block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::sync::Arc;
        use std::task::{Context, Poll, Wake};
        struct Nop;
        impl Wake for Nop {
            fn wake(self: Arc<Self>) {}
        }
        let waker = Arc::new(Nop).into();
        let mut cx = Context::from_waker(&waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn register_commits_canonical_url() {
        let mut fake = Fake {
            item: Some(rule_item()),
            ..Fake::default()
        };
        let raw = json!({
            "action":"law.source.register","id":"item-one","expectedVersion":2,
            "reason":"Official gazette source","sourceUrl":"https://www.moi.go.th/law",
            "title":"Gazette law text"
        });
        let out = run(&mut fake, &actor(&["legal.manage"]), raw).unwrap();
        assert_eq!(
            fake.registered_url.as_deref(),
            Some("https://www.moi.go.th/law")
        );
        assert_eq!(out["state"], "pending");
        assert_eq!(out["evidenceId"], "command-key-one");
    }

    #[test]
    fn register_rejects_non_official_url_and_branch_scope() {
        let mut fake = Fake {
            item: Some(rule_item()),
            ..Fake::default()
        };
        let raw = json!({
            "action":"law.source.register","id":"item-one","expectedVersion":2,
            "reason":"Official gazette source","sourceUrl":"https://example.com/law",
            "title":"Gazette law text"
        });
        let error = run(&mut fake, &actor(&["legal.manage"]), raw).unwrap_err();
        assert_eq!(error.code, "LEGAL_SOURCE_URL");
        let raw = json!({
            "action":"law.source.register","id":"item-one","expectedVersion":2,
            "reason":"Official gazette source","sourceUrl":"https://www.moi.go.th/law",
            "title":"Gazette law text"
        });
        let error = run(&mut fake, &actor_scoped(&["legal.manage"], true), raw).unwrap_err();
        assert_eq!(error.code, "LEGAL_COMPANY_SCOPE");
    }

    #[test]
    fn revision_import_drops_page_mapping_for_docx() {
        let mut document = source_document();
        document.media_type =
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document".into();
        let mut fake = Fake {
            item: Some(rule_item()),
            document: Some(document),
            clean: true,
            registered: true,
            ..Fake::default()
        };
        let raw = json!({
            "action":"law.revision.import","id":"item-one","expectedVersion":2,
            "reason":"Import reviewed law text","documentId":"document-one",
            "extractionMethod":"manual","sourceId":"source-one",
            "revisionLabel":"2026 revision","publishedOn":"2026-01-01",
            "effectiveFrom":"2026-02-01",
            "chunks":[{"page":1,"pageMapping":true,"section":"One","text":"First chunk"}]
        });
        run(&mut fake, &actor(&["legal.edit"]), raw).unwrap();
        assert_eq!(fake.chunks, vec![("First chunk".to_owned(), false)]);
    }

    #[test]
    fn applicability_approve_requires_independent_reviewer() {
        let mut fake = Fake {
            item: Some(rule_item()),
            applicability: Some(LawApplicabilityRow {
                id: "applicability-one".into(),
                version: 1,
                state: "pending".into(),
                created_by: "user-one".into(),
            }),
            ..Fake::default()
        };
        let raw = json!({
            "action":"law.applicability.approve","id":"item-one","expectedVersion":2,
            "reason":"Applicability verified","applicabilityId":"applicability-one",
            "applicabilityVersion":1
        });
        let error = run(&mut fake, &actor(&["legal.approve"]), raw).unwrap_err();
        assert_eq!(error.code, "LEGAL_INDEPENDENT_REVIEW");
    }

    #[test]
    fn retire_decides_without_verification_literals() {
        let mut fake = Fake {
            item: Some(rule_item()),
            review: Some(LawReviewRow {
                id: "revision-one".into(),
                version: 3,
                state: "approved".into(),
                created_by: "user-one".into(),
                document_id: "document-one".into(),
                document_checksum: "sum-one".into(),
            }),
            ..Fake::default()
        };
        let raw = json!({
            "action":"law.revision.retire","id":"item-one","expectedVersion":2,
            "reason":"Superseded by newer law","revisionId":"revision-one","revisionVersion":3
        });
        let out = run(&mut fake, &actor(&["legal.approve"]), raw).unwrap();
        assert_eq!(fake.decided.as_deref(), Some("retired"));
        assert_eq!(out["state"], "retired");
        assert_eq!(out["evidenceId"], "revision-one");
    }

    #[test]
    fn replay_returns_prior_before_version_check() {
        let mut fake = Fake {
            item: Some(rule_item()),
            replay: Some(
                json!({"id":"item-one","evidenceId":"prior","version":9,"state":"pending"}),
            ),
            ..Fake::default()
        };
        let raw = json!({
            "action":"law.source.register","id":"item-one","expectedVersion":99,
            "reason":"Official gazette source","sourceUrl":"https://www.moi.go.th/law",
            "title":"Gazette law text"
        });
        let out = run(&mut fake, &actor(&["legal.manage"]), raw).unwrap();
        assert_eq!(out["evidenceId"], "prior");
        assert!(fake.committed.is_none());
    }

    #[test]
    fn replay_receives_caller_actor_and_receipt_identity() {
        let raw = json!({
            "action":"law.source.register","id":"item-one","expectedVersion":2,
            "reason":"Official gazette source","sourceUrl":"https://www.moi.go.th/law",
            "title":"Gazette law text"
        });
        let mut fake = Fake {
            item: Some(rule_item()),
            replay: Some(
                json!({"id":"item-one","evidenceId":"prior","version":3,"state":"pending"}),
            ),
            ..Fake::default()
        };
        let home = actor(&["legal.manage"]);
        run(&mut fake, &home, raw.clone()).unwrap();
        assert_eq!(fake.replay_actor.as_ref(), Some(&home));
        assert_eq!(fake.replay_operation.as_deref(), Some("law.source.register"));
        assert_eq!(fake.replay_aggregate.as_deref(), Some("item-one"));
        let mut foreign = actor(&["legal.manage"]);
        foreign.user_id = UserId::new("user-two").unwrap();
        foreign.assignment_id = AssignmentId::new("assignment-two").unwrap();
        foreign.company_id = CompanyId::new("company-two").unwrap();
        run(&mut fake, &foreign, raw.clone()).unwrap();
        assert_eq!(fake.replay_actor.as_ref(), Some(&foreign));
        let mut fresh = Fake {
            item: Some(rule_item()),
            ..Fake::default()
        };
        run(&mut fresh, &home, raw).unwrap();
        assert_eq!(fresh.replay_operation, fresh.commit_operation);
        assert_eq!(fresh.replay_aggregate, fresh.commit_aggregate);
        assert_eq!(fresh.commit_operation.as_deref(), Some("law.source.register"));
        assert_eq!(fresh.commit_aggregate.as_deref(), Some("item-one"));
    }
}
