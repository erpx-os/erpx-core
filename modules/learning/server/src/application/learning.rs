//! Learning use cases.
//!
//! Ports supply the owning serializable transaction, current course/People/IAM
//! facts, replay and committed readback. This layer never opens a transaction,
//! reads HTTP or writes another owner's rows. Purchase admission is fused
//! into the root reads and the POST commands here: each use case probes the
//! repository purchase port on the same unit and gates before replay, row
//! work or commit, mirroring the retained TS preflight/bridge checks.
use crate::domain::eligibility_facts::{BenefitContinuation, learning_benefit_continuation};
use crate::domain::learning::{
    AssignmentQueueCursor, AssignmentQueueQuery, AssignmentChange, AssignmentChangePlan,
    AssignmentCreatePlan, AssignmentRequest, AssignmentRow,
    CertificateRevocation, CertificateRevokePlan, CertificateRow, CourseChange, CourseChangePlan,
    CourseCreatePlan, CourseRequest, CourseRow, EventRow, HandoffRow, LearningActor,
    LearningEvidenceRequest, LearningReceipt, MAX_ASSIGNMENT_ROWS, MAX_COURSE_ROWS, MAX_EVENT_ROWS,
    MAX_PEOPLE_ROWS, PersonRow, PlacementRow, PreparedLearningEvidence, ReceiptSnapshot,
    assignment_change_identity, assignment_change_plan, assignment_create_id,
    assignment_create_identity, assignment_create_plan, assignment_evidence_request,
    assignment_not_found, certificate_not_found, certificate_revoke_plan, course_change_identity,
    course_change_plan, course_create_id, course_create_identity, course_create_plan,
    course_not_found, evidence_port_required, idempotency_conflict, learner_ineligible,
    package_required, readback_invalid, revocation_identity, source_changed, source_invalid,
    state_changed,
};
use crate::domain::purchase_controls::{
    LearningPurchaseControls, LearningPurchaseHistory, LearningPurchasePurpose,
    LearningPurchaseWire, require_learning_purchase,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, RecordId};
use serde_json::Value;
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;

pub type LearningFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// Current Files/Records business-evidence port bound to the same serializable
/// owner unit. The exact Files binding implementation is assembled by
/// composition; this layer only states the Learning target/policy context.
pub trait LearningEvidencePort: Send {
    fn prepare<'a>(
        &'a mut self,
        connection: &'a mut sqlx::PgConnection,
        request: LearningEvidenceRequest,
    ) -> LearningFuture<'a, Option<PreparedLearningEvidence>, BusinessError>;

    fn require_current<'a>(
        &'a mut self,
        connection: &'a mut sqlx::PgConnection,
        prepared: &'a PreparedLearningEvidence,
    ) -> LearningFuture<'a, (), BusinessError>;
}

fn valid_hash(hash: &str) -> bool {
    hash.chars().count() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn receipt_value(
    actor: &LearningActor,
    id: &str,
    operation: &str,
    request_hash: &str,
    receipt: Option<ReceiptSnapshot>,
) -> Result<Option<Value>, BusinessError> {
    let Some(receipt) = receipt else {
        return Ok(None);
    };
    if receipt.request_hash != request_hash
        || receipt.operation != operation
        || receipt.actor_id != actor.user_id.as_str()
        || receipt.record_id != id
    {
        return Err(idempotency_conflict());
    }
    let authority: Value =
        serde_json::from_str(&receipt.authority_json).map_err(|_| readback_invalid())?;
    if authority["companyId"].as_str() != Some(actor.company_id.as_str())
        || authority["assignmentId"].as_str() != Some(actor.assignment_id.as_str())
    {
        return Err(idempotency_conflict());
    }
    let parsed: LearningReceipt =
        serde_json::from_str(&receipt.result_json).map_err(|_| readback_invalid())?;
    if parsed.id != id
        || parsed.version < 1
        || !matches!(
            parsed.status.as_str(),
            "draft"
                | "published"
                | "rejected"
                | "retired"
                | "assigned"
                | "in_progress"
                | "completed"
                | "waived"
                | "cancelled"
                | "revoked"
        )
    {
        return Err(readback_invalid());
    }
    Ok(Some(parsed.to_wire()))
}

fn validate_courses(
    actor: &LearningActor,
    rows: Vec<CourseRow>,
) -> Result<Vec<CourseRow>, BusinessError> {
    if rows.len() > MAX_COURSE_ROWS {
        return Err(source_invalid());
    }
    let mut seen = BTreeSet::new();
    for row in &rows {
        row.validate_source()?;
        if row.company_id != actor.company_id.as_str() || !seen.insert(row.id.clone()) {
            return Err(source_invalid());
        }
    }
    Ok(rows)
}

fn validate_assignments(
    actor: &LearningActor,
    rows: Vec<AssignmentRow>,
    personal: bool,
) -> Result<Vec<AssignmentRow>, BusinessError> {
    if rows.len() > MAX_ASSIGNMENT_ROWS {
        return Err(source_invalid());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        row.validate_source()?;
        if !actor.in_scope(
            &row.company_id,
            Some(&row.branch_id),
            row.department_id.as_deref(),
        ) {
            continue;
        }
        if personal && row.learner_id != actor.user_id.as_str() {
            continue;
        }
        if !seen.insert(row.id.clone()) {
            return Err(source_invalid());
        }
        out.push(row);
    }
    Ok(out)
}

fn queue_matches(row: &AssignmentRow, query: &AssignmentQueueQuery) -> bool {
    if let Some(status) = &query.status {
        if row.status != *status {
            return false;
        }
    }
    let term = query
        .search
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_lowercase();
    term.is_empty()
        || row.course_title.to_lowercase().contains(&term)
        || row
            .learner_name
            .as_deref()
            .unwrap_or("")
            .to_lowercase()
            .contains(&term)
}

fn queue_after(row: &AssignmentRow, cursor: Option<&AssignmentQueueCursor>) -> bool {
    match cursor {
        None => true,
        Some(cursor) => {
            row.updated_at < cursor.updated_at
                || (row.updated_at == cursor.updated_at && row.id > cursor.id)
        }
    }
}

fn validate_people(
    actor: &LearningActor,
    rows: Vec<PersonRow>,
) -> Result<Vec<PersonRow>, BusinessError> {
    if rows.len() > MAX_PEOPLE_ROWS {
        return Err(source_invalid());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        row.validate_source()?;
        if !actor.in_scope(
            actor.company_id.as_str(),
            row.branch_id.as_deref(),
            row.department_id.as_deref(),
        ) || !seen.insert(row.id.clone())
        {
            continue;
        }
        out.push(row);
    }
    Ok(out)
}

fn validate_events(
    actor: &LearningActor,
    assignment: &AssignmentRow,
    rows: Vec<EventRow>,
) -> Result<Vec<EventRow>, BusinessError> {
    if rows.len() > MAX_EVENT_ROWS {
        return Err(source_invalid());
    }
    let mut previous = 0;
    for row in &rows {
        row.validate_source()?;
        if row.assignment_id != assignment.id
            || row.version <= previous
            || row.version > assignment.version
        {
            return Err(source_invalid());
        }
        previous = row.version;
    }
    if actor.user_id.as_str().is_empty() {
        return Err(source_invalid());
    }
    Ok(rows)
}

fn validate_certificate_read(
    assignment: &AssignmentRow,
    handoff: &Option<HandoffRow>,
    certificate: &Option<CertificateRow>,
) -> Result<(), BusinessError> {
    if let Some(handoff) = handoff {
        handoff.validate_source()?;
        if handoff.assignment_id != assignment.id
            || handoff.company_id != assignment.company_id
            || handoff.source_assignment_version > assignment.version
        {
            return Err(source_invalid());
        }
    }
    if let Some(certificate) = certificate {
        certificate.validate_source()?;
        if certificate.assignment_id != assignment.id
            || certificate.company_id != assignment.company_id
            || certificate.source_assignment_version > assignment.version
        {
            return Err(source_invalid());
        }
        if handoff
            .as_ref()
            .is_none_or(|row| row.id != certificate.handoff_id)
        {
            return Err(source_invalid());
        }
    }
    Ok(())
}

struct WorkspaceRows {
    courses: Vec<CourseRow>,
    assignments: Vec<AssignmentRow>,
    people: Vec<PersonRow>,
}

fn course_json(actor: &LearningActor, course: &CourseRow, assignments: &[AssignmentRow]) -> Value {
    let learner = assignments
        .iter()
        .any(|row| row.learner_id == actor.user_id.as_str() && row.course_id == course.id);
    let can_read = actor.can_read_documents()
        || (learner && matches!(course.status.as_str(), "published" | "retired"));
    let mut value = course.to_json();
    if let Some(object) = value.as_object_mut() {
        object.insert("can_read_documents".to_owned(), Value::Bool(can_read));
        object.insert(
            "can_manage_documents".to_owned(),
            Value::Bool(actor.can_manage_documents()),
        );
    }
    value
}

fn workspace_json(actor: &LearningActor, rows: WorkspaceRows) -> Value {
    workspace_json_checked(
        actor,
        &rows.courses,
        &rows.assignments,
        &rows.people,
        &rows.assignments,
    )
}

fn workspace_json_checked(
    actor: &LearningActor,
    courses: &[CourseRow],
    assignments: &[AssignmentRow],
    people: &[PersonRow],
    check: &[AssignmentRow],
) -> Value {
    Value::Object(
        [
            (
                "courses".to_owned(),
                Value::Array(
                    courses
                        .iter()
                        .map(|course| course_json(actor, course, check))
                        .collect(),
                ),
            ),
            (
                "assignments".to_owned(),
                Value::Array(
                    assignments
                        .iter()
                        .map(AssignmentRow::to_json)
                        .collect(),
                ),
            ),
            (
                "people".to_owned(),
                Value::Array(people.iter().map(PersonRow::to_json).collect()),
            ),
            ("canWrite".to_owned(), Value::Bool(actor.can_write())),
            ("canReview".to_owned(), Value::Bool(actor.can_review())),
            (
                "actorId".to_owned(),
                Value::String(actor.user_id.as_str().to_owned()),
            ),
        ]
        .into_iter()
        .collect(),
    )
}

/// Retained TS `requireLearningPurchasedRead` gate for the root reads: a
/// present control map without `learn.assignments` history refuses the read.
fn require_purchases(purchases: &Option<LearningPurchaseControls>) -> Result<(), BusinessError> {
    match purchases {
        Some(controls) if !controls.history("learn.assignments") => Err(package_required()),
        _ => Ok(()),
    }
}

const RESULT_FIELDS: [&str; 4] = [
    "attendance",
    "score_bps",
    "result_evidence",
    "completion_reason",
];

fn redact_assignment(value: &mut Value) {
    if let Some(object) = value.as_object_mut() {
        for field in RESULT_FIELDS {
            object.insert(field.to_owned(), Value::Null);
        }
    }
}

/// Byte port of the retained TS `redactAssignment` + workspace projection
/// (`nativeLearningProjectWorkspace`): `None` purchases pass through
/// untouched; otherwise courses/people hinge on their history flags, result
/// fields hinge on `learn.results` history, and the controls ride along
/// under `purchases`.
pub(crate) fn project_workspace(
    value: Value,
    purchases: Option<&LearningPurchaseControls>,
) -> Value {
    let Some(purchases) = purchases else {
        return value;
    };
    let mut value = value;
    if let Some(object) = value.as_object_mut() {
        if !purchases.history("learn.courses") {
            object.insert("courses".to_owned(), Value::Array(Vec::new()));
        }
        if !purchases.history("people.learner-reference") {
            object.insert("people".to_owned(), Value::Array(Vec::new()));
        }
        if !purchases.history("learn.results")
            && let Some(Value::Array(rows)) = object.get_mut("assignments")
        {
            for row in rows {
                redact_assignment(row);
            }
        }
        object.insert("purchases".to_owned(), purchases.to_value());
    }
    value
}

/// Byte port of the retained TS detail projection (`nativeLearningProjectDetail`):
/// the workspace projection plus detail assignment redaction, gated event
/// history and gated handoff/certificate. `benefitContinuation` is retained
/// untouched, exactly as TS passes the native value through.
pub(crate) fn project_detail(value: Value, purchases: Option<&LearningPurchaseControls>) -> Value {
    let mut value = project_workspace(value, purchases);
    let Some(purchases) = purchases else {
        return value;
    };
    if let Some(object) = value.as_object_mut() {
        if !purchases.history("learn.results") {
            object.insert("history".to_owned(), Value::Array(Vec::new()));
            if let Some(assignment) = object.get_mut("assignment") {
                redact_assignment(assignment);
            }
        }
        if !purchases.history("learn.certificates") {
            object.insert("handoff".to_owned(), Value::Null);
            object.insert("certificate".to_owned(), Value::Null);
        }
    }
    value
}

pub trait LearningCommandRepository {
    type Error: From<BusinessError>;

    fn digest<'a>(&'a mut self, value: &'a str) -> LearningFuture<'a, String, Self::Error>;
    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> LearningFuture<'a, Option<ReceiptSnapshot>, Self::Error>;
    fn course_for_update<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        id: &'a str,
    ) -> LearningFuture<'a, Option<CourseRow>, Self::Error>;
    fn course_source<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        id: &'a str,
    ) -> LearningFuture<'a, Option<CourseRow>, Self::Error>;
    fn placement<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        learner_id: &'a str,
    ) -> LearningFuture<'a, Option<PlacementRow>, Self::Error>;
    fn assignment_for_update<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        id: &'a str,
    ) -> LearningFuture<'a, Option<AssignmentRow>, Self::Error>;
    fn certificate_for_update<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        id: &'a str,
    ) -> LearningFuture<'a, Option<CertificateRow>, Self::Error>;
    fn prepare_evidence<'a>(
        &'a mut self,
        request: LearningEvidenceRequest,
    ) -> LearningFuture<'a, Option<PreparedLearningEvidence>, Self::Error>;
    fn require_evidence_current<'a>(
        &'a mut self,
        prepared: &'a PreparedLearningEvidence,
    ) -> LearningFuture<'a, (), Self::Error>;
    fn commit_course_create<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        key: &'a str,
        plan: &'a CourseCreatePlan,
        request_hash: &'a str,
    ) -> LearningFuture<'a, Value, Self::Error>;
    fn commit_course_change<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        key: &'a str,
        plan: &'a CourseChangePlan,
        request_hash: &'a str,
    ) -> LearningFuture<'a, Value, Self::Error>;
    fn commit_assignment_create<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        key: &'a str,
        plan: &'a AssignmentCreatePlan,
        request_hash: &'a str,
    ) -> LearningFuture<'a, Value, Self::Error>;
    fn commit_assignment_change<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        key: &'a str,
        plan: &'a AssignmentChangePlan,
        request_hash: &'a str,
    ) -> LearningFuture<'a, Value, Self::Error>;
    fn commit_certificate_revoke<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        key: &'a str,
        plan: &'a CertificateRevokePlan,
        request_hash: &'a str,
    ) -> LearningFuture<'a, Value, Self::Error>;

    /// Fused purchase admission for the POST commands, mirroring the
    /// retained TS bridge `learningPurchaseControls` probe: disabled mode
    /// is `None` (every command admits); any other mode revalidates the
    /// current `records.read` assignment and returns the five-capability
    /// controls on this same unit. Commands gate on the returned map
    /// before idempotency replay, exactly as the TS bridge gated before
    /// the native call. The default keeps repositories without a purchase
    /// port on the disabled pass-through; `PgLearning` overrides it.
    fn purchases<'a>(
        &'a mut self,
        _actor: &'a LearningActor,
        _now: i64,
    ) -> LearningFuture<'a, Option<LearningPurchaseControls>, Self::Error> {
        Box::pin(async { Ok(None) })
    }
}

pub trait LearningReadRepository {
    type Error: From<BusinessError>;

    fn courses<'a>(
        &'a mut self,
        actor: &'a LearningActor,
    ) -> LearningFuture<'a, Vec<CourseRow>, Self::Error>;
    fn course<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        id: &'a str,
    ) -> LearningFuture<'a, Option<CourseRow>, Self::Error>
    where
        Self: Send,
    {
        Box::pin(async move {
            Ok(self
                .courses(actor)
                .await?
                .into_iter()
                .find(|row| row.id == id))
        })
    }
    fn assignments<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        personal: bool,
    ) -> LearningFuture<'a, Vec<AssignmentRow>, Self::Error>;
    fn assignment_queue<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        personal: bool,
        query: &'a AssignmentQueueQuery,
    ) -> LearningFuture<'a, Vec<AssignmentRow>, Self::Error>
    where
        Self: Send,
    {
        Box::pin(async move {
            let rows = validate_assignments(
                actor,
                self.assignments(actor, personal).await?,
                personal,
            )?;
            let mut rows: Vec<AssignmentRow> = rows
                .into_iter()
                .filter(|row| queue_matches(row, query) && queue_after(row, query.cursor.as_ref()))
                .collect();
            rows.sort_by(|left, right| {
                right
                    .updated_at
                    .cmp(&left.updated_at)
                    .then_with(|| left.id.cmp(&right.id))
            });
            rows.truncate(query.limit.saturating_add(1));
            Ok(rows)
        })
    }
    fn people<'a>(
        &'a mut self,
        actor: &'a LearningActor,
    ) -> LearningFuture<'a, Vec<PersonRow>, Self::Error>;
    fn assignment<'a>(
        &'a mut self,
        actor: &'a LearningActor,
        id: &'a str,
    ) -> LearningFuture<'a, Option<AssignmentRow>, Self::Error>;
    fn events<'a>(&'a mut self, id: &'a str) -> LearningFuture<'a, Vec<EventRow>, Self::Error>;
    fn handoff<'a>(
        &'a mut self,
        id: &'a str,
    ) -> LearningFuture<'a, Option<HandoffRow>, Self::Error>;
    fn certificate<'a>(
        &'a mut self,
        id: &'a str,
    ) -> LearningFuture<'a, Option<CertificateRow>, Self::Error>;

    /// Fused purchase preflight for the root reads, mirroring the retained
    /// TS `purchasePreflight`: disabled mode is `None` (the whole
    /// `purchases` projection is omitted and nothing is redacted); any
    /// other mode revalidates the current `records.read` assignment and
    /// returns the five-capability controls on this same unit. The default
    /// keeps repositories without a purchase port on the disabled
    /// pass-through; `PgLearning` overrides it.
    fn purchases<'a>(
        &'a mut self,
        _actor: &'a LearningActor,
        _now: i64,
    ) -> LearningFuture<'a, Option<LearningPurchaseControls>, Self::Error> {
        Box::pin(async { Ok(None) })
    }
}

pub async fn create_course<R: LearningCommandRepository>(
    repository: &mut R,
    actor: &LearningActor,
    key: &CommandKey,
    input: &CourseRequest,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_write(now)?;
    // Retained TS bridge: `learn.courses` newWork, before body validation
    // and before the native call (hence before replay here).
    let purchases = repository.purchases(actor, now).await?;
    require_learning_purchase(
        &purchases,
        "learn.courses",
        LearningPurchasePurpose::NewWork,
    )?;
    let input = input.validate()?;
    let id = course_create_id(key.as_str())?;
    let identity = course_create_identity(actor, key.as_str(), &id, &input);
    let hash = repository.digest(&identity).await?;
    if !valid_hash(&hash) {
        return Err(readback_invalid().into());
    }
    if let Some(prior) = receipt_value(
        actor,
        &id,
        crate::domain::learning::COURSE_OPERATION,
        &hash,
        repository.receipt(key.as_str()).await?,
    )? {
        return Ok(prior);
    }
    let plan = course_create_plan(actor, key.as_str(), &input, now)?;
    repository
        .commit_course_create(actor, key.as_str(), &plan, &hash)
        .await
}

pub async fn change_course<R: LearningCommandRepository>(
    repository: &mut R,
    actor: &LearningActor,
    key: &CommandKey,
    id: &str,
    input: &CourseChange,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_write(now)?;
    actor.require_review(now)?;
    // Retained TS bridge: publish is newWork, reject/retire settleExisting.
    let purchases = repository.purchases(actor, now).await?;
    require_learning_purchase(
        &purchases,
        "learn.courses",
        if input.action == crate::domain::learning::CourseAction::Publish {
            LearningPurchasePurpose::NewWork
        } else {
            LearningPurchasePurpose::SettleExisting
        },
    )?;
    let input = input.validate()?;
    if RecordId::new(id.to_owned()).is_err() {
        return Err(course_not_found().into());
    }
    let identity = course_change_identity(actor, key.as_str(), id, &input);
    let operation = input.action.operation();
    let hash = repository.digest(&identity).await?;
    if !valid_hash(&hash) {
        return Err(readback_invalid().into());
    }
    if let Some(prior) = receipt_value(
        actor,
        id,
        &operation,
        &hash,
        repository.receipt(key.as_str()).await?,
    )? {
        return Ok(prior);
    }
    let row = repository
        .course_for_update(actor, id)
        .await?
        .ok_or_else(course_not_found)?;
    let plan = course_change_plan(actor, &row, &input, key.as_str(), now)?;
    repository
        .commit_course_change(actor, key.as_str(), &plan, &hash)
        .await
}

pub async fn create_assignment<R: LearningCommandRepository>(
    repository: &mut R,
    actor: &LearningActor,
    key: &CommandKey,
    input: &AssignmentRequest,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_write(now)?;
    actor.require_review(now)?;
    // Retained TS bridge, in order: assignments, courses and the learner
    // reference must each grant newWork before any body validation/replay.
    let purchases = repository.purchases(actor, now).await?;
    require_learning_purchase(
        &purchases,
        "learn.assignments",
        LearningPurchasePurpose::NewWork,
    )?;
    require_learning_purchase(
        &purchases,
        "learn.courses",
        LearningPurchasePurpose::NewWork,
    )?;
    require_learning_purchase(
        &purchases,
        "people.learner-reference",
        LearningPurchasePurpose::NewWork,
    )?;
    let input = input.validate()?;
    let id = assignment_create_id(key.as_str())?;
    let identity = assignment_create_identity(actor, key.as_str(), &id, &input);
    let hash = repository.digest(&identity).await?;
    if !valid_hash(&hash) {
        return Err(readback_invalid().into());
    }
    if let Some(prior) = receipt_value(
        actor,
        &id,
        "learning.assignment.create",
        &hash,
        repository.receipt(key.as_str()).await?,
    )? {
        return Ok(prior);
    }
    let course = repository
        .course_source(actor, &input.course_id)
        .await?
        .ok_or_else(source_changed)?;
    let placement = repository
        .placement(actor, &input.learner_id)
        .await?
        .ok_or_else(learner_ineligible)?;
    if !placement.eligible {
        return Err(learner_ineligible().into());
    }
    let plan = assignment_create_plan(actor, key.as_str(), &input, &course, &placement, now)?;
    repository
        .commit_assignment_create(actor, key.as_str(), &plan, &hash)
        .await
}

pub async fn change_assignment<R: LearningCommandRepository>(
    repository: &mut R,
    actor: &LearningActor,
    key: &CommandKey,
    id: &str,
    input: &AssignmentChange,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_write(now)?;
    let input = input.validate()?;
    if RecordId::new(id.to_owned()).is_err() {
        return Err(assignment_not_found().into());
    }
    let identity = assignment_change_identity(actor, key.as_str(), id, &input);
    let operation = input.action.operation();
    let hash = repository.digest(&identity).await?;
    if !valid_hash(&hash) {
        return Err(readback_invalid().into());
    }
    if input.action.is_reviewer_action() {
        actor.require_review(now)?;
    }
    // Retained TS bridge admission, before replay: assignments
    // settleExisting always; complete/waive also results settleExisting,
    // and certificates settleExisting when the assignment requires a
    // certificate (`required_for`). The TS bridge read the detail for
    // `requiredFor`; here the locked row loaded below carries it, so the
    // row load moves ahead of replay/evidence on this path.
    let purchases = repository.purchases(actor, now).await?;
    require_learning_purchase(
        &purchases,
        "learn.assignments",
        LearningPurchasePurpose::SettleExisting,
    )?;
    if input.action.is_result() {
        require_learning_purchase(
            &purchases,
            "learn.results",
            LearningPurchasePurpose::SettleExisting,
        )?;
    }
    let row = repository
        .assignment_for_update(actor, id)
        .await?
        .ok_or_else(assignment_not_found)?;
    if input.action.is_result() && row.required_for.is_some() {
        require_learning_purchase(
            &purchases,
            "learn.certificates",
            LearningPurchasePurpose::SettleExisting,
        )?;
    }
    if let Some(prior) = receipt_value(
        actor,
        id,
        &operation,
        &hash,
        repository.receipt(key.as_str()).await?,
    )? {
        return Ok(prior);
    }
    let evidence_request = assignment_evidence_request(id, &input, key.as_str())?;
    let evidence = match evidence_request {
        Some(request) => Some(
            repository
                .prepare_evidence(request)
                .await?
                .ok_or_else(evidence_port_required)?,
        ),
        None => None,
    };
    if !input.action.allowed_from(&row.status) {
        return Err(state_changed().into());
    }
    if matches!(
        input.action,
        crate::domain::learning::AssignmentAction::Start
            | crate::domain::learning::AssignmentAction::Complete
    ) && (row.learner_id != actor.user_id.as_str() || !row.learner_eligible)
    {
        return Err(crate::domain::learning::learner_required().into());
    }
    let plan = assignment_change_plan(actor, &row, &input, evidence, key.as_str(), now)?;
    let result = repository
        .commit_assignment_change(actor, key.as_str(), &plan, &hash)
        .await?;
    if let Some(prepared) = &plan.evidence {
        repository.require_evidence_current(prepared).await?;
    }
    Ok(result)
}

pub async fn revoke_certificate<R: LearningCommandRepository>(
    repository: &mut R,
    actor: &LearningActor,
    key: &CommandKey,
    id: &str,
    input: &CertificateRevocation,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_write(now)?;
    actor.require_review(now)?;
    // Retained TS bridge: `learn.certificates` settleExisting.
    let purchases = repository.purchases(actor, now).await?;
    require_learning_purchase(
        &purchases,
        "learn.certificates",
        LearningPurchasePurpose::SettleExisting,
    )?;
    let input = input.validate()?;
    if RecordId::new(id.to_owned()).is_err() {
        return Err(certificate_not_found().into());
    }
    let identity = revocation_identity(actor, key.as_str(), id, &input);
    let hash = repository.digest(&identity).await?;
    if !valid_hash(&hash) {
        return Err(readback_invalid().into());
    }
    if let Some(prior) = receipt_value(
        actor,
        id,
        "learning.certificate.revoke",
        &hash,
        repository.receipt(key.as_str()).await?,
    )? {
        return Ok(prior);
    }
    let row = repository
        .certificate_for_update(actor, id)
        .await?
        .ok_or_else(certificate_not_found)?;
    let plan = certificate_revoke_plan(actor, &row, &input, key.as_str(), now)?;
    repository
        .commit_certificate_revoke(actor, key.as_str(), &plan, &hash)
        .await
}

async fn load_workspace<R: LearningReadRepository>(
    repository: &mut R,
    actor: &LearningActor,
    personal: bool,
    now: i64,
) -> Result<WorkspaceRows, R::Error> {
    actor.require_read(now)?;
    let courses = validate_courses(actor, repository.courses(actor).await?)?;
    let assignments = validate_assignments(
        actor,
        repository.assignments(actor, personal).await?,
        personal,
    )?;
    let people = if actor.can_review() {
        validate_people(actor, repository.people(actor).await?)?
    } else {
        Vec::new()
    };
    Ok(WorkspaceRows {
        courses,
        assignments,
        people,
    })
}

/// Unprojected workspace value for owner projections whose admission the
/// caller already decided (the work read). Root reads use
/// [`learning_workspace`], which fuses purchase preflight + projection.
pub(crate) async fn workspace_value<R: LearningReadRepository>(
    repository: &mut R,
    actor: &LearningActor,
    personal: bool,
    now: i64,
) -> Result<Value, R::Error> {
    Ok(workspace_json(
        actor,
        load_workspace(repository, actor, personal, now).await?,
    ))
}

pub async fn learning_workspace<R: LearningReadRepository>(
    repository: &mut R,
    actor: &LearningActor,
    personal: bool,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_read(now)?;
    let purchases = repository.purchases(actor, now).await?;
    require_purchases(&purchases)?;
    let value = workspace_value(repository, actor, personal, now).await?;
    Ok(project_workspace(value, purchases.as_ref()))
}

pub async fn learning_assignment_queue<R: LearningReadRepository + Send>(
    repository: &mut R,
    actor: &LearningActor,
    personal: bool,
    query: &AssignmentQueueQuery,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_read(now)?;
    query.validate()?;
    let purchases = repository.purchases(actor, now).await?;
    require_purchases(&purchases)?;
    let courses = validate_courses(actor, repository.courses(actor).await?)?;
    let fetched = repository.assignment_queue(actor, personal, query).await?;
    let has_more = fetched.len() > query.limit;
    let mut assignments = validate_assignments(actor, fetched, personal)?;
    assignments.truncate(query.limit);
    let check = validate_assignments(actor, repository.assignments(actor, true).await?, true)?;
    let people = if actor.can_review() {
        validate_people(actor, repository.people(actor).await?)?
    } else {
        Vec::new()
    };
    let next = if has_more {
        assignments.last().map(|row| AssignmentQueueCursor {
            updated_at: row.updated_at,
            id: row.id.clone(),
        })
    } else {
        None
    };
    let mut value = workspace_json_checked(actor, &courses, &assignments, &people, &check);
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "assignmentQueue".to_owned(),
            serde_json::json!({
                "next": next.map(|cursor| serde_json::json!({
                    "updated_at": cursor.updated_at,
                    "id": cursor.id,
                })),
            }),
        );
    }
    Ok(project_workspace(value, purchases.as_ref()))
}

pub async fn learning_course<R: LearningReadRepository + Send>(
    repository: &mut R,
    actor: &LearningActor,
    id: &str,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_read(now)?;
    let purchases = repository.purchases(actor, now).await?;
    require_purchases(&purchases)?;
    if purchases
        .as_ref()
        .is_some_and(|controls| !controls.history("learn.courses"))
    {
        return Err(course_not_found().into());
    }
    if RecordId::new(id.to_owned()).is_err() {
        return Err(course_not_found().into());
    }
    let row = repository
        .course(actor, id)
        .await?
        .filter(|row| row.id == id)
        .ok_or_else(course_not_found)?;
    row.validate_source()?;
    if row.company_id != actor.company_id.as_str() {
        return Err(course_not_found().into());
    }
    let assignments = validate_assignments(
        actor,
        repository.assignments(actor, true).await?,
        true,
    )?;
    Ok(course_json(actor, &row, &assignments))
}

pub async fn learning_detail<R: LearningReadRepository>(
    repository: &mut R,
    actor: &LearningActor,
    id: &str,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_read(now)?;
    let purchases = repository.purchases(actor, now).await?;
    require_purchases(&purchases)?;
    if RecordId::new(id.to_owned()).is_err() {
        return Err(assignment_not_found().into());
    }
    let assignment = repository
        .assignment(actor, id)
        .await?
        .filter(|row| row.id == id)
        .ok_or_else(assignment_not_found)?;
    assignment.validate_source()?;
    if !actor.in_scope(
        &assignment.company_id,
        Some(&assignment.branch_id),
        assignment.department_id.as_deref(),
    ) {
        return Err(assignment_not_found().into());
    }
    let rows = load_workspace(repository, actor, false, now).await?;
    let events = validate_events(actor, &assignment, repository.events(id).await?)?;
    let handoff = repository.handoff(id).await?;
    let certificate = repository.certificate(id).await?;
    validate_certificate_read(&assignment, &handoff, &certificate)?;
    let workspace = workspace_json(actor, rows);
    let mut object = workspace.as_object().cloned().ok_or_else(source_invalid)?;
    let self_record = assignment.learner_id == actor.user_id.as_str();
    object.insert(
        "canReadDocuments".to_owned(),
        Value::Bool(actor.can_read_documents() || self_record),
    );
    object.insert(
        "canManageDocuments".to_owned(),
        Value::Bool(
            actor.can_manage_documents()
                || (self_record
                    && matches!(assignment.status.as_str(), "in_progress" | "completed")),
        ),
    );
    object.insert("assignment".to_owned(), assignment.to_json());
    object.insert(
        "history".to_owned(),
        Value::Array(events.iter().map(EventRow::to_json).collect()),
    );
    object.insert(
        "handoff".to_owned(),
        handoff.as_ref().map_or(Value::Null, HandoffRow::to_json),
    );
    object.insert(
        "certificate".to_owned(),
        certificate
            .as_ref()
            .map_or(Value::Null, CertificateRow::to_json),
    );
    object.insert(
        "benefitContinuation".to_owned(),
        learning_benefit_continuation(&BenefitContinuation {
            user_id: actor.user_id.as_str(),
            company_id: actor.company_id.as_str(),
            modules: &actor.modules,
            permissions: &actor.permissions,
            certificate_history: None,
            assignment: &assignment,
            handoff: handoff.as_ref(),
            certificate: certificate.as_ref(),
        })
        .unwrap_or(Value::Null),
    );
    Ok(project_detail(Value::Object(object), purchases.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::purchase_controls::{LEARNING_CAPABILITIES, LearningPurchaseControl};
    use erpx_platform_shared_server::public::{
        AssignmentId, CommandKey, CompanyId, FailureKind, HoldingId, UserId,
    };
    use serde_json::json;
    use std::collections::BTreeMap;

    const NOW: i64 = 1_800_000_000_000;

    fn controls(history: &[(&str, bool)]) -> LearningPurchaseControls {
        let mut map = BTreeMap::new();
        for code in LEARNING_CAPABILITIES {
            let granted = history
                .iter()
                .any(|(capability, flag)| *capability == code && *flag);
            map.insert(
                code.to_owned(),
                LearningPurchaseControl {
                    new_work: granted,
                    settle_existing: granted,
                    history: granted,
                    revision: "rev-1".to_owned(),
                },
            );
        }
        map
    }

    fn all_history() -> LearningPurchaseControls {
        controls(
            &LEARNING_CAPABILITIES
                .iter()
                .map(|code| (*code, true))
                .collect::<Vec<_>>(),
        )
    }

    fn workspace() -> Value {
        json!({
            "courses": [{"id": "course-1"}],
            "assignments": [{
                "id": "assignment-1", "attendance": "attended", "score_bps": 9000,
                "result_evidence": "evidence", "completion_reason": "done",
            }],
            "people": [{"id": "person-1"}],
            "canWrite": true, "canReview": false, "actorId": "user-1",
        })
    }

    fn detail() -> Value {
        let mut value = workspace();
        let object = value.as_object_mut().unwrap();
        object.insert(
            "assignment".to_owned(),
            json!({
                "id": "assignment-1", "attendance": "attended", "score_bps": 9000,
                "result_evidence": "evidence", "completion_reason": "done",
            }),
        );
        object.insert("history".to_owned(), json!([{"id": "event-1"}]));
        object.insert("handoff".to_owned(), json!({"id": "handoff-1"}));
        object.insert("certificate".to_owned(), json!({"id": "certificate-1"}));
        object.insert(
            "benefitContinuation".to_owned(),
            json!({"eligibilityCode": "code-1"}),
        );
        value
    }

    struct Stub {
        purchases: Option<LearningPurchaseControls>,
    }

    impl LearningReadRepository for Stub {
        type Error = BusinessError;

        fn courses<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
        ) -> LearningFuture<'a, Vec<CourseRow>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn assignments<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _personal: bool,
        ) -> LearningFuture<'a, Vec<AssignmentRow>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn people<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
        ) -> LearningFuture<'a, Vec<PersonRow>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn assignment<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<AssignmentRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn events<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> LearningFuture<'a, Vec<EventRow>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn handoff<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<HandoffRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn certificate<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<CertificateRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn purchases<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _now: i64,
        ) -> LearningFuture<'a, Option<LearningPurchaseControls>, Self::Error> {
            let purchases = self.purchases.clone();
            Box::pin(async move { Ok(purchases) })
        }
    }

    /// Per-capability `(newWork, settleExisting, history)` grants; every
    /// capability stays present, unlisted ones grant nothing.
    fn command_controls(
        grants: &[(&str, bool, bool, bool)],
    ) -> LearningPurchaseControls {
        LEARNING_CAPABILITIES
            .iter()
            .map(|code| {
                let (new_work, settle_existing, history) = grants
                    .iter()
                    .find(|(capability, ..)| *capability == *code)
                    .map(|(_, new_work, settle_existing, history)| {
                        (*new_work, *settle_existing, *history)
                    })
                    .unwrap_or((false, false, false));
                (
                    (*code).to_owned(),
                    LearningPurchaseControl {
                        new_work,
                        settle_existing,
                        history,
                        revision: "rev-1".to_owned(),
                    },
                )
            })
            .collect()
    }

    fn command_actor() -> LearningActor {
        LearningActor {
            permissions: vec![
                "records.read".to_owned(),
                "records.write".to_owned(),
                "records.review".to_owned(),
            ],
            ..actor()
        }
    }

    fn assignment_row(status: &str, required_for: Option<&str>) -> AssignmentRow {
        AssignmentRow {
            id: "assignment-1".into(),
            company_id: "company-1".into(),
            branch_id: "branch-1".into(),
            department_id: Some("department-1".into()),
            course_id: "course-1".into(),
            course_version: 2,
            learner_id: "user-1".into(),
            due_date: "2026-11-30".into(),
            status: status.into(),
            attendance: None,
            score_bps: None,
            result_evidence: None,
            completion_reason: None,
            created_by: "reviewer-1".into(),
            version: if status == "assigned" { 1 } else { 2 },
            created_at: NOW - 100,
            updated_at: NOW - 10,
            course_title: "Safe equipment operation".into(),
            required_for: required_for.map(str::to_owned),
            person_id: Some("person-1".into()),
            learner_name: Some("Learner".into()),
            learner_eligible: true,
        }
    }

    struct CommandStub {
        purchases: Option<LearningPurchaseControls>,
        assignment: Option<AssignmentRow>,
        committed: bool,
    }

    impl LearningCommandRepository for CommandStub {
        type Error = BusinessError;

        fn digest<'a>(
            &'a mut self,
            _value: &'a str,
        ) -> LearningFuture<'a, String, Self::Error> {
            Box::pin(async { Ok("a".repeat(64)) })
        }

        fn receipt<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> LearningFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn course_for_update<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<CourseRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn course_source<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<CourseRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn placement<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _learner_id: &'a str,
        ) -> LearningFuture<'a, Option<PlacementRow>, Self::Error> {
            Box::pin(async {
                Ok(Some(PlacementRow {
                    person_id: "person-1".into(),
                    company_id: "company-1".into(),
                    branch_id: Some("branch-1".into()),
                    department_id: Some("department-1".into()),
                    eligible: true,
                }))
            })
        }

        fn assignment_for_update<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<AssignmentRow>, Self::Error> {
            let assignment = self.assignment.clone();
            Box::pin(async move { Ok(assignment) })
        }

        fn certificate_for_update<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<CertificateRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn prepare_evidence<'a>(
            &'a mut self,
            _request: LearningEvidenceRequest,
        ) -> LearningFuture<'a, Option<PreparedLearningEvidence>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn require_evidence_current<'a>(
            &'a mut self,
            _prepared: &'a PreparedLearningEvidence,
        ) -> LearningFuture<'a, (), Self::Error> {
            Box::pin(async { Ok(()) })
        }

        fn commit_course_create<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _key: &'a str,
            _plan: &'a CourseCreatePlan,
            _request_hash: &'a str,
        ) -> LearningFuture<'a, Value, Self::Error> {
            self.committed = true;
            Box::pin(async { Ok(json!({"id": "course-1", "status": "draft"})) })
        }

        fn commit_course_change<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _key: &'a str,
            _plan: &'a CourseChangePlan,
            _request_hash: &'a str,
        ) -> LearningFuture<'a, Value, Self::Error> {
            self.committed = true;
            Box::pin(async { Ok(json!({"id": "course-1"})) })
        }

        fn commit_assignment_create<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _key: &'a str,
            _plan: &'a AssignmentCreatePlan,
            _request_hash: &'a str,
        ) -> LearningFuture<'a, Value, Self::Error> {
            self.committed = true;
            Box::pin(async { Ok(json!({"id": "assignment-1"})) })
        }

        fn commit_assignment_change<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _key: &'a str,
            _plan: &'a AssignmentChangePlan,
            _request_hash: &'a str,
        ) -> LearningFuture<'a, Value, Self::Error> {
            self.committed = true;
            Box::pin(async { Ok(json!({"id": "assignment-1"})) })
        }

        fn commit_certificate_revoke<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _key: &'a str,
            _plan: &'a CertificateRevokePlan,
            _request_hash: &'a str,
        ) -> LearningFuture<'a, Value, Self::Error> {
            self.committed = true;
            Box::pin(async { Ok(json!({"id": "certificate-1"})) })
        }

        fn purchases<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _now: i64,
        ) -> LearningFuture<'a, Option<LearningPurchaseControls>, Self::Error> {
            let purchases = self.purchases.clone();
            Box::pin(async move { Ok(purchases) })
        }
    }

    fn actor() -> LearningActor {
        LearningActor {
            user_id: UserId::new("user-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None,
            department_id: None,
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            role: Some("employee".to_owned()),
            authority_revision: Some(3),
            assignment_version: Some(1),
            permissions: vec!["records.read".to_owned()],
            modules: vec!["learning".to_owned()],
            expires_at: NOW + 60_000,
        }
    }

    #[test]
    fn workspace_projection_mirrors_ts_redaction() {
        let denied = controls(&[("people.learner-reference", true)]);
        let value = project_workspace(workspace(), Some(&denied));
        assert_eq!(value["courses"], json!([]));
        assert_eq!(value["people"], json!([{"id": "person-1"}]));
        let row = &value["assignments"][0];
        assert_eq!(row["attendance"], Value::Null);
        assert_eq!(row["score_bps"], Value::Null);
        assert_eq!(row["result_evidence"], Value::Null);
        assert_eq!(row["completion_reason"], Value::Null);
        assert_eq!(row["id"], json!("assignment-1"));
        assert_eq!(value["purchases"], denied.to_value());

        let granted = project_workspace(workspace(), Some(&all_history()));
        assert_eq!(granted["courses"], json!([{"id": "course-1"}]));
        assert_eq!(granted["assignments"][0]["score_bps"], json!(9000));
        assert_eq!(granted["purchases"], all_history().to_value());
    }

    #[test]
    fn workspace_projection_disabled_is_passthrough() {
        assert_eq!(project_workspace(workspace(), None), workspace());
    }

    #[test]
    fn detail_projection_mirrors_ts_redaction() {
        let denied = controls(&[("learn.assignments", true)]);
        let value = project_detail(detail(), Some(&denied));
        assert_eq!(value["courses"], json!([]));
        assert_eq!(value["people"], json!([]));
        assert_eq!(value["history"], json!([]));
        assert_eq!(value["assignment"]["attendance"], Value::Null);
        assert_eq!(value["assignment"]["score_bps"], Value::Null);
        assert_eq!(value["handoff"], Value::Null);
        assert_eq!(value["certificate"], Value::Null);
        assert_eq!(
            value["benefitContinuation"],
            json!({"eligibilityCode": "code-1"})
        );
        assert_eq!(value["purchases"], denied.to_value());

        let granted = project_detail(detail(), Some(&all_history()));
        assert_eq!(granted["history"], json!([{"id": "event-1"}]));
        assert_eq!(granted["handoff"], json!({"id": "handoff-1"}));
        assert_eq!(granted["certificate"], json!({"id": "certificate-1"}));
        assert_eq!(granted["assignment"]["score_bps"], json!(9000));
    }

    #[test]
    fn detail_projection_disabled_is_passthrough() {
        assert_eq!(project_detail(detail(), None), detail());
    }

    #[tokio::test]
    async fn workspace_gate_refuses_without_assignments_history() {
        let mut stub = Stub {
            purchases: Some(controls(&[])),
        };
        let error = learning_workspace(&mut stub, &actor(), false, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn detail_gate_precedes_not_found() {
        let mut stub = Stub {
            purchases: Some(controls(&[])),
        };
        let error = learning_detail(&mut stub, &actor(), "assignment-1", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");
    }

    #[tokio::test]
    async fn workspace_fused_passthrough_when_disabled() {
        let mut stub = Stub { purchases: None };
        let value = learning_workspace(&mut stub, &actor(), false, NOW)
            .await
            .unwrap();
        assert!(value.get("purchases").is_none());
        assert_eq!(value["courses"], json!([]));
    }

    #[tokio::test]
    async fn workspace_fused_carries_purchases_when_present() {
        let mut stub = Stub {
            purchases: Some(all_history()),
        };
        let value = learning_workspace(&mut stub, &actor(), false, NOW)
            .await
            .unwrap();
        assert_eq!(value["purchases"], all_history().to_value());
    }

    fn course_request() -> CourseRequest {
        CourseRequest {
            title: "Safe equipment operation".into(),
            description: "Practical operating and emergency-stop procedure.".into(),
            provider: "Internal academy".into(),
            duration_minutes: 90,
            required_for: None,
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("command-1").unwrap()
    }

    #[tokio::test]
    async fn create_course_gate_refuses_without_courses_new_work() {
        let mut stub = CommandStub {
            purchases: Some(command_controls(&[])),
            assignment: None,
            committed: false,
        };
        let error = create_course(&mut stub, &command_actor(), &key(), &course_request(), NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "LEARNING_PURCHASE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(!stub.committed);
    }

    #[tokio::test]
    async fn create_course_disabled_mode_commits_without_probe_grant() {
        let mut stub = CommandStub {
            purchases: None,
            assignment: None,
            committed: false,
        };
        let value = create_course(&mut stub, &command_actor(), &key(), &course_request(), NOW)
            .await
            .unwrap();
        assert_eq!(value["status"], json!("draft"));
        assert!(stub.committed);
    }

    #[tokio::test]
    async fn change_course_publish_needs_new_work_reject_settles() {
        let controls = command_controls(&[("learn.courses", false, true, true)]);
        let publish = CourseChange {
            action: crate::domain::learning::CourseAction::Publish,
            expected_version: 1,
            reason: "Independent review completed".into(),
        };
        let mut stub = CommandStub {
            purchases: Some(controls.clone()),
            assignment: None,
            committed: false,
        };
        let error = change_course(
            &mut stub,
            &command_actor(),
            &key(),
            "course-1",
            &publish,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEARNING_PURCHASE_REQUIRED");
        // Reject only needs settleExisting: admission passes and the
        // command reaches the row load (stub has no course).
        let reject = CourseChange {
            action: crate::domain::learning::CourseAction::Reject,
            expected_version: 1,
            reason: "Description needs revision".into(),
        };
        let mut stub = CommandStub {
            purchases: Some(controls),
            assignment: None,
            committed: false,
        };
        let error = change_course(
            &mut stub,
            &command_actor(),
            &key(),
            "course-1",
            &reject,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEARNING_COURSE_NOT_FOUND");
    }

    #[tokio::test]
    async fn create_assignment_gate_needs_all_three_new_work() {
        let request = AssignmentRequest {
            course_id: "course-1".into(),
            course_version: 2,
            learner_id: "user-1".into(),
            due_date: "2026-11-30".into(),
            reason: "Required equipment operation".into(),
        };
        // Assignments + courses granted, learner reference denied.
        let mut stub = CommandStub {
            purchases: Some(command_controls(&[
                ("learn.assignments", true, true, true),
                ("learn.courses", true, true, true),
            ])),
            assignment: None,
            committed: false,
        };
        let error = create_assignment(
            &mut stub,
            &command_actor(),
            &key(),
            &request,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEARNING_PURCHASE_REQUIRED");
        assert!(!stub.committed);
    }

    #[tokio::test]
    async fn change_assignment_complete_gate_needs_certificates_when_required() {
        let complete = AssignmentChange {
            action: crate::domain::learning::AssignmentAction::Complete,
            expected_version: 2,
            reason: "Course and assessment completed".into(),
            attendance: Some(crate::domain::learning::Attendance::Attended),
            score_bps: Some(9_500),
            evidence: Some("Provider result and observed practical check".into()),
            certificate_valid_from: Some("2026-11-04".into()),
            certificate_expires_on: Some("2028-11-04".into()),
            attachment_set_ids: Vec::new(),
        };
        // Assignments + results settle, certificates settle denied.
        let mut stub = CommandStub {
            purchases: Some(command_controls(&[
                ("learn.assignments", false, true, true),
                ("learn.results", false, true, true),
            ])),
            assignment: Some(assignment_row(
                "in_progress",
                Some("equipment_operator"),
            )),
            committed: false,
        };
        let error = change_assignment(
            &mut stub,
            &command_actor(),
            &key(),
            "assignment-1",
            &complete,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEARNING_PURCHASE_REQUIRED");
        assert!(!stub.committed);
    }

    #[tokio::test]
    async fn change_assignment_start_ignores_result_and_certificate_gates() {
        let start = AssignmentChange {
            action: crate::domain::learning::AssignmentAction::Start,
            expected_version: 1,
            reason: "Learner starts the course".into(),
            attendance: None,
            score_bps: None,
            evidence: None,
            certificate_valid_from: None,
            certificate_expires_on: None,
            attachment_set_ids: Vec::new(),
        };
        // Only assignments settleExisting is granted; start must still
        // commit on the stub.
        let mut stub = CommandStub {
            purchases: Some(command_controls(&[(
                "learn.assignments",
                false,
                true,
                true,
            )])),
            assignment: Some(assignment_row(
                "assigned",
                Some("equipment_operator"),
            )),
            committed: false,
        };
        let value = change_assignment(
            &mut stub,
            &command_actor(),
            &key(),
            "assignment-1",
            &start,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(value["id"], json!("assignment-1"));
        assert!(stub.committed);
    }

    #[tokio::test]
    async fn revoke_certificate_gate_needs_certificates_settle() {
        let revocation = CertificateRevocation {
            expected_assignment_version: 3,
            reason: "Issued against the wrong assignment".into(),
        };
        let mut stub = CommandStub {
            purchases: Some(command_controls(&[(
                "learn.certificates",
                true,
                false,
                true,
            )])),
            assignment: None,
            committed: false,
        };
        let error = revoke_certificate(
            &mut stub,
            &command_actor(),
            &key(),
            "certificate-1",
            &revocation,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEARNING_PURCHASE_REQUIRED");
        assert!(!stub.committed);
    }

    fn course_row() -> CourseRow {
        CourseRow {
            id: "course-1".to_owned(),
            company_id: "company-1".to_owned(),
            title: "Safe equipment operation".to_owned(),
            description: "Operate the equipment safely.".to_owned(),
            provider: "Internal academy".to_owned(),
            duration_minutes: 60,
            required_for: None,
            status: "draft".to_owned(),
            created_by: "reviewer-1".to_owned(),
            reviewed_by: None,
            reviewed_at: None,
            version: 1,
            created_at: NOW - 100,
            updated_at: NOW - 10,
        }
    }

    struct ByIdRead {
        course: Option<CourseRow>,
        assignment: Option<AssignmentRow>,
        assignments: Vec<AssignmentRow>,
    }

    impl LearningReadRepository for ByIdRead {
        type Error = BusinessError;

        fn courses<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
        ) -> LearningFuture<'a, Vec<CourseRow>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn course<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<CourseRow>, Self::Error> {
            let course = self.course.clone();
            Box::pin(async move { Ok(course) })
        }

        fn assignments<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _personal: bool,
        ) -> LearningFuture<'a, Vec<AssignmentRow>, Self::Error> {
            let assignments = self.assignments.clone();
            Box::pin(async move { Ok(assignments) })
        }

        fn people<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
        ) -> LearningFuture<'a, Vec<PersonRow>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn assignment<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<AssignmentRow>, Self::Error> {
            let assignment = self.assignment.clone();
            Box::pin(async move { Ok(assignment) })
        }

        fn events<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> LearningFuture<'a, Vec<EventRow>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn handoff<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<HandoffRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn certificate<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<CertificateRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }
    }

    #[tokio::test]
    async fn assignment_queue_filters_status_search_personal_and_pages() {
        let mut first = assignment_row("assigned", None);
        first.id = "assignment-1".into();
        first.updated_at = NOW - 10;
        first.learner_name = Some("Niran".into());
        let mut second = assignment_row("in_progress", None);
        second.id = "assignment-2".into();
        second.updated_at = NOW - 20;
        second.course_title = "Forklift basics".into();
        second.learner_name = Some("Mali".into());
        second.learner_id = "user-2".into();
        let mut third = assignment_row("completed", None);
        third.id = "assignment-3".into();
        third.updated_at = NOW - 30;
        third.course_title = "Safe driving".into();
        third.learner_name = Some("Niran".into());
        third.learner_id = "user-2".into();
        third.completion_reason = Some("done".into());
        let rows = vec![third, first.clone(), second];
        let mut stub = ByIdRead {
            course: None,
            assignment: None,
            assignments: rows,
        };
        let ids_of = |value: &Value| {
            value["assignments"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row["id"].as_str().unwrap().to_owned())
                .collect::<Vec<String>>()
        };
        let query = AssignmentQueueQuery {
            search: Some("niran".into()),
            status: None,
            limit: 1,
            cursor: None,
        };
        let page = learning_assignment_queue(&mut stub, &actor(), false, &query, NOW)
            .await
            .expect("queue first page");
        assert_eq!(ids_of(&page), vec!["assignment-1".to_owned()]);
        assert_eq!(page["assignmentQueue"]["next"]["id"], json!("assignment-1"));
        assert_eq!(
            page["assignmentQueue"]["next"]["updated_at"],
            json!(NOW - 10)
        );
        let query = AssignmentQueueQuery {
            cursor: Some(AssignmentQueueCursor {
                updated_at: NOW - 10,
                id: "assignment-1".into(),
            }),
            ..query
        };
        let page = learning_assignment_queue(&mut stub, &actor(), false, &query, NOW)
            .await
            .expect("queue second page");
        assert_eq!(ids_of(&page), vec!["assignment-3".to_owned()]);
        assert_eq!(page["assignmentQueue"]["next"], Value::Null);
        let query = AssignmentQueueQuery {
            search: None,
            status: Some("assigned".into()),
            limit: 10,
            cursor: None,
        };
        let page = learning_assignment_queue(&mut stub, &actor(), true, &query, NOW)
            .await
            .expect("personal queue");
        assert_eq!(ids_of(&page), vec!["assignment-1".to_owned()]);
        assert_eq!(page["assignmentQueue"]["next"], Value::Null);
    }

    #[tokio::test]
    async fn course_read_executes_by_id_not_workspace_list() {
        let mut stub = ByIdRead {
            course: Some(course_row()),
            assignment: None,
            assignments: Vec::new(),
        };
        let value = learning_course(&mut stub, &actor(), "course-1", NOW)
            .await
            .expect("by-id course read succeeds outside the workspace list");
        assert_eq!(value["id"], json!("course-1"));
        assert_eq!(value["title"], json!("Safe equipment operation"));
        assert_eq!(value["status"], json!("draft"));
        assert_eq!(value["version"], json!(1));

        let absent = learning_course(&mut stub, &actor(), "course-9", NOW)
            .await
            .unwrap_err();
        assert_eq!(absent.code, "LEARNING_COURSE_NOT_FOUND");
        assert_eq!(absent.kind, FailureKind::NotFound);

        let mut wrong_company = course_row();
        wrong_company.company_id = "company-2".to_owned();
        stub.course = Some(wrong_company);
        let scoped = learning_course(&mut stub, &actor(), "course-1", NOW)
            .await
            .unwrap_err();
        assert_eq!(scoped.code, "LEARNING_COURSE_NOT_FOUND");

        let invalid = learning_course(&mut stub, &actor(), "bad id", NOW)
            .await
            .unwrap_err();
        assert_eq!(invalid.code, "LEARNING_COURSE_NOT_FOUND");
    }

    struct WorkspaceCourseRead {
        course: CourseRow,
    }

    impl LearningReadRepository for WorkspaceCourseRead {
        type Error = BusinessError;

        fn courses<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
        ) -> LearningFuture<'a, Vec<CourseRow>, Self::Error> {
            let course = self.course.clone();
            Box::pin(async move { Ok(vec![course]) })
        }

        fn assignments<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _personal: bool,
        ) -> LearningFuture<'a, Vec<AssignmentRow>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn people<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
        ) -> LearningFuture<'a, Vec<PersonRow>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn assignment<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<AssignmentRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn events<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> LearningFuture<'a, Vec<EventRow>, Self::Error> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn handoff<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<HandoffRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn certificate<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<CertificateRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }
    }

    #[tokio::test]
    async fn course_read_resolves_workspace_emitted_erpx_v1_id() {
        let mut row = course_row();
        row.id = "learning-course-erpx-v1-06ec3a6881958c29fd6ba5006c844ef8babc0220b884ffc9955b7b88ce9b6fe5".to_owned();
        let mut stub = WorkspaceCourseRead { course: row };
        let workspace = learning_workspace(&mut stub, &actor(), false, NOW)
            .await
            .expect("workspace read succeeds");
        let emitted = workspace["courses"][0]["id"]
            .as_str()
            .expect("workspace course id is a string")
            .to_owned();
        assert_eq!(
            emitted,
            "learning-course-erpx-v1-06ec3a6881958c29fd6ba5006c844ef8babc0220b884ffc9955b7b88ce9b6fe5"
        );
        let detail = learning_course(&mut stub, &actor(), &emitted, NOW)
            .await
            .expect("workspace-emitted course id resolves through the detail read");
        assert_eq!(detail["id"], json!(emitted));
        assert_eq!(detail["status"], json!("draft"));

        let absent = learning_course(
            &mut stub,
            &actor(),
            "learning-course-erpx-v1-0000000000000000000000000000000000000000000000000000000000000000",
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(absent.code, "LEARNING_COURSE_NOT_FOUND");
        assert_eq!(absent.kind, FailureKind::NotFound);
    }

    #[tokio::test]
    async fn detail_read_fetches_assignment_by_id() {
        let mut stub = ByIdRead {
            course: None,
            assignment: Some(assignment_row("assigned", None)),
            assignments: Vec::new(),
        };
        let mut scoped_actor = actor();
        scoped_actor.branch_id = Some(
            erpx_platform_shared_server::public::RecordId::new("branch-1").unwrap(),
        );
        scoped_actor.department_id = Some(
            erpx_platform_shared_server::public::RecordId::new("department-1").unwrap(),
        );
        let value = learning_detail(&mut stub, &scoped_actor, "assignment-1", NOW)
            .await
            .expect("by-id assignment read succeeds outside the workspace list");
        assert_eq!(value["assignment"]["id"], json!("assignment-1"));
        assert!(value["benefitContinuation"].is_null());

        stub.assignment = None;
        let absent = learning_detail(&mut stub, &scoped_actor, "assignment-1", NOW)
            .await
            .unwrap_err();
        assert_eq!(absent.code, "LEARNING_ASSIGNMENT_NOT_FOUND");
        assert_eq!(absent.kind, FailureKind::NotFound);
    }

    #[test]
    fn workspace_course_document_flags_follow_permissions_and_learner_scope() {
        let mut published = course_row();
        published.status = "published".to_owned();
        published.reviewed_by = Some("reviewer-1".to_owned());
        published.reviewed_at = Some(NOW - 50);
        let rows = || WorkspaceRows {
            courses: vec![published.clone(), course_row()],
            assignments: vec![assignment_row("assigned", None)],
            people: Vec::new(),
        };
        let learner = workspace_json(&actor(), rows());
        assert_eq!(learner["courses"][0]["can_read_documents"], json!(true));
        assert_eq!(learner["courses"][0]["can_manage_documents"], json!(false));
        assert_eq!(learner["courses"][1]["can_read_documents"], json!(false));
        assert_eq!(learner["courses"][1]["can_manage_documents"], json!(false));

        let mut manager = actor();
        manager.permissions = vec![
            "records.read".to_owned(),
            "learning.documents.read".to_owned(),
            "learning.documents.manage".to_owned(),
        ];
        let managed = workspace_json(&manager, rows());
        assert_eq!(managed["courses"][0]["can_read_documents"], json!(true));
        assert_eq!(managed["courses"][0]["can_manage_documents"], json!(true));
        assert_eq!(managed["courses"][1]["can_read_documents"], json!(true));
        assert_eq!(managed["courses"][1]["can_manage_documents"], json!(true));

        let mut other = actor();
        other.user_id = UserId::new("user-2").unwrap();
        let foreign = workspace_json(&other, rows());
        assert_eq!(foreign["courses"][0]["can_read_documents"], json!(false));
        assert_eq!(foreign["courses"][0]["can_manage_documents"], json!(false));
    }

    #[tokio::test]
    async fn course_and_detail_document_flags_carry_both_cases() {
        let mut stub = ByIdRead {
            course: Some(course_row()),
            assignment: Some(assignment_row("in_progress", None)),
            assignments: Vec::new(),
        };
        let course = learning_course(&mut stub, &actor(), "course-1", NOW)
            .await
            .expect("course read succeeds");
        assert_eq!(course["can_read_documents"], json!(false));
        assert_eq!(course["can_manage_documents"], json!(false));

        let detail = learning_detail(&mut stub, &actor(), "assignment-1", NOW)
            .await
            .expect("detail read succeeds");
        assert_eq!(detail["canReadDocuments"], json!(true));
        assert_eq!(detail["canManageDocuments"], json!(true));

        let mut manager = actor();
        manager.permissions = vec![
            "records.read".to_owned(),
            "learning.documents.read".to_owned(),
            "learning.documents.manage".to_owned(),
        ];
        let course = learning_course(&mut stub, &manager, "course-1", NOW)
            .await
            .expect("manager course read succeeds");
        assert_eq!(course["can_read_documents"], json!(true));
        assert_eq!(course["can_manage_documents"], json!(true));

        stub.assignment = Some(assignment_row("assigned", None));
        let mut other = actor();
        other.user_id = UserId::new("user-2").unwrap();
        let detail = learning_detail(&mut stub, &other, "assignment-1", NOW)
            .await
            .expect("foreign detail read succeeds");
        assert_eq!(detail["canReadDocuments"], json!(false));
        assert_eq!(detail["canManageDocuments"], json!(false));
    }

    #[tokio::test]
    async fn course_read_grants_learner_documents_only_on_assigned_published_course() {
        let mut published = course_row();
        published.status = "published".to_owned();
        published.reviewed_by = Some("reviewer-1".to_owned());
        published.reviewed_at = Some(NOW - 50);
        let mut stub = ByIdRead {
            course: Some(published.clone()),
            assignment: None,
            assignments: vec![assignment_row("assigned", None)],
        };
        let assigned = learning_course(&mut stub, &actor(), "course-1", NOW)
            .await
            .expect("assigned course read succeeds");
        assert_eq!(assigned["can_read_documents"], json!(true));
        assert_eq!(assigned["can_manage_documents"], json!(false));

        let mut other_course = published;
        other_course.id = "course-2".to_owned();
        stub.course = Some(other_course);
        let unassigned = learning_course(&mut stub, &actor(), "course-2", NOW)
            .await
            .expect("unassigned course read succeeds");
        assert_eq!(unassigned["can_read_documents"], json!(false));
        assert_eq!(unassigned["can_manage_documents"], json!(false));
    }
}
