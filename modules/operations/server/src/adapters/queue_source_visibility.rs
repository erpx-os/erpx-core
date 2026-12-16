//! PostgreSQL [`OperationsSourceVisibility`] port: the faithful owner-side
//! successor of composition's former trivial `OperationsSources`, which
//! returned `Some` for every exception row without checking the linked
//! source. Mirrors the retained TypeScript `visibleSourceRecord`
//! (`modules/records/server/src/application/source-record-policy.ts`):
//! per-kind permission/module gates collapse to hidden (`Ok(None)`, the
//! 403/404 contract), a missing or out-of-scope source row is hidden, and
//! only a proven source resolves to a [`SourceView`].
//!
//! No new SQL is introduced: every kind is proven through its owner's
//! existing read on the lent unit — `staff_task` through
//! [`crate::adapters::staff_tasks::read_staff_task`] (company plus
//! selected branch/department scope) and
//! [`crate::adapters::record_source::read_social_task_source`]
//! (creator/assignee/delegate/project/approver participant predicate);
//! the cross-owner kinds through their `record_source` reads (commerce,
//! pos, assets, pms, maintenance), the support ticket detail read (its
//! assignment read predicate), the field-service source read (its
//! scoped, lock-fenced read), and pos/pms's dedicated assignment
//! visibility predicates.
//!
//! | kind | actor gates (403/404 → hidden) | owner proof |
//! |---|---|---|
//! | `staff_task` | `records.read` | owner-local reads above |
//! | `commerce_order` | `commerce.read` | commerce `read_record_source` + selected-scope post-check + `RD_RECORD_SOURCE_ORDER` assignment re-proof (commerce.read, assignment-current) |
//! | `support_ticket` | none at the application layer | support ticket detail read predicate |
//! | `field_service_order` | `records.read` + `field_service` module | field-service `read_source_record` (scoped binds; also excluded from queue candidates upstream) |
//! | `pos_sale` | `pos.read`; department-selected actor → hidden | pos assignment visibility predicate + `read_record_source` |
//! | `pms_record` | `pms.read`; department-selected actor → hidden | pms source-visible predicate + `read_record_source` |
//! | `asset` | `records.read` + `assets` module | assets `read_record_source` + selected-scope post-check + `RD_RECORD_ASSET_SOURCE` assignment re-proof (records.read) + snapshot digest recheck (`require_current`, TS double-read: drift/absent recheck = 409 `SOURCE_RECORD_CHANGED` propagates) |
//! | `maintenance_plan` / `maintenance_work` | `records.read` + `maintenance` module | maintenance `read_record_source` + selected-scope post-check + `RD_RECORD_PLAN_SOURCE` / `RD_RECORD_WORK_SOURCE` assignment re-proof (records.read) + `RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY` work-context re-proof (session/revision/assignment-version; stale = 409 `WORK_CONTEXT_CHANGED` propagates, unbound refuses) |
//! | unknown kind | — | hidden |
//!
//! Documented gaps versus the TypeScript oracle: the staff-task
//! assignment-grant re-proof (`records_rd_source_policy_assignment_grant`,
//! binds `[assignment, company, user, role, now, now]`) runs behind
//! the participant proof through an [`OperationsAssignmentGrant`]
//! delegate bound with `with_assignment_grant` — records' public
//! surface does not yet re-export the plan resolver, so composition
//! mounts the execution (see the trait documentation); unbound,
//! participant-proven tasks refuse loudly with
//! `OPERATIONS_ASSIGNMENT_GRANT_SOURCE_REQUIRED`. The capture-based kinds
//! (commerce/asset/maintenance) re-prove the DB-current assignment
//! behind their snapshot proofs by executing the owners' registered
//! source plans verbatim (see `capture_assignment_proven`); pos, pms
//! and support re-prove via their dedicated predicates. Purchase
//! history gates (`support.tickets`, `pos.sales`, `pms.front-desk`,
//! project/work task capabilities) run behind the existing owner
//! proofs through an [`OperationsPurchaseHistory`] delegate bound with
//! `with_purchase_history`: a proven row the delegate denies history
//! for is hidden, delegate errors propagate, and unbound the gate
//! refuses loudly with its named `OPERATIONS_*_PURCHASE_SOURCE_REQUIRED`
//! code. A staff task's linked
//! social post readability is proven only when composition binds an
//! [`OperationsReadablePost`] delegate (see `with_readable_post`);
//! unbound, social-origin tasks hide fail-closed. Each gap is listed
//! here rather than silently widening visibility beyond the owner
//! reads actually executed. (The PMS href is exact since the owner
//! snapshot exposed its link facts; see `pms_href`.)
use crate::application::queue_read::{
    OperationsAssignmentGrant, OperationsPurchaseHistory, OperationsReadFuture,
    OperationsReadablePost, OperationsSourceVisibility,
};
use crate::domain::queue_read::{OperationsReadActor, QueueException, SourceView};
use crate::domain::staff_tasks::{StaffTaskActor, TaskRow};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::record_source_contract::{SourceKind, SourceRecord};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, RecordId, UserId,
};
use sqlx::PgConnection;
use std::future::Future;

type Error = PgTransactionError<BusinessError>;

/// Registered Commerce order source plan kind. Commerce publicly
/// exports `read_statement` but not this constant; the literal is the
/// registered kind the TS caller binds (9 binds, verified below).
const COMMERCE_RD_RECORD_SOURCE_ORDER: &str = "commerce_rd_record_source_order";

/// Renumber `?` placeholders to `$1..$n` in bind order.
fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Actor-local `visibleSourceRecord` gates (403/404 collapse to hidden).
/// `support_ticket` intentionally has no application-layer permission
/// gate, matching the TypeScript application; its owner predicate is the
/// blocked support read.
fn gate(actor: &OperationsReadActor, kind: &str) -> bool {
    match kind {
        "staff_task" => actor.has("records.read"),
        "commerce_order" => actor.has("commerce.read"),
        "support_ticket" => true,
        "field_service_order" => {
            actor.has("records.read") && actor.modules.iter().any(|m| m == "field_service")
        }
        "pos_sale" => actor.has("pos.read") && actor.department_id.is_none(),
        "pms_record" => actor.has("pms.read") && actor.department_id.is_none(),
        "asset" => actor.has("records.read") && actor.modules.iter().any(|m| m == "assets"),
        "maintenance_plan" | "maintenance_work" => {
            actor.has("records.read") && actor.modules.iter().any(|m| m == "maintenance")
        }
        _ => false,
    }
}

/// Staff-task purchase wrapper selection (TS `getTask`): the actual
/// `project_id` on the row chooses the projects foundation; ordinary
/// tasks keep the work capabilities.
fn staff_task_purchase_is_project(task: &TaskRow) -> bool {
    task.project_id.is_some()
}

/// `encodeURIComponent` equivalent for source hrefs.
fn encode_component(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for byte in id.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!'
            | b'~' | b'*' | b'\'' | b'(' | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn staff_task_view(task: &TaskRow) -> SourceView {
    SourceView {
        kind: "staff_task".into(),
        id: task.id.clone(),
        version: task.version,
        title: task.title.clone(),
        href: format!("/staff-tasks/{}", encode_component(&task.id)),
        // TS: `${sourceRecordLabel('staff_task')} · ${title}`, label map: "Task".
        label: format!("Task · {}", task.title),
        company_id: task.company_id.clone(),
        branch_id: task.branch_id.clone(),
        department_id: task.department_id.clone(),
        status: task.state.clone(),
    }
}

/// TS `sourceOwners[kind].href` prefix (the encoded id is appended).
fn href_for(kind: &str, id: &str) -> String {
    let encoded = encode_component(id);
    match kind {
        "commerce_order" => format!("/commerce/orders/{encoded}"),
        "support_ticket" => format!("/support/{encoded}"),
        "field_service_order" => format!("/field-service/{encoded}"),
        "pos_sale" => format!("/pos?sale={encoded}"),
        "asset" => format!("/assets/{encoded}"),
        "maintenance_plan" => format!("/maintenance/plans/{encoded}"),
        "maintenance_work" => format!("/maintenance/{encoded}"),
        // PMS hrefs are built by `pms_href` from the owner link facts;
        // this arm is only the snapshot-only fallback inside
        // `view_from_snapshot` before the PMS branch overwrites it.
        "pms_record" => format!("/pms?record={encoded}"),
        _ => format!("/records/{encoded}"),
    }
}

/// TS `sourceRecordLabel`: explicit map first, else the kind words with
/// the first letter capitalized.
fn label_for(kind: &str) -> String {
    match kind {
        "staff_task" => "Task".into(),
        "pms_record" => "Hotel work".into(),
        "maintenance_plan" => "Preventive maintenance".into(),
        "maintenance_work" => "Maintenance work".into(),
        _ => {
            let words = kind.replace('_', " ");
            let mut chars = words.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => words,
            }
        }
    }
}

/// `URLSearchParams` form encoding, mirroring PMS's own
/// `query_component` (`pms_social_event`): `encodeURIComponent` first,
/// then space → `+` and `! ~ ' ( )` percent-escaped.
fn form_component(value: &str) -> String {
    encode_component(value)
        .replace("%20", "+")
        .replace('!', "%21")
        .replace('~', "%7E")
        .replace('\'', "%27")
        .replace('(', "%28")
        .replace(')', "%29")
}

/// Exact TS `pmsSourceLink` href derivation from the owner link facts:
/// section by inner kind, then `property`/`record`, `guestAccount`
/// (self-id for guest accounts, else the linked guest when present),
/// `task` for housekeeping tasks, and the approval/corrections queues.
fn pms_href(link: &erpx_pms_server::public::record_source::PmsRecordSourceLink, id: &str) -> String {
    let section = match link.kind.as_str() {
        "stay" => "front-desk",
        "reservation" => "reservations",
        "room" | "task" | "block" => "housekeeping",
        "shift" => "cashier",
        "night" => "night-audit",
        _ => "guest-accounts",
    };
    let mut href = format!(
        "/pms/{section}?property={}&record={}",
        form_component(&link.property_id),
        form_component(id)
    );
    let guest = if link.kind == "guest_account" {
        Some(id)
    } else {
        link.guest_account_id.as_deref()
    };
    if let Some(guest) = guest.filter(|value| !value.is_empty()) {
        href.push_str(&format!("&guestAccount={}", form_component(guest)));
    }
    match link.kind.as_str() {
        "task" => href.push_str(&format!("&task={}", form_component(id))),
        "transfer" | "refund" => href.push_str("&queue=approval"),
        "correction" => href.push_str("&queue=corrections"),
        _ => {}
    }
    href
}

fn view_from_snapshot(source: &SourceRecord) -> SourceView {
    let kind = source.kind.as_str();
    SourceView {
        kind: kind.into(),
        id: source.id.clone(),
        version: source.version,
        title: source.title.clone(),
        href: href_for(kind, &source.id),
        label: format!("{} · {}", label_for(kind), source.title),
        company_id: source.company_id.clone(),
        branch_id: source.branch_id.clone(),
        department_id: source.department_id.clone(),
        status: source.status.clone(),
    }
}

/// Selected-scope half of the TS scoped source reads: a selected
/// branch/department must equal the source row's (null selects any).
fn in_selected_scope(actor: &OperationsReadActor, branch: Option<&str>, department: Option<&str>) -> bool {
    actor
        .branch_id
        .as_deref()
        .is_none_or(|selected| branch == Some(selected))
        && actor
            .department_id
            .as_deref()
            .is_none_or(|selected| department == Some(selected))
}

fn is_hidden(error: &Error) -> bool {
    matches!(
        error,
        PgTransactionError::Business(e)
            if matches!(e.kind, FailureKind::Forbidden | FailureKind::NotFound)
    )
}

/// Run one owner read, collapsing its 403/404 business denials to hidden
/// (the `visibleSourceRecord` contract) and propagating every other
/// failure so the workspace never silently drops an unreadable owner.
async fn scoped<T>(
    read: impl Future<Output = Result<Option<T>, Error>>,
) -> Result<Option<T>, Error> {
    match read.await {
        Ok(value) => Ok(value),
        Err(error) if is_hidden(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// SQL-backed visibility port. Constructed from the already-authorized
/// read actor (composition's `OperationsReadActor`), the selected
/// assignment id and role (needed to rebuild the owner-local
/// `StaffTaskActor` and the support/POS assignment predicates), and the
/// snapshot instant; the connection itself is lent per call by the
/// repository, mirroring `PgStaffTaskSources`.
pub struct PgOperationsSourceVisibility {
    actor: OperationsReadActor,
    assignment_id: String,
    role: String,
    now: i64,
    readable_post: Option<Box<dyn OperationsReadablePost + Send + Sync>>,
    purchase_history: Option<Box<dyn OperationsPurchaseHistory + Send + Sync>>,
    assignment_grant: Option<Box<dyn OperationsAssignmentGrant + Send + Sync>>,
    work_context: Option<(String, i64, i64)>,
}

impl PgOperationsSourceVisibility {
    pub fn new(
        actor: &OperationsReadActor,
        assignment_id: impl Into<String>,
        role: impl Into<String>,
        now: i64,
    ) -> Self {
        Self {
            actor: actor.clone(),
            assignment_id: assignment_id.into(),
            role: role.into(),
            now,
            readable_post: None,
            purchase_history: None,
            assignment_grant: None,
            work_context: None,
        }
    }

    /// Bind the selected work-context snapshot (session, revision,
    /// assignment version) for the maintenance header re-proof.
    /// Additive: existing constructions keep compiling; unbound
    /// maintenance rows refuse with `WORK_CONTEXT_CHANGED` (409) once
    /// proven, exactly as the TS bridge refuses without authority.
    /// Composition binds `current.session_id()`,
    /// `selection.revision()` and `assignment.version` from the
    /// authorized work context.
    pub fn with_work_context(
        mut self,
        session_id: impl Into<String>,
        revision: i64,
        assignment_version: i64,
    ) -> Self {
        self.work_context = Some((session_id.into(), revision, assignment_version));
        self
    }

    fn work_context_changed() -> Error {
        BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "The selected work context changed.",
        )
        .into()
    }

    /// Maintenance header re-proof (TS bridge `x-erpx-context-revision`
    /// / `x-erpx-context-assignment-version` compare, 409
    /// `WORK_CONTEXT_CHANGED` propagates — never hidden): executes
    /// Operations' own registered `RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY`
    /// witness (25 binds) behind the snapshot + assignment proofs.
    /// Role-revision and member-version clauses bind NULL (skipped,
    /// matching the bridge, which re-proved context identity and
    /// permission superset — the latter stays the authorizer's fence).
    async fn maintenance_work_context(
        &self,
        connection: &mut PgConnection,
    ) -> Result<(), Error> {
        let Some((session_id, revision, assignment_version)) = &self.work_context else {
            return Err(Self::work_context_changed());
        };
        // Own every bind before the await: `&self` is not `Send`
        // (`Box<dyn … + Send>` delegates are not `Sync`), so no
        // borrow of `self` may live across the query below.
        let (session_id, revision, assignment_version) =
            (session_id.clone(), *revision, *assignment_version);
        let company_id = self.actor.company_id.clone();
        let branch_id = self.actor.branch_id.clone();
        let department_id = self.actor.department_id.clone();
        let assignment_id = self.assignment_id.clone();
        let user_id = self.actor.user_id.clone();
        let role = self.role.clone();
        let expires_at = self.actor.expires_at;
        let unavailable = || {
            BusinessError::new(
                FailureKind::Unavailable,
                "OPERATIONS_MAINTENANCE_CONTEXT_PLAN_UNAVAILABLE",
                "The Operations maintenance work-context plan is unavailable.",
            )
        };
        let statement = crate::adapters::native_operations_read_sql::read_statement(
            crate::adapters::native_operations_read_sql::RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY,
        )
        .ok_or_else(unavailable)?;
        if statement.bind_count != 25 {
            return Err(unavailable().into());
        }
        let version_i32 = i32::try_from(assignment_version).unwrap_or(i32::MAX);
        let proven = sqlx::query(sqlx::AssertSqlSafe(renumber(statement.sql)))
            .bind(&company_id)
            .bind(branch_id.as_deref())
            .bind(department_id.as_deref())
            .bind(&assignment_id)
            .bind(&user_id)
            .bind(&role)
            .bind(version_i32)
            .bind(version_i32)
            .bind(None::<i32>)
            .bind(None::<i32>)
            .bind(&session_id)
            .bind(&company_id)
            .bind(&user_id)
            .bind(None::<i32>)
            .bind(&company_id)
            .bind(&user_id)
            .bind(None::<i32>)
            .bind(expires_at)
            .bind(expires_at)
            .bind(&session_id)
            .bind(&company_id)
            .bind(&user_id)
            .bind(&assignment_id)
            .bind(revision)
            .bind(assignment_version)
            .fetch_optional(connection)
            .await?
            .is_some();
        if proven {
            Ok(())
        } else {
            Err(Self::work_context_changed())
        }
    }

    /// Bind the Collaboration readable-post witness for social-origin
    /// staff tasks (additive: existing constructions keep compiling and
    /// behave fail-closed — social-origin tasks hidden — until bound).
    pub fn with_readable_post(
        mut self,
        delegate: impl OperationsReadablePost + 'static,
    ) -> Self {
        self.readable_post = Some(Box::new(delegate));
        self
    }

    /// Bind the per-kind purchase-history gates (additive: existing
    /// constructions keep compiling and behave fail-loud — proven gated
    /// rows refuse with the delegate's named
    /// `OPERATIONS_*_PURCHASE_SOURCE_REQUIRED` code — until bound).
    /// Composition binds the Commercial catalogue reader here; see
    /// [`OperationsPurchaseHistory`] for the per-kind loci.
    pub fn with_purchase_history(
        mut self,
        delegate: impl OperationsPurchaseHistory + 'static,
    ) -> Self {
        self.purchase_history = Some(Box::new(delegate));
        self
    }

    /// Bind the staff-task assignment-grant re-proof (additive:
    /// existing constructions keep compiling and behave fail-loud —
    /// participant-proven tasks refuse with
    /// `OPERATIONS_ASSIGNMENT_GRANT_SOURCE_REQUIRED` — until bound).
    /// Composition executes the Records
    /// `records_rd_source_policy_assignment_grant` plan here; see
    /// [`OperationsAssignmentGrant`] for the locus.
    pub fn with_assignment_grant(
        mut self,
        delegate: impl OperationsAssignmentGrant + 'static,
    ) -> Self {
        self.assignment_grant = Some(Box::new(delegate));
        self
    }

    async fn assignment_grant(&mut self, connection: &mut PgConnection) -> Result<bool, Error> {
        // Own the delegate arguments first, then scope the delegate
        // borrow to this block: no `&self`/`&mut delegate` value is
        // held by the caller across the next await.
        let assignment_id = self.assignment_id.clone();
        let company_id = self.actor.company_id.clone();
        let user_id = self.actor.user_id.clone();
        let role = self.role.clone();
        let now = self.now;
        let granted = {
            let Some(delegate) = self.assignment_grant.as_mut() else {
                return Err(Self::purchase_required(
                    "OPERATIONS_ASSIGNMENT_GRANT_SOURCE_REQUIRED",
                    "Operations source visibility requires the current Records assignment-grant port, which composition has not mounted.",
                ));
            };
            delegate
                .assignment_grant(
                    Some(connection),
                    &assignment_id,
                    &company_id,
                    &user_id,
                    &role,
                    now,
                )
                .await?
        };
        Ok(granted)
    }

    fn purchase_required(code: &'static str, message: &'static str) -> Error {
        BusinessError::new(FailureKind::Unavailable, code, message).into()
    }

    async fn support_ticket_history(
        &mut self,
        connection: &mut PgConnection,
    ) -> Result<bool, Error> {
        let company_id = self.actor.company_id.clone();
        let granted = {
            let Some(delegate) = self.purchase_history.as_mut() else {
                return Err(Self::purchase_required(
                    "OPERATIONS_SUPPORT_PURCHASE_SOURCE_REQUIRED",
                    "Operations source visibility requires the current support.tickets purchase-history port, which composition has not mounted.",
                ));
            };
            delegate
                .support_ticket_history(Some(connection), &company_id)
                .await?
        };
        Ok(granted)
    }

    async fn pos_sale_history(&mut self, connection: &mut PgConnection) -> Result<bool, Error> {
        let company_id = self.actor.company_id.clone();
        let granted = {
            let Some(delegate) = self.purchase_history.as_mut() else {
                return Err(Self::purchase_required(
                    "OPERATIONS_POS_PURCHASE_SOURCE_REQUIRED",
                    "Operations source visibility requires the current pos.sales purchase-history port, which composition has not mounted.",
                ));
            };
            delegate
                .pos_sale_history(Some(connection), &company_id)
                .await?
        };
        Ok(granted)
    }

    async fn pms_record_history(&mut self, connection: &mut PgConnection) -> Result<bool, Error> {
        let company_id = self.actor.company_id.clone();
        let granted = {
            let Some(delegate) = self.purchase_history.as_mut() else {
                return Err(Self::purchase_required(
                    "OPERATIONS_PMS_PURCHASE_SOURCE_REQUIRED",
                    "Operations source visibility requires the current pms.front-desk purchase-history port, which composition has not mounted.",
                ));
            };
            delegate
                .pms_record_history(Some(connection), &company_id)
                .await?
        };
        Ok(granted)
    }

    /// Staff-task purchase gate behind the participant/readable-post
    /// proofs: the actual `project_id` chooses the foundation exactly
    /// as in TS (`projectTaskPurchaseAccess` vs
    /// `workTaskPurchaseAccess`); a requested label never licenses an
    /// existing ordinary task.
    async fn staff_task_history(
        &mut self,
        connection: &mut PgConnection,
        actor: &StaffTaskActor,
        task: &TaskRow,
    ) -> Result<bool, Error> {
        let granted = if staff_task_purchase_is_project(task) {
            let Some(delegate) = self.purchase_history.as_mut() else {
                return Err(Self::purchase_required(
                    "OPERATIONS_PROJECT_TASK_PURCHASE_SOURCE_REQUIRED",
                    "Operations source visibility requires the current projects.tasks purchase-history port, which composition has not mounted.",
                ));
            };
            delegate
                .project_task_history(Some(&mut *connection), actor, task)
                .await?
        } else {
            let Some(delegate) = self.purchase_history.as_mut() else {
                return Err(Self::purchase_required(
                    "OPERATIONS_WORK_TASK_PURCHASE_SOURCE_REQUIRED",
                    "Operations source visibility requires the current work task purchase-history port, which composition has not mounted.",
                ));
            };
            delegate
                .work_task_history(Some(&mut *connection), actor, task)
                .await?
        };
        Ok(granted)
    }

    fn staff_actor(&self) -> StaffTaskActor {
        StaffTaskActor {
            user_id: self.actor.user_id.clone(),
            assignment_id: self.assignment_id.clone(),
            company_id: self.actor.company_id.clone(),
            branch_id: self.actor.branch_id.clone(),
            department_id: self.actor.department_id.clone(),
            permissions: self.actor.permissions.clone(),
            modules: self.actor.modules.clone(),
            expires_at: self.actor.expires_at,
        }
    }

    async fn staff_task(
        &mut self,
        connection: &mut PgConnection,
        row: &QueueException,
        company: &CompanyId,
    ) -> Result<Option<SourceView>, Error> {
        let actor = self.staff_actor();
        let Some(task) = crate::adapters::staff_tasks::read_staff_task(
            connection,
            &actor,
            &row.source_id,
            self.now,
        )
        .await?
        else {
            return Ok(None);
        };
        let participant = crate::adapters::record_source::read_social_task_source(
            connection,
            company,
            &row.source_id,
            &self.actor.user_id,
            self.now,
        )
        .await?;
        match participant {
            Some(source) if source.preview_participant => {}
            _ => return Ok(None),
        }
        // Assignment-grant re-proof behind the participant proof (TS
        // `taskGrant` via the Records grant plan): a stale/foreign
        // DB assignment hides the task; delegate errors propagate.
        if !self.assignment_grant(connection).await? {
            return Ok(None);
        }
        // TS getTask readablePost witness: a social-origin task whose
        // post the actor cannot currently read (or, unbound, cannot be
        // proven readable) is hidden — 403/404 collapse, infra errors
        // propagate. Plain tasks (no origin post) are unchanged.
        if let Some(post_id) = task.source_post_id.clone() {
            // Scope the delegate borrow: it ends with this block, so
            // no delegate value is live across the purchase-history
            // await below.
            let readable = {
                let Some(delegate) = self.readable_post.as_mut() else {
                    return Ok(None);
                };
                delegate
                    .readable_post(Some(connection), &actor, &post_id)
                    .await
            };
            match readable {
                Ok(Some(())) => {}
                Ok(None) => return Ok(None),
                Err(error)
                    if matches!(
                        error.kind,
                        FailureKind::Forbidden | FailureKind::NotFound
                    ) =>
                {
                    return Ok(None);
                }
                Err(error) => return Err(error.into()),
            }
        }
        // Purchase gate behind the participant/readable-post proofs:
        // proven rows the delegate denies history for stay hidden;
        // delegate infra errors propagate.
        if !self.staff_task_history(connection, &actor, &task).await? {
            return Ok(None);
        }
        Ok(Some(staff_task_view(&task)))
    }

    /// Capture-based kinds (commerce/asset/maintenance): owner snapshot
    /// plus the selected-scope post-check. `read` is the owner's lent-unit
    /// capture returning the portable snapshot.
    async fn captured(
        &mut self,
        read: impl Future<Output = Result<Option<SourceRecord>, Error>>,
    ) -> Result<Option<SourceView>, Error> {
        let Some(source) = scoped(read).await? else {
            return Ok(None);
        };
        if !in_selected_scope(
            &self.actor,
            source.branch_id.as_deref(),
            source.department_id.as_deref(),
        ) {
            return Ok(None);
        }
        Ok(Some(view_from_snapshot(&source)))
    }

    /// DB-current assignment re-proof for the capture-based kinds,
    /// executing the owner's registered source plan verbatim
    /// (renumbered) behind the snapshot proof — the same posture as
    /// the POS/PMS dedicated predicates and the support detail read:
    ///
    /// - `commerce_order`: Commerce `RD_RECORD_SOURCE_ORDER` (9 binds:
    ///   `[id, company, branch, branch, department, department,
    ///   assignment, user, role]`; assignment active + principal
    ///   active + `commerce.read` + holding/branch/department scope
    ///   matching the order row).
    /// - `asset` / `maintenance_plan` / `maintenance_work`: Assets
    ///   `RD_RECORD_ASSET_SOURCE` / `RD_RECORD_PLAN_SOURCE` /
    ///   `RD_RECORD_WORK_SOURCE` (same 9-bind shapes; `records.read`).
    ///
    /// A stale, revoked, foreign-assignment or scope-mismatched
    /// assignment yields no plan row → hidden. A missing/unexpected
    /// plan fails loud with `OPERATIONS_CAPTURE_ASSIGNMENT_PLAN_UNAVAILABLE`
    /// (Unavailable); database errors propagate unchanged.
    async fn capture_assignment_proven(
        &mut self,
        connection: &mut PgConnection,
        kind: &str,
        source_id: &str,
    ) -> Result<bool, Error> {
        let unavailable = || {
            BusinessError::new(
                FailureKind::Unavailable,
                "OPERATIONS_CAPTURE_ASSIGNMENT_PLAN_UNAVAILABLE",
                "The Operations capture-kind assignment re-proof plan is unavailable.",
            )
        };
        let sql = match kind {
            "commerce_order" => {
                let statement =
                    erpx_commerce_server::public::native_commerce_read_sql::read_statement(
                        COMMERCE_RD_RECORD_SOURCE_ORDER,
                    )
                    .ok_or_else(unavailable)?;
                if statement.bind_count != 9 {
                    return Err(unavailable().into());
                }
                statement.sql.to_owned()
            }
            "asset" | "maintenance_plan" | "maintenance_work" => {
                let plan_kind = match kind {
                    "asset" => erpx_assets_server::public::native_read::RD_RECORD_ASSET_SOURCE,
                    "maintenance_plan" => {
                        erpx_assets_server::public::native_read::RD_RECORD_PLAN_SOURCE
                    }
                    _ => erpx_assets_server::public::native_read::RD_RECORD_WORK_SOURCE,
                };
                let plan = erpx_assets_server::public::native_read::plan(plan_kind)
                    .ok_or_else(unavailable)?;
                if plan.binds.len() != 9 {
                    return Err(unavailable().into());
                }
                plan.sql.to_owned()
            }
            _ => return Ok(false),
        };
        // Row existence only: the commerce plan projects order columns
        // while the asset/maintenance plans project `SELECT 1`.
        let proven = sqlx::query(sqlx::AssertSqlSafe(renumber(&sql)))
            .bind(source_id)
            .bind(&self.actor.company_id)
            .bind(self.actor.branch_id.as_deref())
            .bind(self.actor.branch_id.as_deref())
            .bind(self.actor.department_id.as_deref())
            .bind(self.actor.department_id.as_deref())
            .bind(&self.assignment_id)
            .bind(&self.actor.user_id)
            .bind(&self.role)
            .fetch_optional(connection)
            .await?
            .is_some();
        Ok(proven)
    }
}

impl OperationsSourceVisibility for PgOperationsSourceVisibility {
    type Error = Error;

    fn visible<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        row: &'a QueueException,
    ) -> OperationsReadFuture<'a, Option<SourceView>, Self::Error> {
        Box::pin(async move {
            if !gate(&self.actor, &row.source_kind) {
                return Ok(None);
            }
            if row.company_id != self.actor.company_id {
                return Ok(None);
            }
            let Some(connection) = unit else {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "OPERATIONS_SOURCE_UNAVAILABLE",
                    "The Operations source visibility port requires the caller unit.",
                )
                .into());
            };
            let company = CompanyId::new(self.actor.company_id.clone())
                .map_err(PgTransactionError::Business)?;
            match row.source_kind.as_str() {
                "staff_task" => self.staff_task(connection, row, &company).await,
                "commerce_order" => {
                    let read = async {
                        Ok(erpx_commerce_server::public::record_source::read_record_source(
                            connection,
                            &company,
                            &row.source_id,
                        )
                        .await?
                        .map(|current| current.data().clone()))
                    };
                    let Some(view) = self.captured(read).await? else {
                        return Ok(None);
                    };
                    if !self
                        .capture_assignment_proven(connection, "commerce_order", &row.source_id)
                        .await?
                    {
                        return Ok(None);
                    }
                    Ok(Some(view))
                }
                "asset" => {
                    // TS double-read digest recheck: keep the owner
                    // snapshot wrapper so its SHA-256 image digest can
                    // be re-proven after the assignment plan read.
                    // Absent first read hides (404 collapse via the
                    // snapshot read); drift or an absent recheck fails
                    // with SOURCE_RECORD_CHANGED (409, propagates —
                    // only 403/404 collapse in visibleSourceRecord).
                    let Some(current) = scoped(
                        erpx_assets_server::public::record_source::read_record_source(
                            connection,
                            &company,
                            &row.source_id,
                        ),
                    )
                    .await?
                    else {
                        return Ok(None);
                    };
                    let source = current.data().clone();
                    if !in_selected_scope(
                        &self.actor,
                        source.branch_id.as_deref(),
                        source.department_id.as_deref(),
                    ) {
                        return Ok(None);
                    }
                    if !self
                        .capture_assignment_proven(connection, "asset", &row.source_id)
                        .await?
                    {
                        return Ok(None);
                    }
                    current.require_current(connection).await?;
                    Ok(Some(view_from_snapshot(&source)))
                }
                "maintenance_plan" | "maintenance_work" => {
                    let kind = SourceKind::parse(&row.source_kind)
                        .map_err(PgTransactionError::Business)?;
                    let read = async {
                        Ok(erpx_maintenance_server::public::record_source::read_record_source(
                            connection,
                            &company,
                            kind,
                            &row.source_id,
                        )
                        .await?
                        .map(|current| current.data().clone()))
                    };
                    let Some(view) = self.captured(read).await? else {
                        return Ok(None);
                    };
                    if !self
                        .capture_assignment_proven(connection, &row.source_kind, &row.source_id)
                        .await?
                    {
                        return Ok(None);
                    }
                    // Header re-proof behind the snapshot + assignment
                    // proofs (TS context compare; 409 propagates).
                    self.maintenance_work_context(connection).await?;
                    Ok(Some(view))
                }
                "support_ticket" => {
                    let scope = erpx_support_server::public::support_ticket_read::SupportReadScope {
                        company_id: company.clone(),
                        branch_id: self.actor.branch_id.clone(),
                        department_id: self.actor.department_id.clone(),
                        user_id: self.actor.user_id.clone(),
                        assignment_id: self.assignment_id.clone(),
                        role: self.role.clone(),
                        support_read: self.actor.has("support.read"),
                        records_read: self.actor.has("records.read"),
                        support_create: self.actor.has("support.create"),
                        support_work: self.actor.has("support.work"),
                        support_manage: self.actor.has("support.manage"),
                        commerce_read: self.actor.has("commerce.read"),
                    };
                    let Some(ticket) = scoped(
                        erpx_support_server::public::support_ticket_read::read_ticket_detail(
                            connection,
                            &scope,
                            &row.source_id,
                        ),
                    )
                    .await?
                    else {
                        return Ok(None);
                    };
                    // support.tickets history gate behind the detail
                    // proof (TS requirePurchase 403 collapses to hidden).
                    if !self.support_ticket_history(connection).await? {
                        return Ok(None);
                    }
                    let text = |key: &str| {
                        ticket
                            .get(key)
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned()
                    };
                    let opt = |key: &str| {
                        ticket
                            .get(key)
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned)
                    };
                    Ok(Some(SourceView {
                        kind: "support_ticket".into(),
                        id: text("id"),
                        version: ticket
                            .get("version")
                            .and_then(serde_json::Value::as_i64)
                            .unwrap_or_default(),
                        title: text("title"),
                        href: href_for("support_ticket", &row.source_id),
                        label: format!("Support ticket · {}", text("title")),
                        company_id: text("company_id"),
                        branch_id: opt("branch_id"),
                        department_id: opt("department_id"),
                        status: text("status"),
                    }))
                }
                "field_service_order" => {
                    erpx_field_service_server::public::source_record::lock_source_record(
                        connection,
                    )
                    .await?;
                    let read = async {
                        Ok(Some(
                            erpx_field_service_server::public::source_record::read_source_record(
                                connection,
                                &company,
                                self.actor.branch_id.as_deref(),
                                self.actor.department_id.as_deref(),
                                &row.source_id,
                            )
                            .await?
                            .data()
                            .clone(),
                        ))
                    };
                    let Some(source) = scoped(read).await? else {
                        return Ok(None);
                    };
                    Ok(Some(SourceView {
                        kind: "field_service_order".into(),
                        id: source.id.clone(),
                        version: source.version,
                        title: source.title.clone(),
                        href: href_for("field_service_order", &source.id),
                        label: format!("Field service order · {}", source.title),
                        company_id: source.company_id.clone(),
                        branch_id: Some(source.branch_id.clone()),
                        department_id: source.department_id.clone(),
                        status: source.status.clone(),
                    }))
                }
                "pos_sale" => {
                    let sale = RecordId::new(row.source_id.clone())
                        .map_err(PgTransactionError::Business)?;
                    let branch = match &self.actor.branch_id {
                        Some(value) => Some(
                            RecordId::new(value.clone()).map_err(PgTransactionError::Business)?,
                        ),
                        None => None,
                    };
                    let department = match &self.actor.department_id {
                        Some(value) => Some(
                            RecordId::new(value.clone()).map_err(PgTransactionError::Business)?,
                        ),
                        None => None,
                    };
                    let assignment = AssignmentId::new(self.assignment_id.clone())
                        .map_err(PgTransactionError::Business)?;
                    let user = UserId::new(self.actor.user_id.clone())
                        .map_err(PgTransactionError::Business)?;
                    let visible = erpx_pos_server::public::record_source::pos_sale_visible_for_assignment(
                        connection,
                        &sale,
                        erpx_pos_server::public::record_source::PosSaleReadScope {
                            company_id: &company,
                            branch_id: branch.as_ref(),
                            department_id: department.as_ref(),
                            assignment_id: &assignment,
                            user_id: &user,
                            role: &self.role,
                        },
                    )
                    .await?;
                    if !visible {
                        return Ok(None);
                    }
                    let read = async {
                        Ok(erpx_pos_server::public::record_source::read_record_source(
                            connection,
                            &company,
                            &row.source_id,
                        )
                        .await?
                        .map(|current| current.data().clone()))
                    };
                    let Some(view) = self.captured(read).await? else {
                        return Ok(None);
                    };
                    // pos.sales history gate behind the assignment +
                    // snapshot proofs (TS records-source read returns
                    // null on denial, collapsing to hidden).
                    if !self.pos_sale_history(connection).await? {
                        return Ok(None);
                    }
                    Ok(Some(view))
                }
                "pms_record" => {
                    let record = RecordId::new(row.source_id.clone())
                        .map_err(PgTransactionError::Business)?;
                    let user = UserId::new(self.actor.user_id.clone())
                        .map_err(PgTransactionError::Business)?;
                    let assignment = AssignmentId::new(self.assignment_id.clone())
                        .map_err(PgTransactionError::Business)?;
                    let visible = erpx_pms_server::public::record_source::pms_record_source_visible(
                        connection,
                        erpx_pms_server::public::record_source::PmsRecordVisible {
                            company: &company,
                            id: &record,
                            branch: self.actor.branch_id.as_deref(),
                            department: self.actor.department_id.as_deref(),
                            user: &user,
                            assignment: Some(&assignment),
                            can: |permission: &str| self.actor.has(permission),
                        },
                    )
                    .await?;
                    if !visible {
                        return Ok(None);
                    }
                    let Some(current) = scoped(
                        erpx_pms_server::public::record_source::read_record_source(
                            connection,
                            &company,
                            &row.source_id,
                        ),
                    )
                    .await?
                    else {
                        return Ok(None);
                    };
                    let source = current.data().clone();
                    if !in_selected_scope(
                        &self.actor,
                        source.branch_id.as_deref(),
                        source.department_id.as_deref(),
                    ) {
                        return Ok(None);
                    }
                    // pms.front-desk history gate behind the visibility
                    // + snapshot proofs (TS readablePmsSource returns
                    // null on denial, collapsing to hidden).
                    if !self.pms_record_history(connection).await? {
                        return Ok(None);
                    }
                    let mut view = view_from_snapshot(&source);
                    view.href = pms_href(&current.link(), &source.id);
                    Ok(Some(view))
                }
                _ => Ok(None),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PgOperationsSourceVisibility, encode_component, form_component, gate, href_for, label_for,
        pms_href, renumber, staff_task_purchase_is_project, staff_task_view, view_from_snapshot,
    };
    use erpx_pms_server::public::record_source::PmsRecordSourceLink;
    use erpx_platform_shared_server::public::record_source_contract::{SourceKind, SourceRecord};
    use crate::domain::queue_read::OperationsReadActor;
    use crate::domain::staff_tasks::TaskRow;

    fn actor(permissions: &[&str], modules: &[&str], department: Option<&str>) -> OperationsReadActor {
        OperationsReadActor {
            user_id: "user".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: department.map(str::to_owned),
            permissions: permissions.iter().map(|v| (*v).to_owned()).collect(),
            modules: modules.iter().map(|v| (*v).to_owned()).collect(),
            expires_at: 10_000,
        }
    }

    #[test]
    fn gates_match_visible_source_record_permissions_modules_and_department_rules() {
        let full = actor(
            &["records.read", "commerce.read", "pos.read", "pms.read"],
            &["operations", "assets", "field_service", "maintenance"],
            None,
        );
        for kind in [
            "staff_task",
            "commerce_order",
            "support_ticket",
            "field_service_order",
            "pos_sale",
            "pms_record",
            "asset",
            "maintenance_plan",
            "maintenance_work",
        ] {
            assert!(gate(&full, kind), "{kind} must pass with full grants");
        }
        assert!(!gate(&full, "unknown_kind"));

        // Missing the per-kind permission hides regardless of modules.
        let no_records = actor(&["commerce.read"], &["assets"], None);
        assert!(!gate(&no_records, "staff_task"));
        assert!(!gate(&no_records, "asset"));
        assert!(!gate(&no_records, "field_service_order"));
        assert!(!gate(&no_records, "maintenance_work"));
        // support_ticket has no application-layer permission gate.
        assert!(gate(&no_records, "support_ticket"));

        // Missing the owning module hides module-gated kinds.
        let no_module = actor(&["records.read"], &["operations"], None);
        assert!(!gate(&no_module, "asset"));
        assert!(!gate(&no_module, "field_service_order"));
        assert!(!gate(&no_module, "maintenance_plan"));
        assert!(gate(&no_module, "staff_task"));

        // Department-selected actors never resolve pos_sale / pms_record.
        let department = actor(
            &["pos.read", "pms.read", "records.read"],
            &["operations"],
            Some("department"),
        );
        assert!(!gate(&department, "pos_sale"));
        assert!(!gate(&department, "pms_record"));
        assert!(gate(&department, "staff_task"));
    }

    #[test]
    fn renumber_rewrites_placeholders_in_bind_order() {
        assert_eq!(renumber("a=? AND b=?::text"), "a=$1 AND b=$2::text");
        assert_eq!(renumber("no binds"), "no binds");
    }

    #[test]
    fn staff_task_purchase_branch_uses_actual_project_id() {
        // TS wrapper selection: actual project_id chooses the projects
        // foundation; ordinary/routine tasks keep the work capabilities.
        let mut task = TaskRow {
            id: "task-1".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            title: "Task".into(),
            description: String::new(),
            creator_user_id: "maker".into(),
            assignee_user_id: "user".into(),
            due_at: None,
            project_id: None,
            source_post_id: None,
            start_approvers_json: "[]".into(),
            completion_approvers_json: "[]".into(),
            state: "ready".into(),
            blocked_reason: None,
            revision: 1,
            version: 1,
            template_id: None,
            template_version: None,
            schedule_id: None,
            occurrence_at: None,
            completion_note: String::new(),
            active_delegation_id: None,
            active_delegate_user_id: None,
            active_delegate_name: None,
            active_delegate_expires_at: None,
            active_delegate_reason: None,
            active_delegate_version: None,
            created_at: 0,
            updated_at: 0,
        };
        assert!(!staff_task_purchase_is_project(&task));
        task.project_id = Some("project-1".into());
        assert!(staff_task_purchase_is_project(&task));
    }

    #[test]
    fn staff_task_href_is_uri_encoded_and_label_matches_source_record_policy() {
        assert_eq!(encode_component("task-1"), "task-1");
        assert_eq!(encode_component("a/b c?d"), "a%2Fb%20c%3Fd");
        assert_eq!(encode_component("é"), "%C3%A9");
        let task = TaskRow {
            id: "task 1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            title: "Visible task".into(),
            description: String::new(),
            creator_user_id: "maker".into(),
            assignee_user_id: "user".into(),
            due_at: None,
            project_id: None,
            source_post_id: None,
            start_approvers_json: "[]".into(),
            completion_approvers_json: "[]".into(),
            state: "ready".into(),
            blocked_reason: None,
            revision: 1,
            version: 3,
            template_id: None,
            template_version: None,
            schedule_id: None,
            occurrence_at: None,
            completion_note: String::new(),
            active_delegation_id: None,
            active_delegate_user_id: None,
            active_delegate_name: None,
            active_delegate_expires_at: None,
            active_delegate_reason: None,
            active_delegate_version: None,
            created_at: 0,
            updated_at: 0,
        };
        let view = staff_task_view(&task);
        assert_eq!(view.kind, "staff_task");
        assert_eq!(view.href, "/staff-tasks/task%201");
        assert_eq!(view.label, "Task · Visible task");
        assert_eq!(view.version, 3);
        assert_eq!(view.status, "ready");
        // Constructor keeps the actor/assignment/role/now snapshot for lending.
        let port = PgOperationsSourceVisibility::new(
            &actor(&["records.read"], &["operations"], None),
            "assignment-1",
            "agent-role",
            42,
        );
        assert_eq!(port.assignment_id, "assignment-1");
        assert_eq!(port.role, "agent-role");
        assert_eq!(port.now, 42);
    }

    #[test]
    fn owner_snapshot_hrefs_and_labels_match_source_owners() {
        for (kind, href, label) in [
            ("commerce_order", "/commerce/orders/o-1", "Commerce order"),
            ("support_ticket", "/support/t-1", "Support ticket"),
            ("field_service_order", "/field-service/f-1", "Field service order"),
            ("pos_sale", "/pos?sale=s-1", "Pos sale"),
            ("asset", "/assets/a-1", "Asset"),
            ("maintenance_plan", "/maintenance/plans/p-1", "Preventive maintenance"),
            ("maintenance_work", "/maintenance/w-1", "Maintenance work"),
            ("pms_record", "/pms?record=r-1", "Hotel work"),
            ("staff_task", "/records/t-1", "Task"),
        ] {
            let id = href.rsplit('/').next().unwrap_or(href);
            let id = id.split('=').last().unwrap_or(id);
            assert_eq!(href_for(kind, id), href, "{kind} href");
            assert_eq!(label_for(kind), label, "{kind} label");
        }
        let snapshot = SourceRecord {
            kind: SourceKind::CommerceOrder,
            id: "order-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            version: 4,
            title: "SO-1".into(),
            status: "confirmed".into(),
        };
        let view = view_from_snapshot(&snapshot);
        assert_eq!(view.kind, "commerce_order");
        assert_eq!(view.href, "/commerce/orders/order-1");
        assert_eq!(view.label, "Commerce order · SO-1");
        assert_eq!(view.version, 4);
        assert_eq!(view.branch_id.as_deref(), Some("branch"));
    }

    fn pms_link(kind: &str, property_id: &str, guest: Option<&str>) -> PmsRecordSourceLink {
        PmsRecordSourceLink {
            kind: kind.into(),
            property_id: property_id.into(),
            property_name: "Hotel One".into(),
            guest_account_id: guest.map(str::to_owned),
        }
    }

    #[test]
    fn pms_href_matches_ts_source_link_sections_params_and_form_encoding() {
        // Form encoding (URLSearchParams): space→+, ! ~ ' ( ) escaped,
        // '*' literal, delimiters/UTF-8 percent-encoded.
        assert_eq!(form_component("a b"), "a+b");
        assert_eq!(form_component("!~*'()"), "%21%7E*%27%28%29");
        assert_eq!(form_component("a/b?c=d&e"), "a%2Fb%3Fc%3Dd%26e");
        assert_eq!(form_component("%20"), "%2520");
        assert_eq!(form_component("é"), "%C3%A9");

        // Section by inner kind; property/record always present first.
        assert_eq!(
            pms_href(&pms_link("stay", "prop-1", None), "stay-1"),
            "/pms/front-desk?property=prop-1&record=stay-1"
        );
        assert_eq!(
            pms_href(&pms_link("reservation", "prop-1", Some("guest-1")), "res-1"),
            "/pms/reservations?property=prop-1&record=res-1&guestAccount=guest-1"
        );
        assert_eq!(
            pms_href(&pms_link("room", "prop-1", None), "room-1"),
            "/pms/housekeeping?property=prop-1&record=room-1"
        );
        assert_eq!(
            pms_href(&pms_link("block", "prop-1", None), "block-1"),
            "/pms/housekeeping?property=prop-1&record=block-1"
        );
        assert_eq!(
            pms_href(&pms_link("shift", "prop-1", None), "shift-1"),
            "/pms/cashier?property=prop-1&record=shift-1"
        );
        assert_eq!(
            pms_href(&pms_link("night", "prop-1", None), "night-1"),
            "/pms/night-audit?property=prop-1&record=night-1"
        );

        // guest_account self-maps (overrides any linked guest), task adds
        // &task=, transfer/refund queue=approval, correction corrections.
        assert_eq!(
            pms_href(&pms_link("guest_account", "prop-1", Some("other")), "folio-1"),
            "/pms/guest-accounts?property=prop-1&record=folio-1&guestAccount=folio-1"
        );
        assert_eq!(
            pms_href(&pms_link("task", "prop-1", None), "task-1"),
            "/pms/housekeeping?property=prop-1&record=task-1&task=task-1"
        );
        assert_eq!(
            pms_href(&pms_link("transfer", "prop-1", Some("folio-1")), "tr-1"),
            "/pms/guest-accounts?property=prop-1&record=tr-1&guestAccount=folio-1&queue=approval"
        );
        assert_eq!(
            pms_href(&pms_link("refund", "prop-1", None), "ref-1"),
            "/pms/guest-accounts?property=prop-1&record=ref-1&queue=approval"
        );
        assert_eq!(
            pms_href(&pms_link("correction", "prop-1", Some("folio-1")), "cor-1"),
            "/pms/guest-accounts?property=prop-1&record=cor-1&guestAccount=folio-1&queue=corrections"
        );
        // Unknown inner kinds fall to guest-accounts (TS else branch);
        // empty linked guest is omitted; ids are form-encoded.
        assert_eq!(
            pms_href(&pms_link("mystery", "prop 1", Some("")), "rec 1"),
            "/pms/guest-accounts?property=prop+1&record=rec+1"
        );
    }

    struct FakePostWitness;

    impl crate::application::queue_read::OperationsReadablePost for FakePostWitness {
        fn readable_post<'a>(
            &'a mut self,
            _unit: Option<&'a mut sqlx::PgConnection>,
            _actor: &'a crate::domain::staff_tasks::StaffTaskActor,
            _post_id: &'a str,
        ) -> crate::application::queue_read::OperationsReadFuture<
            'a,
            Option<()>,
            erpx_platform_shared_server::public::BusinessError,
        > {
            Box::pin(async move { Ok(Some(())) })
        }
    }

    #[test]
    fn readable_post_delegate_is_additive_and_optional() {
        let read_actor = actor(&["records.read"], &["operations"], None);
        let plain = PgOperationsSourceVisibility::new(&read_actor, "assignment-1", "ops_agent", 1);
        assert!(plain.readable_post.is_none());
        let bound =
            PgOperationsSourceVisibility::new(&read_actor, "assignment-1", "ops_agent", 1)
                .with_readable_post(FakePostWitness);
        assert!(bound.readable_post.is_some());
    }
}
