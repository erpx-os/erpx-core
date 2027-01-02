//! Owner-local `CalendarHttpBackend` for the calendar GET router and
//! `CalendarPostBackend` for the announcement (Slice 1),
//! appointment-invitation (Slice 2), appointment-lifecycle
//! (Slice 3) and preparation-task / roster-shift (Slice 4) POST
//! routers. Slice 4 `task.plan`/`task.complete` dispatch direct
//! in people-disabled mode and run the people-preparation
//! purchase boundary in non-disabled people modes;
//! `task.reschedule` runs plain in all modes; `shift.reschedule`
//! runs the roster purchase boundary in non-disabled people modes.
//!
//! Composition supplies the actor port and the Holding pool; this adapter
//! owns only the sequencing, mirroring the push-session backend
//! (`crate::adapters::push_session_backend`):
//! - actor resolution through [`CalendarActorPort`] (the router never mints
//!   an actor); an empty company/user actor is `UNAUTHENTICATED` (401) and
//!   a port that pins a Holding company rejects a foreign actor as
//!   `CALENDAR_COMPANY_FORBIDDEN` (403), both before any pool use;
//! - one Holding unit on the pool. GET reads dispatch through
//!   `CalendarService::read`, which invokes the connection-scoped
//!   `calendar_read_dispatch` below over the `wp_cal_read_*` layer kinds
//!   (OC222, OC328); the fail-closed actor/pool gates still run before
//!   any row, so an unwired backend never returns partial calendar data.
//!
//! Binding map for the lead mount (one per registered Holding target):
//! - `actors`: [`crate::adapters::calendar_actor::SessionCalendarActorPort`]
//!   over `HoldingCalendarIdentityPort` for real session resolution, or
//!   `HeaderCalendarActorPort` when the gateway forwards verified context
//!   headers. Default: [`UnavailableCalendarActorPort`] (fail closed).
//! - `pool`: the Holding `DatabasePool` composition already opens for the
//!   sibling collaboration routers (no new pool).
//! - `clock`: the composition clock port; [`Self::fail_closed`] carries a
//!   system clock because no read is served before actor + pool exist.
use crate::adapters::calendar_http::{
    CALENDAR_LAYERS, CalendarHttpBackend, CalendarHttpFuture, CalendarHttpReadRequest,
};
use crate::adapters::calendar_post_http::{
    CalendarPostBackend, CalendarPostFuture, CalendarPostReply, CalendarPostRequest,
};
use crate::adapters::calendar_read_pg::{
    CalendarReadPg, execute_calendar_read,
};
use crate::adapters::calendar_write_pg::{
    CalendarWritePg, announcement_authority, announcement_image, announcement_version,
    appointment_authority, appointment_exists, appointment_image, appointment_version,
    calendar_receipt_exists, command_receipt_prior, invited_attendee_exists,
    lock_calendar_manual_sources, organizer_person_exists, reminder_authorization_insert,
    reminder_recipient, reminder_recipients, require_actor_scope, require_manual_release,
    require_roster_assignment_authority, role_manage_allowed, role_publish_allowed,
    set_constraints_immediate,
};
use crate::adapters::calendar_task_ports::{
    preparation_permission, preparation_source_on, preparation_task_on, require_people_current_on,
};
use crate::adapters::push_session_backend::SystemPushClock;
use crate::application::calendar::{
    CalendarActor, CalendarService, CalendarTaskPorts, bangkok_today, data_unavailable,
    descendants, CalendarHttpReadReply, CalendarNode, CalendarQueryInput, CalendarReadCommand,
    CalendarReadKind, READ_60, READ_61, READ_62, READ_63, READ_64, READ_68, READ_69, READ_70,
    READ_71, READ_72, READ_73, READ_74, READ_75, READ_76, READ_77, READ_78, READ_79, READ_80,
    READ_81, READ_82, READ_83, READ_84, READ_85, READ_86, READ_87, READ_88, READ_89, READ_90,
    READ_91, READ_92, READ_93, READ_94, READ_95, READ_96, READ_97, READ_98, READ_99, READ_100,
    READ_101, READ_102, READ_103, READ_104, READ_105, READ_107, READ_108, READ_109, READ_110,
    READ_111, READ_112, READ_113, READ_114, READ_121, READ_122, READ_123, READ_124, READ_125,
    READ_126, READ_127, READ_128, READ_129, READ_130, READ_131, READ_132, READ_133, READ_134,
    READ_135, READ_136, READ_137, READ_138, READ_139, READ_140,
};
use crate::domain::calendar_command::{
    CalendarCommandKind, CalendarCommandReceipt, ChangeScope,
};
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_identity_access_server::public::control_read_plan::{
    QueuedAccountAuthority, QueuedWorkAuthority, queued_assignment_version,
    require_queued_account_authority_pre_version,
};
use erpx_identity_access_server::public::queued_iam_authority::{
    CapturedIamAuthority, CurrentIamAuthority, QueuedIamAuthority, require_queued_iam_authority,
};
use erpx_commercial_server::public::purchase_command_boundary::{
    PurchaseCommandBoundary, PurchaseCommandScope,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::sync::Arc;

pub(crate) fn unavailable() -> BusinessError {
    data_unavailable()
}

pub(crate) fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

pub(crate) fn company_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CALENDAR_COMPANY_FORBIDDEN",
        "This work company is not in this Holding.",
    )
}

pub(crate) fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CALENDAR_ACTOR_CONFIGURATION_INVALID",
        "Use an exact registered Holding host, slug and company.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Actor/session resolution port (TS `requireWorkContext`). Every default
/// fails closed: no actor is ever invented.
pub trait CalendarActorPort: Send + Sync {
    fn work_actor<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> CalendarHttpFuture<'a, CalendarActor> {
        Box::pin(async { Err(unavailable()) })
    }

    /// Holding company binding, when the port resolves one. `Some` enables
    /// the cross-company guard; `None` means the port already bound the
    /// actor to this Holding (the `requireWorkContext` contract).
    fn holding_company_id<'a>(
        &'a self,
        _holding_slug: &'a str,
    ) -> CalendarHttpFuture<'a, Option<String>> {
        Box::pin(async { Ok(None) })
    }
}

/// Fail-closed actor port: the trait defaults, verbatim.
pub struct UnavailableCalendarActorPort;

impl CalendarActorPort for UnavailableCalendarActorPort {}

fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CALENDAR_TRANSACTION_REQUIRED",
        "Calendar requires its complete owned Holding transaction.",
    )
}

/// Retained `PEOPLE_TRANSACTION_REQUIRED` from the TS people
/// purchase transaction guard (`people-purchases.ts:79`).
fn people_transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_TRANSACTION_REQUIRED",
        "People requires its owned Holding transaction.",
    )
}

/// Retained `ROSTER_TRANSACTION_REQUIRED` from the TS roster purchase
/// transaction guard.
fn roster_transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ROSTER_TRANSACTION_REQUIRED",
        "Roster changes require PostgreSQL transactions.",
    )
}

/// Retained `appsPackageEnforcementMode` resolution
/// (`development-package-enforcement.ts`): an unset value defaults to
/// disabled, an unknown value fails closed with the configuration
/// code, and any non-disabled mode requires the local environment.
/// Environment-free core, kept separate so the table can be pinned
/// without mutating the process environment (the `inbox_finance`
/// sibling pattern).
fn mode_for(
    raw_mode: Option<&str>,
    environment: Option<&str>,
) -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match raw_mode.unwrap_or("disabled") {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled && environment != Some("local") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

#[cfg(test)]
fn apps_mode_for(
    raw_mode: Option<&str>,
    environment: Option<&str>,
) -> Result<PackageEnforcementMode, BusinessError> {
    mode_for(raw_mode, environment)
}

fn env_mode(key: &str) -> Result<PackageEnforcementMode, BusinessError> {
    mode_for(
        std::env::var(key).ok().as_deref(),
        std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
    )
}

fn apps_enforcement_mode() -> Result<PackageEnforcementMode, BusinessError> {
    env_mode("ERPX_APPS_PACKAGE_ENFORCEMENT")
}

/// Retained `peoplePackageEnforcementMode` resolution: the TS roster
/// purchase transaction reads people mode independently of apps mode.
fn people_enforcement_mode() -> Result<PackageEnforcementMode, BusinessError> {
    env_mode("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")
}

/// Owner-local calendar backend. Compose with [`Self::new`] and real ports,
/// or [`Self::fail_closed`] until the lead wires the Holding pool. GET
/// reads dispatch through [`CalendarService::read`] over the
/// connection-scoped dispatch below; this adapter keeps pool and
/// transaction ownership.
///
/// For POST, compose additionally with [`Self::with_purchase_holding`]
/// (the registered Holding id, supplied by the lead mount) so the
/// manual purchase boundary can attach; without it, any non-disabled
/// enforcement mode fails closed `CALENDAR_TRANSACTION_REQUIRED`.
pub struct CalendarBackend {
    pool: Option<DatabasePool>,
    actors: Arc<dyn CalendarActorPort>,
    clock: Arc<dyn Clock + Send + Sync>,
    holding_id: Option<HoldingId>,
    enforcement: Option<PackageEnforcementMode>,
    task_ports: Option<Arc<dyn CalendarTaskPorts>>,
}

impl CalendarBackend {
    pub fn new(
        pool: DatabasePool,
        actors: Arc<dyn CalendarActorPort>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            pool: Some(pool),
            actors,
            clock,
            holding_id: None,
            enforcement: None,
            task_ports: None,
        }
    }

    /// No pool and no actor port: every read fails closed before any row.
    pub fn fail_closed() -> Self {
        Self {
            pool: None,
            actors: Arc::new(UnavailableCalendarActorPort),
            clock: Arc::new(SystemPushClock),
            holding_id: None,
            enforcement: None,
            task_ports: None,
        }
    }

    /// Bind the Slice 4 owner ports (retirement clearance,
    /// attachment binding, roster reschedule) the composition root
    /// supplies over the Holding pool. Unbound, clearance task
    /// branches and shift reschedules fail closed unavailable.
    pub fn with_task_ports(mut self, ports: Arc<dyn CalendarTaskPorts>) -> Self {
        self.task_ports = Some(ports);
        self
    }

    /// Bind the registered Holding id the purchase boundary attaches
    /// to. Composition supplies it per Holding target at mount time.
    pub fn with_purchase_holding(mut self, holding_id: HoldingId) -> Self {
        self.holding_id = Some(holding_id);
        self
    }

    /// Pin the enforcement mode instead of resolving
    /// `ERPX_APPS_PACKAGE_ENFORCEMENT` (and, for roster writes,
    /// `ERPX_PEOPLE_PACKAGE_ENFORCEMENT`) per write.
    pub fn with_enforcement_mode(mut self, mode: PackageEnforcementMode) -> Self {
        self.enforcement = Some(mode);
        self
    }

    fn resolve_purchase_mode(&self) -> Result<PackageEnforcementMode, BusinessError> {
        // A pinned mode is the binder's explicit choice (the sibling
        // `inbox_*` target pattern); only the environment-resolved
        // path carries the local-environment requirement.
        match self.enforcement {
            Some(mode) => Ok(mode),
            None => apps_enforcement_mode(),
        }
    }

    /// Roster writes resolve people mode, mirroring the TS roster
    /// purchase transaction; a pinned mode is the binder's explicit
    /// choice for both resolutions.
    fn resolve_roster_mode(&self) -> Result<PackageEnforcementMode, BusinessError> {
        match self.enforcement {
            Some(mode) => Ok(mode),
            None => people_enforcement_mode(),
        }
    }

    fn require_pool(&self) -> Result<DatabasePool, BusinessError> {
        self.pool.clone().ok_or_else(unavailable)
    }

    async fn resolve_actor(
        &self,
        headers: &HeaderMap,
        host: &str,
        holding_slug: &str,
    ) -> Result<CalendarActor, BusinessError> {
        let actor = self.actors.work_actor(headers, host, holding_slug).await?;
        if !actor.valid() {
            return Err(unauthenticated());
        }
        if let Some(holding_company) = self.actors.holding_company_id(holding_slug).await?
            && holding_company != actor.company_id
        {
            return Err(company_forbidden());
        }
        Ok(actor)
    }
}

impl CalendarHttpBackend for CalendarBackend {
    fn read<'a>(
        &'a self,
        request: CalendarHttpReadRequest<'a>,
    ) -> CalendarHttpFuture<'a, CalendarHttpReadReply> {
        Box::pin(async move {
            let actor = self
                .resolve_actor(request.headers, request.host, request.holding_slug)
                .await?;
            let pool = self.require_pool()?;
            let kind = request.kind.clone();
            let clock = self.clock.clone();
            let pinned = self.enforcement;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let clock = clock.clone();
                    let kind = kind.clone();
                    Box::pin(async move {
                        let mut service = CalendarService::new(connection, actor, clock.clone()).with_ports(Arc::new(CalendarReadPg), Arc::new(CalendarWritePg));
                        service
                            .read(kind, move |connection, actor, kind, clock| {
                                Box::pin(async move {
                                    calendar_read_dispatch(connection, actor, kind, clock, pinned)
                                        .await
                                })
                            })
                            .await
                            .map_err(PgTransactionError::from)
                    })
                })
                .await
                .map_err(business)
        })
    }
}

/// Catalogued built-in roles per permission (permission-catalog.generated,
/// OC167 table). Unknown permissions have no definition and always deny.
fn builtin_roles(permission: &str) -> &'static [&'static str] {
    match permission {
        "support.read" => &["holding_owner", "support_agent", "support_manager", "sales_operator", "sales_manager"],
        "records.read" => &[
            "holding_owner", "support_agent", "support_manager", "quality_inspector",
            "quality_manager", "legal_counsel", "legal_manager", "legal_requester",
            "executive_author", "pms_reservation", "pms_frontdesk", "pms_cashier",
            "pms_housekeeping", "pms_supervisor", "pms_maintenance", "pms_night_auditor",
            "pms_manager", "pos_cashier", "pos_server", "pos_kitchen", "pos_manager", "it_admin",
            "employee", "people_manager", "hr_admin", "payroll_preparer", "payroll_approver",
            "finance_preparer", "finance_approver", "treasury", "sales_operator", "sales_manager",
            "purchasing_operator", "purchasing_manager", "warehouse_manager",
            "operations_manager", "auditor",
        ],
        "commerce.read" => &[
            "holding_owner", "finance_preparer", "finance_approver", "treasury", "auditor",
            "sales_manager", "sales_operator", "purchasing_manager", "purchasing_operator",
            "warehouse_manager", "operations_manager",
        ],
        "finance.read" => &["holding_owner", "finance_preparer", "finance_approver", "treasury", "auditor"],
        "inventory.read" => &[
            "holding_owner", "warehouse_manager", "operations_manager", "finance_preparer",
            "finance_approver", "treasury", "auditor",
        ],
        "quality.read" => &[
            "holding_owner", "warehouse_manager", "operations_manager", "quality_inspector",
            "quality_manager", "auditor",
        ],
        "legal.read" => &["holding_owner", "legal_counsel", "legal_manager", "legal_requester"],
        "legal.manage" => &["holding_owner", "legal_manager"],
        "roster.read" | "roster.manage" | "roster.approve" | "calendar.availability.read"
        | "calendar.appointments.manage" | "calendar.announcements.publish" => {
            &["holding_owner", "hr_admin", "people_manager", "operations_manager"]
        }
        "people.manage" => &["holding_owner", "hr_admin", "people_manager"],
        "iam.directory.manage" => &["holding_owner", "it_admin"],
        "organization.manage" => &["holding_owner", "hr_admin"],
        "payroll.prepare" => &["holding_owner", "hr_admin", "payroll_preparer"],
        "finance.write" => &["holding_owner", "finance_preparer", "finance_approver", "treasury"],
        _ => &[],
    }
}

fn permitted_scopes(permission: &str) -> Option<&'static [&'static str]> {
    match permission {
        "inventory.read" | "quality.read" => Some(&["holding", "branch"]),
        "iam.directory.manage" => Some(&["holding"]),
        _ => None,
    }
}

/// Retained `hasPermission` over the local actor snapshot, generalized
/// from the service helper to the catalog table for every layer gate.
/// The empty snapshot follows the existing service convention (built-in
/// roles); a non-empty snapshot decides alone.
fn has_permission(actor: &CalendarActor, permission: &str) -> bool {
    let roles = builtin_roles(permission);
    if roles.is_empty() {
        return false;
    }
    if let Some(scopes) = permitted_scopes(permission)
        && let Some(scope) = &actor.assignment_scope
        && !scopes.contains(&scope.as_str())
    {
        return false;
    }
    if actor.permissions.iter().any(|value| value == permission) {
        return true;
    }
    if !actor.permissions.is_empty() {
        return false;
    }
    actor
        .role
        .as_deref()
        .is_some_and(|role| roles.contains(&role))
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days.saturating_add(719_468);
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

fn parse_ymd(date: &str) -> (i64, u32, u32) {
    let mut parts = date.split('-');
    (
        parts.next().and_then(|v| v.parse().ok()).unwrap_or(1970),
        parts.next().and_then(|v| v.parse().ok()).unwrap_or(1),
        parts.next().and_then(|v| v.parse().ok()).unwrap_or(1),
    )
}

fn fmt_ymd(year: i64, month: u32, day: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

fn add_days(date: &str, days: i64) -> String {
    let (y, m, d) = parse_ymd(date);
    let (y, m, d) = civil_from_days(days_from_civil(y, m, d) + days);
    fmt_ymd(y, m, d)
}

fn weekday_mon1(date: &str) -> i64 {
    let (y, m, d) = parse_ymd(date);
    let js = (days_from_civil(y, m, d) + 4).rem_euclid(7);
    if js == 0 { 7 } else { js }
}

fn roster_monday(date: &str) -> String {
    add_days(date, -(weekday_mon1(date) - 1))
}

fn calendar_range(date: &str, view: &str) -> (String, String) {
    let from = match view {
        "week" => roster_monday(date),
        "month" => format!("{}-01", &date[..7.min(date.len())]),
        _ => date.to_owned(),
    };
    let to = match view {
        "month" => {
            let (y, m, _) = parse_ymd(&from);
            if m == 12 {
                fmt_ymd(y + 1, 1, 1)
            } else {
                fmt_ymd(y, m + 1, 1)
            }
        }
        "week" => add_days(&from, 7),
        "day" => add_days(&from, 1),
        _ => add_days(&from, 30),
    };
    (from, to)
}

fn local_minutes(local: &str) -> i64 {
    let (y, m, d) = parse_ymd(&local[..10.min(local.len())]);
    let hh: i64 = local.get(11..13).and_then(|v| v.parse().ok()).unwrap_or(0);
    let mm: i64 = local.get(14..16).and_then(|v| v.parse().ok()).unwrap_or(0);
    days_from_civil(y, m, d) * 1440 + hh * 60 + mm
}

fn add_local_minutes(local: &str, minutes: i64) -> String {
    let total = local_minutes(local) + minutes;
    let (y, m, d) = civil_from_days(total.div_euclid(1440));
    let rem = total.rem_euclid(1440);
    format!("{}T{:02}:{:02}", fmt_ymd(y, m, d), rem / 60, rem % 60)
}

fn sv(value: &str) -> Value {
    json!(value)
}

fn ov(value: &Option<String>) -> Value {
    match value {
        Some(text) => json!(text),
        None => Value::Null,
    }
}

fn id_list(ids: &[String]) -> Value {
    json!(ids)
}

fn gs(row: &Value, key: &str) -> String {
    row.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn go(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn gn(row: &Value, key: &str) -> i64 {
    row.get(key).and_then(Value::as_i64).unwrap_or(0)
}

fn gon(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn gb(row: &Value, key: &str) -> bool {
    row.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// `[company, branch, branch, department, department, assignment, user, role]`.
fn scope8(actor: &CalendarActor) -> Vec<Value> {
    vec![
        sv(&actor.company_id),
        ov(&actor.branch_id),
        ov(&actor.branch_id),
        ov(&actor.department_id),
        ov(&actor.department_id),
        ov(&actor.assignment_id),
        sv(&actor.user_id),
        ov(&actor.role),
    ]
}

async fn exec(
    connection: &mut PgConnection,
    company: &str,
    kind: &'static str,
    values: Vec<Value>,
) -> Result<Value, BusinessError> {
    let command = CalendarReadCommand {
        kind,
        values: &values,
        company_id: company,
    };
    execute_calendar_read(connection, &command).await
}

async fn exec_rows(
    connection: &mut PgConnection,
    company: &str,
    kind: &'static str,
    values: Vec<Value>,
) -> Result<Vec<Value>, BusinessError> {
    match exec(connection, company, kind, values).await? {
        Value::Array(rows) => Ok(rows),
        _ => Ok(Vec::new()),
    }
}

async fn local_at(
    connection: &mut PgConnection,
    company: &str,
    instant_ms: i64,
    timezone: &str,
) -> Result<String, BusinessError> {
    let row = exec(connection, company, READ_140, vec![json!(instant_ms), sv(timezone)]).await?;
    Ok(gs(&row, "local"))
}

async fn instants(
    connection: &mut PgConnection,
    company: &str,
    start_local: &str,
    timezone: &str,
    end_local: &str,
) -> Result<(i64, i64), BusinessError> {
    let row = exec(
        connection,
        company,
        READ_68,
        vec![sv(start_local), sv(timezone), sv(end_local), sv(timezone)],
    )
    .await?;
    Ok((gn(&row, "from_ms"), gn(&row, "to_ms")))
}

#[derive(Clone, Debug)]
struct ManualAccess {
    new_work: bool,
    settle_existing: bool,
    history: bool,
    revision: String,
}

impl ManualAccess {
    fn to_json(&self) -> Value {
        json!({
            "newWork": self.new_work,
            "settleExisting": self.settle_existing,
            "history": self.history,
            "revision": self.revision,
        })
    }
}

async fn capability_access(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    capability: &str,
    mode: PackageEnforcementMode,
    now: i64,
) -> Result<ManualAccess, BusinessError> {
    let catalogue = current_package_catalogue()?;
    let company = CompanyId::new(actor.company_id.clone())?;
    let mut reader = PgCapabilityDecisionReader::new(company, &mut *connection, &catalogue);
    let access = reader
        .access(capability, mode, TimestampMillis::new(now))
        .await
        .map_err(business)?;
    Ok(ManualAccess {
        new_work: access.new_work,
        settle_existing: access.settle_existing,
        history: access.history,
        revision: access.revision,
    })
}

async fn capability_require_history(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    capability: &str,
    mode: PackageEnforcementMode,
    now: i64,
) -> Result<(), BusinessError> {
    let catalogue = current_package_catalogue()?;
    let company = CompanyId::new(actor.company_id.clone())?;
    let mut reader = PgCapabilityDecisionReader::new(company, &mut *connection, &catalogue);
    reader
        .require(capability, CapabilityPurpose::History, mode, TimestampMillis::new(now))
        .await
        .map_err(business)
        .map(|_| ())
}

/// Completed retained access for the GET dispatch (OC222): the service
/// shape (`nodes`/`scope_ids`, beta + node-limit gates) plus staff,
/// derived permission flags and manual purchase controls. Write-path
/// callers keep using the service shape untouched.
struct LocalAccess {
    nodes: Vec<CalendarNode>,
    scope_ids: Vec<String>,
    roster_ids: Vec<String>,
    people_ids: Vec<String>,
    availability: bool,
    roster_reader: bool,
    lifecycle_reader: bool,
    team_default: bool,
    staff_person_id: Option<String>,
    manual: Option<ManualAccess>,
}

impl LocalAccess {
    fn within_scope(&self, branch: Option<&str>, department: Option<&str>, company: &str) -> bool {
        let target = department.or(branch).unwrap_or(company);
        self.scope_ids.iter().any(|id| id == target)
    }
}

async fn build_access(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    clock: &Arc<dyn Clock + Send + Sync>,
    pinned: Option<PackageEnforcementMode>,
    with_manual: bool,
) -> Result<LocalAccess, BusinessError> {
    let now = clock.now().get();
    let base = {
        let mut service = CalendarService::new(&mut *connection, actor.clone(), clock.clone()).with_ports(Arc::new(CalendarReadPg), Arc::new(CalendarWritePg));
        service.access().await?
    };
    let staff_rows = exec_rows(
        connection,
        &actor.company_id,
        READ_70,
        vec![sv(&actor.company_id), json!(now), json!(now), sv(&actor.user_id)],
    )
    .await?;
    let staff = if staff_rows.len() == 1 {
        Some(&staff_rows[0])
    } else {
        None
    };
    let staff_person_id = staff.map(|row| gs(row, "person_id"));
    let staff_department_id = staff.and_then(|row| go(row, "department_id"));
    let roster_reader = ["roster.read", "roster.manage", "roster.approve"]
        .iter()
        .any(|perm| has_permission(actor, perm));
    let availability = has_permission(actor, "calendar.availability.read");
    let lifecycle_reader = ["people.manage", "iam.directory.manage"]
        .iter()
        .any(|perm| has_permission(actor, perm));
    let own: Vec<String> = match &staff_department_id {
        Some(dept) if base.scope_ids.contains(dept) => vec![dept.clone()],
        _ => Vec::new(),
    };
    let manual = if with_manual {
        let mode = match pinned {
            Some(mode) => mode,
            None => apps_enforcement_mode()?,
        };
        if mode == PackageEnforcementMode::Disabled {
            None
        } else {
            require_actor_scope(
                connection,
                actor,
                &actor.company_id,
                actor.branch_id.as_deref(),
                actor.department_id.as_deref(),
            )
            .await
            .map_err(business)?;
            let access =
                capability_access(connection, actor, "work.calendar", mode, now).await?;
            require_manual_release(connection, &actor.company_id)
                .await
                .map_err(business)?;
            // The retained release plan answers TRUE for every Company.
            Some(ManualAccess {
                new_work: access.new_work,
                settle_existing: access.settle_existing,
                history: access.history,
                revision: access.revision,
            })
        }
    } else {
        None
    };
    Ok(LocalAccess {
        roster_ids: if roster_reader {
            base.scope_ids.clone()
        } else {
            own.clone()
        },
        people_ids: if availability
            || roster_reader
            || lifecycle_reader
            || has_permission(actor, "calendar.appointments.manage")
        {
            base.scope_ids.clone()
        } else {
            own
        },
        availability,
        roster_reader,
        lifecycle_reader,
        team_default: roster_reader || lifecycle_reader || availability,
        staff_person_id,
        manual,
        nodes: base.nodes,
        scope_ids: base.scope_ids,
    })
}

fn cv(row: &Value, key: &str) -> Value {
    row.get(key).cloned().unwrap_or(Value::Null)
}

/// One layer request after node narrowing (retained `CalendarLayerRequest`).
struct Ctx<'a> {
    actor: &'a CalendarActor,
    access: &'a LocalAccess,
    mode: String,
    person: Option<String>,
    search: String,
    timezone: String,
    from: String,
    to: String,
    from_ms: i64,
    to_ms: i64,
    take: i64,
    pinned: Option<PackageEnforcementMode>,
    now: i64,
}

impl Ctx<'_> {
    fn group_mode(&self, key: &str) -> Result<PackageEnforcementMode, BusinessError> {
        match self.pinned {
            Some(mode) => Ok(mode),
            None => env_mode(key),
        }
    }
}

const COMMERCE_KEY: &str = "ERPX_COMMERCE_PACKAGE_ENFORCEMENT";
const FINANCE_KEY: &str = "ERPX_FINANCE_PACKAGE_ENFORCEMENT";
const PEOPLE_KEY: &str = "ERPX_PEOPLE_PACKAGE_ENFORCEMENT";

fn ticket_item(row: &Value, timezone: &str) -> Value {
    let sla = gon(row, "sla_due_at");
    json!({
        "id": format!("support_ticket:{}", gs(row, "id")),
        "source": "support",
        "sourceId": gs(row, "id"),
        "kind": "task",
        "title": match sla {
            Some(_) => format!("{} · Resolution target", gs(row, "title")),
            None => gs(row, "title"),
        },
        "description": "Review the customer issue, next action and confirmation evidence.",
        "allDay": sla.is_none(),
        "startDate": if sla.is_none() { json!(gs(row, "due_date")) } else { Value::Null },
        "endDate": if sla.is_none() { json!(add_days(&gs(row, "due_date"), 1)) } else { Value::Null },
        "startsAt": sla.map_or(Value::Null, |v| json!(v)),
        "endsAt": sla.map_or(Value::Null, |v| json!(v + 1)),
        "timezone": timezone,
        "branchId": cv(row, "branch_id"),
        "departmentId": cv(row, "department_id"),
        "participants": [],
        "owner": go(row, "owner_name").unwrap_or_else(|| "Assigned support colleague".to_owned()),
        "status": cv(row, "status"),
        "version": cv(row, "version"),
        "permittedActions": [],
        "href": format!("/support/{}", gs(row, "id")),
        "warnings": [],
        "history": [],
    })
}

fn incident_item(row: &Value, timezone: &str) -> Value {
    json!({
        "id": format!("support_incident:{}", gs(row, "id")),
        "source": "support",
        "sourceId": gs(row, "id"),
        "kind": "task",
        "title": format!("Incident · {}", gs(row, "title")),
        "description": "Investigate the shared cause and update linked customer case owners.",
        "allDay": true,
        "startDate": gs(row, "due_date"),
        "endDate": add_days(&gs(row, "due_date"), 1),
        "startsAt": Value::Null,
        "endsAt": Value::Null,
        "timezone": timezone,
        "branchId": cv(row, "branch_id"),
        "departmentId": cv(row, "department_id"),
        "participants": [],
        "owner": "Assigned incident owner",
        "status": cv(row, "status"),
        "version": cv(row, "version"),
        "permittedActions": [],
        "href": format!("/support/incidents/{}", gs(row, "id")),
        "warnings": [],
        "history": [],
    })
}

async fn layer_support(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    let tickets_gate = has_permission(a, "support.read") || has_permission(a, "records.read");
    let incidents_gate = has_permission(a, "support.read");
    if !tickets_gate && !incidents_gate {
        return Ok(Vec::new());
    }
    let mode = ctx.group_mode("ERPX_SUPPORT_PACKAGE_ENFORCEMENT")?;
    let mut items = Vec::new();
    if tickets_gate
        && capability_access(connection, a, "support.tickets", mode, ctx.now).await?.history
    {
        let rows = exec_rows(
            connection,
            &a.company_id,
            READ_75,
            vec![
                sv(&ctx.timezone), sv(&a.company_id), ov(&a.branch_id), ov(&a.branch_id),
                ov(&a.department_id), ov(&a.department_id), id_list(&ctx.access.scope_ids),
                ov(&a.assignment_id), sv(&a.user_id), ov(&a.role),
                sv(&ctx.from), sv(&ctx.to), sv(&ctx.mode), sv(&a.user_id), sv(&a.user_id),
                ov(&ctx.person), ov(&ctx.person), sv(&ctx.search), sv(&ctx.search), json!(ctx.take),
            ],
        )
        .await?;
        for row in &rows {
            // Slice-1 conservative sourceVisible: rows carrying a source
            // record are dropped until the records policy port lands.
            if go(row, "source_record_json").is_some() {
                continue;
            }
            items.push(ticket_item(row, &ctx.timezone));
        }
    }
    if incidents_gate
        && capability_access(connection, a, "support.incidents", mode, ctx.now).await?.history
    {
        let rows = exec_rows(
            connection,
            &a.company_id,
            READ_76,
            vec![
                sv(&a.company_id), ov(&a.branch_id), ov(&a.branch_id), ov(&a.department_id),
                ov(&a.department_id), id_list(&ctx.access.scope_ids), ov(&a.assignment_id),
                sv(&a.user_id), ov(&a.role), sv(&ctx.from), sv(&ctx.to), sv(&ctx.mode),
                sv(&a.user_id), sv(&a.user_id), ov(&ctx.person), ov(&ctx.person),
                sv(&ctx.search), sv(&ctx.search), json!(ctx.take),
            ],
        )
        .await?;
        items.extend(rows.iter().map(|row| incident_item(row, &ctx.timezone)));
    }
    Ok(items)
}

async fn layer_crm(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    if !has_permission(a, "commerce.read") {
        return Ok(Vec::new());
    }
    let mode = ctx.group_mode(COMMERCE_KEY)?;
    let kind = if mode == PackageEnforcementMode::Disabled {
        READ_77
    } else if a.permissions.iter().any(|p| p == "commerce.read") {
        READ_78
    } else {
        READ_79
    };
    let mut binds = vec![
        sv(&a.company_id), ov(&a.branch_id), ov(&a.branch_id), ov(&a.department_id),
        ov(&a.department_id), id_list(&ctx.access.scope_ids), sv(&ctx.from), sv(&ctx.to),
        sv(&ctx.mode), sv(&a.user_id), sv(&a.user_id), ov(&ctx.person), ov(&ctx.person),
        sv(&ctx.search), sv(&ctx.search),
    ];
    if kind != READ_77 {
        binds.extend([ov(&a.assignment_id), sv(&a.user_id), ov(&a.role)]);
    }
    binds.push(json!(ctx.take));
    let rows = exec_rows(connection, &a.company_id, kind, binds).await?;
    Ok(rows
        .iter()
        .map(|r| {
            json!({
                "id": format!("crm_lead:{}", gs(r, "id")),
                "source": "crm", "sourceId": gs(r, "id"), "kind": "task",
                "title": gs(r, "title"),
                "description": "Review customer needs and the current commercial handoff.",
                "allDay": true, "startDate": gs(r, "due_date"),
                "endDate": add_days(&gs(r, "due_date"), 1),
                "startsAt": Value::Null, "endsAt": Value::Null, "timezone": ctx.timezone,
                "branchId": cv(r, "branch_id"), "departmentId": cv(r, "department_id"),
                "participants": [],
                "owner": go(r, "owner_name").unwrap_or_else(|| "Assigned salesperson".to_owned()),
                "status": cv(r, "status"), "version": cv(r, "version"),
                "permittedActions": [], "href": format!("/crm/{}", gs(r, "id")),
                "warnings": [], "history": [],
            })
        })
        .collect())
}

async fn layer_followups(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    if !has_permission(a, "commerce.read") {
        return Ok(Vec::new());
    }
    let mode = ctx.group_mode(COMMERCE_KEY)?;
    let args: Vec<Value> = if mode == PackageEnforcementMode::Enforced {
        vec![
            ov(&a.branch_id), ov(&a.branch_id), ov(&a.department_id), ov(&a.department_id),
            ov(&a.assignment_id), sv(&a.user_id), ov(&a.role),
        ]
    } else {
        if mode == PackageEnforcementMode::Shadow {
            capability_access(connection, a, "sales.quotes", mode, ctx.now).await?;
            capability_access(connection, a, "sales.orders", mode, ctx.now).await?;
        }
        Vec::new()
    };
    let kind = if args.is_empty() {
        READ_80
    } else if has_permission(a, "commerce.read") {
        READ_81
    } else {
        READ_82
    };
    let mut binds = vec![
        sv(&a.company_id), ov(&a.branch_id), ov(&a.branch_id), ov(&a.department_id),
        ov(&a.department_id), id_list(&ctx.access.scope_ids), sv(&ctx.from), sv(&ctx.to),
        sv(&ctx.mode), sv(&a.user_id), sv(&a.user_id), ov(&ctx.person), ov(&ctx.person),
        sv(&ctx.search), sv(&ctx.search),
    ];
    binds.extend(args);
    binds.push(json!(ctx.take));
    let rows = exec_rows(connection, &a.company_id, kind, binds).await?;
    Ok(rows
        .iter()
        .map(|r| {
            json!({
                "id": format!("customer_followup:{}", gs(r, "id")),
                "source": "customer_followups", "sourceId": gs(r, "id"), "kind": "task",
                "title": gs(r, "next_action"),
                "description": "Record the customer contact outcome or ask a sales manager to reassign.",
                "allDay": true, "startDate": gs(r, "due_date"),
                "endDate": add_days(&gs(r, "due_date"), 1),
                "startsAt": Value::Null, "endsAt": Value::Null, "timezone": ctx.timezone,
                "branchId": cv(r, "branch_id"), "departmentId": cv(r, "department_id"),
                "participants": [],
                "owner": go(r, "owner_name").unwrap_or_else(|| "Assigned sales colleague".to_owned()),
                "status": cv(r, "status"), "version": cv(r, "version"),
                "permittedActions": [], "href": format!("/customer-followups/{}", gs(r, "id")),
                "warnings": [], "history": [],
            })
        })
        .collect())
}

async fn layer_transit(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    if !has_permission(a, "inventory.read") || a.department_id.is_some() {
        return Ok(Vec::new());
    }
    let mode = ctx.group_mode(COMMERCE_KEY)?;
    if mode == PackageEnforcementMode::Shadow {
        capability_access(connection, a, "supply.transfers", mode, ctx.now).await?;
    }
    let enforced = mode == PackageEnforcementMode::Enforced;
    let mut binds = Vec::new();
    if enforced {
        binds.extend([sv(&a.company_id), ov(&a.branch_id)]);
    }
    binds.extend([
        sv(&a.company_id), ov(&a.branch_id), ov(&a.branch_id), ov(&a.branch_id),
        id_list(&ctx.access.scope_ids), id_list(&ctx.access.scope_ids),
        sv(&ctx.from), sv(&ctx.to), sv(&ctx.mode), sv(&a.user_id), sv(&a.user_id),
        sv(&a.user_id), ov(&ctx.person), ov(&ctx.person), sv(&ctx.search), sv(&ctx.search),
    ]);
    if enforced {
        binds.extend([ov(&a.assignment_id), sv(&a.user_id), ov(&a.role)]);
    }
    binds.push(json!(ctx.take));
    let kind = if enforced { READ_84 } else { READ_83 };
    let rows = exec_rows(connection, &a.company_id, kind, binds).await?;
    Ok(rows
        .iter()
        .map(|d| {
            json!({
                "id": format!("inventory_transit:{}", gs(d, "id")),
                "source": "stock_transit", "sourceId": gs(d, "id"), "kind": "task",
                "title": format!("Transport · {}", gs(d, "number")),
                "description": "Record physical dispatch, receipt and independently reviewed discrepancies.",
                "allDay": true, "startDate": gs(d, "due_date"),
                "endDate": add_days(&gs(d, "due_date"), 1),
                "startsAt": Value::Null, "endsAt": Value::Null, "timezone": ctx.timezone,
                "branchId": cv(d, "target_branch_id"), "departmentId": Value::Null,
                "participants": [],
                "owner": if gs(d, "status") == "awaiting_dispatch" { "Source warehouse" } else { "Receiving warehouse" },
                "status": cv(d, "status"), "version": cv(d, "version"),
                "permittedActions": [], "href": format!("/stock-transit/{}", gs(d, "id")),
                "warnings": [], "history": [],
            })
        })
        .collect())
}

/// `procurementSourcePredicate` scope args: empty when disabled or the
/// permission is absent, else the 8-bind scope (shadow probes purchasing).
async fn procurement_scope(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
    permission: &str,
) -> Result<(PackageEnforcementMode, Vec<Value>), BusinessError> {
    let mode = ctx.group_mode(COMMERCE_KEY)?;
    if mode == PackageEnforcementMode::Disabled || !has_permission(ctx.actor, permission) {
        return Ok((mode, Vec::new()));
    }
    if mode == PackageEnforcementMode::Shadow {
        capability_access(connection, ctx.actor, "supply.purchasing", mode, ctx.now).await?;
    }
    Ok((mode, scope8(ctx.actor)))
}

fn procurement_kind(
    mode: PackageEnforcementMode,
    has_args: bool,
    disabled: &'static str,
    denied: &'static str,
    shadow: &'static str,
    enforced: &'static str,
) -> &'static str {
    if mode == PackageEnforcementMode::Disabled {
        disabled
    } else if !has_args {
        denied
    } else if mode == PackageEnforcementMode::Enforced {
        enforced
    } else {
        shadow
    }
}

fn js_milli(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let abs = milli.unsigned_abs();
    let int = abs / 1000;
    let frac = abs % 1000;
    if frac == 0 {
        format!("{sign}{int}")
    } else {
        let frac_text = format!("{frac:03}").trim_end_matches('0').to_owned();
        format!("{sign}{int}.{frac_text}")
    }
}

async fn layer_promises(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    if !has_permission(a, "commerce.read") {
        return Ok(Vec::new());
    }
    let (mode, args) = procurement_scope(ctx, connection, "commerce.read").await?;
    let kind = procurement_kind(mode, !args.is_empty(), READ_85, READ_86, READ_87, READ_88);
    let mut binds = vec![
        sv(&a.company_id), ov(&a.branch_id), ov(&a.branch_id), ov(&a.department_id),
        ov(&a.department_id), id_list(&ctx.access.scope_ids), sv(&ctx.from), sv(&ctx.to),
        sv(&ctx.mode), sv(&a.user_id), sv(&a.user_id), ov(&ctx.person), ov(&ctx.person),
        sv(&ctx.search), sv(&ctx.search), sv(&ctx.search),
    ];
    binds.extend(args);
    binds.push(json!(ctx.take));
    let rows = exec_rows(connection, &a.company_id, kind, binds).await?;
    Ok(rows
        .iter()
        .map(|d| {
            json!({
                "id": format!("supplier_promise:{}", gs(d, "id")),
                "source": "supplier_promises", "sourceId": gs(d, "order_id"), "kind": "task",
                "title": format!("Supplier delivery · {}", gs(d, "number")),
                "description": format!("{} · {} outstanding confirmed units", gs(d, "description"), js_milli(gn(d, "remaining_milli"))),
                "allDay": true, "startDate": gs(d, "promised_date"),
                "endDate": add_days(&gs(d, "promised_date"), 1),
                "startsAt": Value::Null, "endsAt": Value::Null, "timezone": ctx.timezone,
                "branchId": cv(d, "branch_id"), "departmentId": cv(d, "department_id"),
                "participants": [], "owner": "Purchasing / receiving warehouse",
                "status": "awaiting_receipt", "version": cv(d, "version"),
                "permittedActions": [], "href": format!("/commerce/orders/{}#supplier-promises", gs(d, "order_id")),
                "warnings": [], "history": [],
            })
        })
        .collect())
}

async fn layer_rfqs(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    if !has_permission(a, "commerce.read") {
        return Ok(Vec::new());
    }
    let (mode, args) = procurement_scope(ctx, connection, "commerce.read").await?;
    let kind = procurement_kind(mode, !args.is_empty(), READ_89, READ_90, READ_91, READ_92);
    let mut binds = vec![
        sv(&a.company_id), ov(&a.branch_id), ov(&a.branch_id), ov(&a.department_id),
        ov(&a.department_id), id_list(&ctx.access.scope_ids), sv(&ctx.from), sv(&ctx.to),
        sv(&ctx.mode), sv(&a.user_id), sv(&a.user_id), sv(&a.user_id), ov(&ctx.person),
        ov(&ctx.person), sv(&ctx.search), sv(&ctx.search),
    ];
    binds.extend(args);
    binds.push(json!(ctx.take));
    let rows = exec_rows(connection, &a.company_id, kind, binds).await?;
    Ok(rows
        .iter()
        .map(|r| {
            json!({
                "id": format!("procurement_rfq:{}", gs(r, "id")),
                "source": "procurement_rfqs", "sourceId": gs(r, "id"), "kind": "task",
                "title": format!("Supplier quotations · {}", gs(r, "title")),
                "description": "Demand required date. Review supplier delivery exceptions before awarding.",
                "allDay": true, "startDate": gs(r, "needed_date"),
                "endDate": add_days(&gs(r, "needed_date"), 1),
                "startsAt": Value::Null, "endsAt": Value::Null, "timezone": ctx.timezone,
                "branchId": cv(r, "branch_id"), "departmentId": cv(r, "department_id"),
                "participants": [],
                "owner": if gs(r, "status") == "review" { "Independent purchasing manager" } else { "Purchasing team" },
                "status": cv(r, "status"), "version": cv(r, "version"),
                "permittedActions": [], "href": format!("/procurement-rfqs/{}", gs(r, "id")),
                "warnings": [], "history": [],
            })
        })
        .collect())
}

async fn layer_bills(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    if !has_permission(a, "finance.read") {
        return Ok(Vec::new());
    }
    let (mode, args) = procurement_scope(ctx, connection, "finance.read").await?;
    let kind = procurement_kind(mode, !args.is_empty(), READ_93, READ_94, READ_95, READ_96);
    let mut binds = vec![
        sv(&a.company_id), ov(&a.branch_id), ov(&a.branch_id), ov(&a.department_id),
        ov(&a.department_id), id_list(&ctx.access.scope_ids), sv(&ctx.from), sv(&ctx.to),
        sv(&ctx.mode), sv(&a.user_id), sv(&a.user_id), ov(&ctx.person), ov(&ctx.person),
        sv(&ctx.search), sv(&ctx.search),
    ];
    binds.extend(args);
    binds.push(json!(ctx.take));
    let rows = exec_rows(connection, &a.company_id, kind, binds).await?;
    Ok(rows
        .iter()
        .map(|r| {
            let returned = gs(r, "status") == "returned";
            json!({
                "id": format!("supplier_bill:{}", gs(r, "id")),
                "source": "supplier_bills", "sourceId": gs(r, "id"), "kind": "task",
                "title": format!("Supplier invoice · {}", gs(r, "reference")),
                "description": if returned {
                    "Obtain the corrected supplier invoice from the purchase order receipt."
                } else {
                    "Invoice due date. Resolve matching exceptions before preparing AP."
                },
                "allDay": true, "startDate": gs(r, "due_date"),
                "endDate": add_days(&gs(r, "due_date"), 1),
                "startsAt": Value::Null, "endsAt": Value::Null, "timezone": ctx.timezone,
                "branchId": cv(r, "branch_id"), "departmentId": cv(r, "department_id"),
                "participants": [],
                "owner": match gs(r, "status").as_str() {
                    "review" => "Independent Finance reviewer",
                    "returned" => "Purchase order invoicing owner",
                    _ => "Accounts payable",
                },
                "status": cv(r, "status"), "version": cv(r, "version"),
                "permittedActions": [], "href": format!("/supplier-bills/{}", gs(r, "id")),
                "warnings": [], "history": [],
            })
        })
        .collect())
}

async fn layer_quality(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    if !has_permission(a, "quality.read") || a.department_id.is_some() {
        return Ok(Vec::new());
    }
    let mode = ctx.group_mode(COMMERCE_KEY)?;
    if mode == PackageEnforcementMode::Shadow {
        capability_access(connection, a, "supply.quality", mode, ctx.now).await?;
    }
    let enforced = mode == PackageEnforcementMode::Enforced;
    let mut binds = vec![
        sv(&a.company_id), ov(&a.branch_id), ov(&a.branch_id), id_list(&ctx.access.scope_ids),
        sv(&ctx.from), sv(&ctx.to), sv(&ctx.mode), sv(&a.user_id), sv(&a.user_id),
        ov(&ctx.person), ov(&ctx.person), sv(&ctx.search), sv(&ctx.search),
    ];
    if enforced {
        binds.extend([ov(&a.assignment_id), sv(&a.user_id), ov(&a.role)]);
    }
    binds.push(json!(ctx.take));
    let kind = if enforced { READ_98 } else { READ_97 };
    let rows = exec_rows(connection, &a.company_id, kind, binds).await?;
    Ok(rows
        .iter()
        .map(|h| {
            json!({
                "id": format!("quality_hold:{}", gs(h, "id")),
                "source": "quality_holds", "sourceId": gs(h, "id"), "kind": "task",
                "title": format!("Quality hold · {}", gs(h, "product_name")),
                "description": if gs(h, "status") == "cancel_pending" {
                    "Independently review cancellation of an uninspected hold. Stock remains quarantined."
                } else {
                    "Review source inspection evidence before independently releasing quarantined stock."
                },
                "allDay": true, "startDate": gs(h, "due_date"),
                "endDate": add_days(&gs(h, "due_date"), 1),
                "startsAt": Value::Null, "endsAt": Value::Null, "timezone": ctx.timezone,
                "branchId": cv(h, "branch_id"), "departmentId": Value::Null,
                "participants": [],
                "owner": if gs(h, "status") == "held" { "Quality inspection team" } else { "Independent Quality manager" },
                "status": cv(h, "status"), "version": cv(h, "version"),
                "permittedActions": [], "href": format!("/quality/{}", gs(h, "id")),
                "warnings": [], "history": [],
            })
        })
        .collect())
}

/// Finance-bank calendar purchase args (`financeBankCalendarPurchase`):
/// empty when disabled, the history check under shadow, scope8 otherwise.
async fn finance_scope(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<(PackageEnforcementMode, Vec<Value>), BusinessError> {
    let mode = ctx.group_mode(FINANCE_KEY)?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok((mode, Vec::new()));
    }
    if mode == PackageEnforcementMode::Shadow {
        capability_require_history(connection, ctx.actor, "finance.banking", mode, ctx.now).await?;
    }
    Ok((mode, scope8(ctx.actor)))
}

async fn layer_batches(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    if !has_permission(a, "finance.read")
        || a.branch_id.is_some()
        || a.department_id.is_some()
        || !ctx.access.scope_ids.contains(&a.company_id)
    {
        return Ok(Vec::new());
    }
    let (mode, args) = finance_scope(ctx, connection).await?;
    let kind = match mode {
        PackageEnforcementMode::Disabled => READ_99,
        PackageEnforcementMode::Shadow => READ_100,
        PackageEnforcementMode::Enforced => READ_101,
    };
    let mut binds = vec![
        sv(&a.company_id), sv(&ctx.from), sv(&ctx.to), sv(&ctx.mode), sv(&a.user_id),
        sv(&a.user_id), sv(&a.user_id), ov(&ctx.person), ov(&ctx.person), sv(&ctx.search),
        sv(&ctx.search),
    ];
    binds.extend(args);
    binds.push(json!(ctx.take));
    let rows = exec_rows(connection, &a.company_id, kind, binds).await?;
    Ok(rows
        .iter()
        .map(|row| {
            json!({
                "id": format!("supplier_batch:{}", gs(row, "id")),
                "source": "supplier_batches", "sourceId": gs(row, "id"), "kind": "task",
                "title": "Supplier payment batch",
                "description": "Review invoice sources, approval and individual bank results in Finance.",
                "allDay": true, "startDate": gs(row, "planned_date"),
                "endDate": add_days(&gs(row, "planned_date"), 1),
                "startsAt": Value::Null, "endsAt": Value::Null, "timezone": ctx.timezone,
                "branchId": Value::Null, "departmentId": Value::Null,
                "participants": [], "owner": "Company Finance / Treasury",
                "status": cv(row, "status"), "version": cv(row, "version"),
                "permittedActions": [], "href": format!("/finance/supplier-batches/{}", gs(row, "id")),
                "warnings": if gn(row, "unknown_count") != 0 {
                    json!(["Bank result uncertain: reservations remain in place."])
                } else {
                    json!([])
                },
                "history": [],
            })
        })
        .collect())
}

async fn layer_refunds(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    if !has_permission(a, "finance.read") {
        return Ok(Vec::new());
    }
    let (mode, args) = finance_scope(ctx, connection).await?;
    let kind = match mode {
        PackageEnforcementMode::Disabled => READ_102,
        PackageEnforcementMode::Shadow => READ_103,
        PackageEnforcementMode::Enforced => READ_104,
    };
    let mut binds = vec![
        sv(&a.company_id), ov(&a.branch_id), ov(&a.branch_id), ov(&a.department_id),
        ov(&a.department_id), id_list(&ctx.access.scope_ids), sv(&ctx.from), sv(&ctx.to),
        sv(&ctx.mode), sv(&a.user_id), sv(&a.user_id), sv(&a.user_id), ov(&ctx.person),
        ov(&ctx.person), sv(&ctx.search), sv(&ctx.search),
    ];
    binds.extend(args);
    binds.push(json!(ctx.take));
    let rows = exec_rows(connection, &a.company_id, kind, binds).await?;
    Ok(rows
        .iter()
        .map(|row| {
            json!({
                "id": format!("refund:{}", gs(row, "id")),
                "source": "refunds", "sourceId": gs(row, "id"), "kind": "task",
                "title": format!("Refund · {}", gs(row, "number")),
                "description": "Review the instruction and bank evidence in Finance.",
                "allDay": true, "startDate": gs(row, "planned_date"),
                "endDate": add_days(&gs(row, "planned_date"), 1),
                "startsAt": Value::Null, "endsAt": Value::Null, "timezone": ctx.timezone,
                "branchId": cv(row, "branch_id"), "departmentId": cv(row, "department_id"),
                "participants": [], "owner": gs(row, "owner_name"),
                "status": cv(row, "status"), "version": cv(row, "version"),
                "permittedActions": [], "href": format!("/finance/refunds/{}", gs(row, "obligation_id")),
                "warnings": if gs(row, "status") == "unknown" {
                    json!(["Bank result uncertain: keep the amount reserved until evidence is reviewed."])
                } else {
                    json!([])
                },
                "history": [],
            })
        })
        .collect())
}

async fn layer_maintenance(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    if !has_permission(a, "records.read") || !a.modules.iter().any(|m| m == "maintenance") {
        return Ok(Vec::new());
    }
    let mode = ctx.group_mode("ERPX_ASSETS_PACKAGE_ENFORCEMENT")?;
    let mut binds = vec![
        sv(&a.company_id), ov(&a.branch_id), ov(&a.branch_id), ov(&a.department_id),
        ov(&a.department_id), id_list(&ctx.access.scope_ids), json!(ctx.from_ms), json!(ctx.to_ms),
        sv(&ctx.mode), sv(&a.user_id), sv(&a.user_id), ov(&ctx.person), ov(&ctx.person),
        sv(&ctx.search), sv(&ctx.search),
    ];
    let kind = if mode == PackageEnforcementMode::Disabled {
        READ_105
    } else {
        if mode == PackageEnforcementMode::Shadow {
            capability_access(connection, a, "assets.maintenance", mode, ctx.now).await?;
            capability_access(connection, a, "assets.preventive", mode, ctx.now).await?;
        }
        binds.extend(scope8(a));
        binds.extend(scope8(a));
        if mode == PackageEnforcementMode::Enforced {
            READ_108
        } else {
            READ_107
        }
    };
    binds.push(json!(ctx.take));
    let rows = exec_rows(connection, &a.company_id, kind, binds).await?;
    Ok(rows
        .iter()
        .map(|r| {
            let plan = gs(r, "source_kind") == "maintenance_plan";
            json!({
                "id": format!("{}:{}", gs(r, "source_kind"), gs(r, "id")),
                "source": "maintenance", "sourceId": gs(r, "id"), "kind": "task",
                "title": format!("{} · {}", if plan { "Preventive due" } else { "Maintenance" }, gs(r, "title")),
                "description": if plan {
                    "Generate the approved preventive work occurrence."
                } else {
                    "Review the assigned maintenance work, spare costs and completion evidence."
                },
                "allDay": false, "startDate": Value::Null, "endDate": Value::Null,
                "startsAt": gn(r, "due_at"), "endsAt": gn(r, "due_at") + 1,
                "timezone": ctx.timezone,
                "branchId": cv(r, "branch_id"), "departmentId": cv(r, "department_id"),
                "participants": [],
                "owner": go(r, "owner_name").unwrap_or_else(|| "Assigned maintenance colleague".to_owned()),
                "status": cv(r, "status"), "version": cv(r, "version"),
                "permittedActions": [],
                "href": if plan {
                    format!("/maintenance/plans/{}", gs(r, "id"))
                } else {
                    format!("/maintenance/{}", gs(r, "id"))
                },
                "warnings": [], "history": [],
            })
        })
        .collect())
}

fn uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

async fn layer_legal(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    if !has_permission(a, "legal.read") {
        return Ok(Vec::new());
    }
    let mode = ctx.group_mode("ERPX_LEGAL_PACKAGE_ENFORCEMENT")?;
    if mode != PackageEnforcementMode::Disabled {
        // Capability observations only; the retained current-authority
        // probe + guards are not replayed on this read path (OC222 note).
        for capability in [
            "legal.contracts", "legal.documents", "legal.matters", "legal.obligations",
            "legal.access",
        ] {
            capability_access(connection, a, capability, mode, ctx.now).await?;
        }
    }
    // Slice-1 (OC167 §6.2): production scheduled/engineering shapes fail
    // closed as a layer error; non-production resolves open/enf/mgr.
    if std::env::var("NODE_ENV").ok().as_deref() == Some("production") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "NATIVE_LEGAL_READ_PLAN_INVALID",
            "The native Legal read plan was invalid.",
        ));
    }
    let requester = a.role.as_deref() == Some("legal_requester");
    let manager = a.branch_id.is_none()
        && a.department_id.is_none()
        && has_permission(a, "legal.manage");
    let kind = match (mode, requester, manager) {
        (PackageEnforcementMode::Enforced, true, true) => READ_114,
        (PackageEnforcementMode::Enforced, true, false) => READ_113,
        (PackageEnforcementMode::Enforced, false, true) => READ_111,
        (PackageEnforcementMode::Enforced, false, false) => READ_110,
        (_, true, _) => READ_112,
        (_, false, _) => READ_109,
    };
    let mut binds = vec![
        sv(&a.company_id), ov(&a.branch_id), ov(&a.branch_id), ov(&a.department_id),
        ov(&a.department_id), sv(&a.user_id),
    ];
    if requester {
        binds.push(sv(&a.user_id));
    }
    binds.extend([
        sv(&ctx.from), sv(&ctx.to), sv(&ctx.mode), sv(&a.user_id), sv(&ctx.search),
        sv(&ctx.search), json!(ctx.take),
    ]);
    let rows = exec_rows(connection, &a.company_id, kind, binds).await?;
    Ok(rows
        .iter()
        .map(|i| {
            json!({
                "id": format!("legal:{}", gs(i, "id")),
                "source": "legal", "sourceId": gs(i, "item_id"), "kind": "task",
                "title": gs(i, "title"), "description": cv(i, "description"),
                "allDay": true, "startDate": gs(i, "due_date"), "endDate": gs(i, "due_date"),
                "startsAt": Value::Null, "endsAt": Value::Null, "timezone": cv(i, "timezone"),
                "departmentId": cv(i, "department_id"), "branchId": cv(i, "branch_id"),
                "participants": [],
                "owner": if gs(i, "owner_id") == a.user_id { "Me" } else { "Legal owner" },
                "status": cv(i, "state"), "version": cv(i, "version"),
                "permittedActions": [],
                "href": format!("/legal?record={}", uri_component(&gs(i, "item_id"))),
                "warnings": [], "history": [],
            })
        })
        .collect())
}

fn roster_person(ctx: &Ctx<'_>) -> Option<String> {
    ctx.person.clone().or_else(|| {
        if ctx.mode == "mine" {
            Some(
                ctx.access
                    .staff_person_id
                    .clone()
                    .unwrap_or_else(|| "none".to_owned()),
            )
        } else {
            None
        }
    })
}

async fn layer_roster(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    let mode = ctx.group_mode(PEOPLE_KEY)?;
    let purchase = if mode == PackageEnforcementMode::Disabled {
        None
    } else {
        // Retained current-roster authority (lock + guards) is not
        // replayed on this read path; the capability observation is.
        Some(capability_access(connection, a, "people.workforce", mode, ctx.now).await?)
    };
    if let Some(p) = &purchase
        && !p.history
    {
        return Ok(Vec::new());
    }
    let enforced = mode == PackageEnforcementMode::Enforced;
    let person = roster_person(ctx);
    let shifts = exec_rows(
        connection,
        &a.company_id,
        if enforced { READ_122 } else { READ_121 },
        vec![
            sv(&a.company_id), id_list(&ctx.access.roster_ids), json!(ctx.access.roster_reader),
            json!(ctx.to_ms), json!(ctx.from_ms), ov(&person), ov(&person), sv(&ctx.search),
            sv(&ctx.search), sv(&ctx.search), json!(ctx.take),
        ],
    )
    .await?;
    let assignments = if shifts.is_empty() {
        Vec::new()
    } else {
        let ids: Vec<String> = shifts.iter().map(|s| gs(s, "id")).collect();
        exec_rows(
            connection,
            &a.company_id,
            if enforced { READ_124 } else { READ_123 },
            vec![id_list(&ids)],
        )
        .await?
    };
    let mut items: Vec<Value> = Vec::new();
    for s in &shifts {
        let pp: Vec<Value> = assignments
            .iter()
            .filter(|x| gs(x, "shift_id") == gs(s, "id"))
            .map(|x| json!({"id": gs(x, "id"), "name": gs(x, "name")}))
            .collect();
        let assigned = pp.len() as i64;
        let capacity = gn(s, "capacity");
        let mut actions = vec![json!("roster.open")];
        if has_permission(a, "roster.manage") && gn(s, "starts_at") > ctx.now {
            actions.extend([json!("roster.manage"), json!("shift.reschedule")]);
        }
        items.push(json!({
            "id": format!("shift:{}", gs(s, "id")),
            "source": "roster", "sourceId": gs(s, "id"), "kind": "shift",
            "title": gs(s, "name"),
            "allDay": false, "startDate": gs(s, "local_date"), "endDate": Value::Null,
            "startsAt": gn(s, "starts_at"), "endsAt": gn(s, "ends_at"),
            "timezone": gs(s, "timezone"),
            "departmentId": cv(s, "department_id"), "branchId": cv(s, "branch_id"),
            "participants": pp,
            "owner": gs(s, "owner_name"), "status": cv(s, "state"), "version": cv(s, "version"),
            "permittedActions": actions,
            "href": format!(
                "/people/roster?department={}&week={}",
                uri_component(&gs(s, "department_id")),
                gs(s, "week_start")
            ),
            "warnings": if capacity > assigned {
                json!([format!(
                    "{} unfilled shift {}",
                    capacity - assigned,
                    if capacity - assigned == 1 { "slot" } else { "slots" }
                )])
            } else {
                json!([])
            },
            "history": [], "capacity": capacity, "assigned": assigned,
            "details": {
                "requiresReason": gs(s, "state") == "published",
                "published": gs(s, "state") == "published",
            },
        }));
    }
    if let Some(p) = &purchase {
        for item in &mut items {
            if let Some(actions) = item.get_mut("permittedActions").and_then(Value::as_array_mut) {
                actions.retain(|action| {
                    let name = action.as_str().unwrap_or_default();
                    name != "roster.manage" && name != "shift.reschedule"
                        || if name == "roster.manage" { p.new_work } else { p.settle_existing }
                });
            }
        }
    }
    Ok(items)
}

async fn layer_leave(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    let mode = ctx.group_mode(PEOPLE_KEY)?;
    let enforced = mode == PackageEnforcementMode::Enforced;
    let person = roster_person(ctx);
    let leave = exec_rows(
        connection,
        &a.company_id,
        if enforced { READ_126 } else { READ_125 },
        vec![
            sv(&a.user_id), sv(&a.user_id), sv(&a.user_id), ov(&a.assignment_id),
            sv(&a.company_id), sv(&ctx.to), sv(&ctx.from), sv(&a.company_id),
            id_list(&ctx.access.scope_ids), json!(ctx.access.availability), ov(&person),
            ov(&person), sv(&ctx.search), sv(&ctx.search), sv(&ctx.search), json!(ctx.take),
        ],
    )
    .await?;
    let mut items: Vec<Value> = Vec::new();
    for l in &leave {
        let full = gb(l, "full_detail");
        let leave_date = go(l, "leave_date");
        let base_date = leave_date
            .clone()
            .unwrap_or_else(|| gs(l, "start_date"));
        let end_base = leave_date.clone().unwrap_or_else(|| {
            go(l, "end_date").unwrap_or_else(|| {
                add_days(&gs(l, "start_date"), gn(l, "days") - 1)
            })
        });
        let mut item = json!({
            "id": match &leave_date {
                Some(d) => format!("leave:{}:{}", gs(l, "id"), d),
                None => format!("leave:{}", gs(l, "id")),
            },
            "source": "leave", "sourceId": gs(l, "id"), "kind": "leave",
            "title": format!("{} · Unavailable", gs(l, "name")),
            "allDay": true, "startDate": base_date, "endDate": add_days(&end_base, 1),
            "startsAt": Value::Null, "endsAt": Value::Null, "timezone": cv(l, "timezone"),
            "departmentId": cv(l, "department_id"), "branchId": cv(l, "branch_id"),
            "participants": [{"id": gs(l, "person_id"), "name": gs(l, "name")}],
            "owner": gs(l, "name"), "status": cv(l, "state"),
            "version": if full { gn(l, "version") } else { 0 },
            "permittedActions": if full { json!(["leave.open"]) } else { json!([]) },
            "warnings": [], "history": [],
        });
        if full {
            item["href"] = json!(format!(
                "/tasks/people_payroll/{}",
                uri_component(&gs(l, "id"))
            ));
        } else {
            item["redacted"] = json!(true);
        }
        items.push(item);
    }
    let wide = ctx.access.availability || ctx.access.roster_reader || ctx.access.lifecycle_reader;
    let staff_or_none = ctx
        .access
        .staff_person_id
        .clone()
        .unwrap_or_else(|| "none".to_owned());
    let holidays = exec_rows(
        connection,
        &a.company_id,
        if enforced { READ_128 } else { READ_127 },
        vec![
            sv(&a.company_id), sv(&ctx.from), sv(&ctx.to), id_list(&ctx.access.scope_ids),
            ov(&person), ov(&person), json!(wide), sv(&staff_or_none), sv(&ctx.search),
            sv(&ctx.search), sv(&ctx.search), json!(ctx.take),
        ],
    )
    .await?;
    for h in &holidays {
        let key = format!(
            "{}:{}",
            gs(h, "id"),
            go(h, "department_id")
                .or_else(|| go(h, "branch_id"))
                .unwrap_or_else(|| a.company_id.clone())
        );
        let mut participants: Vec<Value> = match h.get("participants") {
            Some(Value::String(text)) => serde_json::from_str(text).unwrap_or_default(),
            Some(Value::Array(list)) => list.clone(),
            _ => Vec::new(),
        };
        participants.sort_by_key(|x| gs(x, "name"));
        items.push(json!({
            "id": format!("holiday:{key}"),
            "source": "leave", "sourceId": gs(h, "id"), "kind": "holiday",
            "title": gs(h, "name"), "description": cv(h, "calendar"),
            "allDay": true, "startDate": gs(h, "holiday_date"),
            "endDate": add_days(&gs(h, "holiday_date"), 1),
            "startsAt": Value::Null, "endsAt": Value::Null, "timezone": cv(h, "timezone"),
            "departmentId": cv(h, "department_id"), "branchId": cv(h, "branch_id"),
            "participants": participants, "owner": Value::Null, "status": "holiday",
            "version": 0, "permittedActions": [], "warnings": [], "history": [],
        }));
    }
    Ok(items)
}

fn clearance_permission(kind: &str) -> Option<&'static str> {
    match kind {
        "hr" => Some("people.manage"),
        "directory" => Some("iam.directory.manage"),
        "payroll" => Some("payroll.prepare"),
        "finance" => Some("finance.write"),
        _ => None,
    }
}

async fn layer_lifecycle(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    let person = roster_person(ctx);
    let it = has_permission(a, "iam.directory.manage")
        && a.branch_id.is_none()
        && a.department_id.is_none();
    let tasks = exec_rows(
        connection,
        &a.company_id,
        READ_135,
        vec![
            sv(&a.user_id), sv(&a.company_id), id_list(&ctx.access.scope_ids),
            json!(ctx.access.lifecycle_reader), sv(&a.user_id), sv(&ctx.from), sv(&ctx.to),
            sv(&ctx.to), ov(&person), ov(&person), sv(&a.user_id), json!(ctx.mode == "mine"),
            sv(&ctx.search), sv(&ctx.search), sv(&ctx.search), json!(ctx.take),
        ],
    )
    .await?;
    let today = bangkok_today(ctx.now);
    let mut items: Vec<Value> = Vec::new();
    for t in &tasks {
        let clearance = go(t, "clearance_type");
        let clearance_ok = |perm: &str| has_permission(a, perm);
        let plan_ok = gs(t, "status") == "pending"
            && match &clearance {
                Some(kind) => {
                    clearance_ok("people.manage")
                        || clearance_permission(kind)
                            .is_some_and(clearance_ok)
                }
                None => {
                    if gb(t, "privileged") {
                        it
                    } else {
                        it || clearance_ok("organization.manage")
                    }
                }
            };
        let complete_ok = gs(t, "status") == "pending"
            && clearance.is_none()
            && if gb(t, "privileged") {
                it && gs(t, "kind") != "position"
            } else {
                it || (ctx.access.staff_person_id.is_some() && gb(t, "own_assignee"))
            };
        let open_ok = (ctx.access.lifecycle_reader
            || (clearance.is_some() && gb(t, "own_assignee")))
            && go(t, "case_id").is_some();
        let mut actions: Vec<Value> = Vec::new();
        if plan_ok {
            actions.push(json!("task.plan"));
        }
        if plan_ok {
            actions.push(json!("task.reschedule"));
        }
        if complete_ok {
            actions.push(json!("task.complete"));
        }
        if open_ok {
            actions.push(json!("lifecycle.open"));
        }
        let mut details = json!({
            "responsibility": cv(t, "responsibility"),
            "assigneeId": cv(t, "assignee_id"),
            "privileged": gb(t, "privileged"),
        });
        if ctx.access.lifecycle_reader
            && let Some(case_id) = go(t, "case_id") {
                details["caseId"] = json!(case_id);
            }
        let mut item = json!({
            "id": format!("task:{}", gs(t, "id")),
            "source": "lifecycle", "sourceId": gs(t, "id"), "kind": "task",
            "title": gs(t, "title"),
            "allDay": true, "startDate": cv(t, "due_date"),
            "endDate": match go(t, "due_date") {
                Some(d) => json!(add_days(&d, 1)),
                None => Value::Null,
            },
            "startsAt": Value::Null, "endsAt": Value::Null, "timezone": "Asia/Bangkok",
            "departmentId": cv(t, "department_id"), "branchId": cv(t, "branch_id"),
            "participants": match go(t, "person_id") {
                Some(pid) => json!([{"id": pid, "name": go(t, "person_name").unwrap_or_else(|| "Staff member".to_owned())}]),
                None => json!([]),
            },
            "owner": go(t, "assignee_name")
                .unwrap_or_else(|| if go(t, "assignee_id").is_some() { "Assigned colleague".into() } else { "Unassigned".into() }),
            "status": cv(t, "status"), "version": cv(t, "version"),
            "permittedActions": actions,
            "warnings": if gs(t, "status") == "pending"
                && go(t, "due_date").is_some_and(|d| d < today)
            {
                json!(["Overdue preparation task"])
            } else {
                json!([])
            },
            "history": match gon(t, "completed_at") {
                Some(at) => json!([{
                    "action": "Completed",
                    "actor": go(t, "completed_by").unwrap_or_else(|| "Authorized colleague".to_owned()),
                    "at": at,
                }]),
                None => json!([]),
            },
            "details": details,
        });
        if let Some(person_name) = go(t, "person_name") {
            item["description"] = json!(format!("Preparation for {person_name}"));
        }
        if open_ok {
            let case_id = gs(t, "case_id");
            item["href"] = json!(if clearance.is_some() {
                format!("/people/clearance/{}", uri_component(&case_id))
            } else {
                format!("/people?case={}", uri_component(&case_id))
            });
        }
        items.push(item);
    }
    if !ctx.access.lifecycle_reader {
        return Ok(items);
    }
    let cases = exec_rows(
        connection,
        &a.company_id,
        READ_136,
        vec![
            sv(&a.company_id), id_list(&ctx.access.scope_ids), json!(ctx.from_ms),
            json!(ctx.to_ms), sv(&ctx.from), sv(&ctx.to), json!(ctx.from_ms), json!(ctx.to_ms),
            json!(ctx.from_ms), json!(ctx.to_ms), ov(&person), ov(&person), sv(&ctx.search),
            sv(&ctx.search), json!(ctx.take),
        ],
    )
    .await?;
    for c in &cases {
        let base = |id_suffix: &str, kind: &str, title: String| {
            json!({
                "id": format!("lifecycle:{}:{id_suffix}", gs(c, "id")),
                "source": "lifecycle", "sourceId": gs(c, "id"), "kind": kind,
                "title": title,
                "allDay": false, "startDate": Value::Null, "endDate": Value::Null,
                "startsAt": gn(c, "effective_at"), "endsAt": gn(c, "effective_at") + 1,
                "timezone": cv(c, "timezone"),
                "departmentId": cv(c, "department_id"), "branchId": cv(c, "branch_id"),
                "participants": [{"id": gs(c, "person_id"), "name": gs(c, "person_name")}],
                "owner": gs(c, "person_name"), "status": cv(c, "status"),
                "version": cv(c, "version"),
                "permittedActions": ["lifecycle.open"],
                "href": format!("/people?case={}", uri_component(&gs(c, "id"))),
                "warnings": [], "history": [],
            })
        };
        let effective = gn(c, "effective_at");
        if gs(c, "kind") == "onboarding" && effective >= ctx.from_ms && effective < ctx.to_ms {
            let mut item = base("start", "start", format!("{} · Start date", gs(c, "person_name")));
            if effective > ctx.now && effective < ctx.now + 7 * 86_400_000 {
                item["warnings"] = json!(["Starting within 7 days"]);
            }
            items.push(item);
        }
        if let Some(last_day) = go(c, "last_day")
            && last_day >= ctx.from
            && last_day < ctx.to
        {
            let mut item = base(
                "last-day",
                "last_day",
                format!("{} · Last working day", gs(c, "person_name")),
            );
            item["allDay"] = json!(true);
            item["startDate"] = json!(last_day);
            item["endDate"] = json!(add_days(&last_day, 1));
            item["startsAt"] = Value::Null;
            item["endsAt"] = Value::Null;
            if last_day >= ctx.from && last_day < add_days(&ctx.from, 7) {
                item["warnings"] = json!(["Approaching departure"]);
            }
            items.push(item);
        }
        if let Some(cutoff) = gon(c, "cutoff_at")
            && cutoff >= ctx.from_ms
            && cutoff < ctx.to_ms
        {
            let mut item = base(
                "cutoff",
                "cutoff",
                format!(
                    "{} · {}",
                    gs(c, "person_name"),
                    if gs(c, "departure_reason") == "retirement" {
                        "Retirement & access cutoff"
                    } else {
                        "ERPX access cutoff"
                    }
                ),
            );
            item["startsAt"] = json!(cutoff);
            item["endsAt"] = json!(cutoff + 1);
            item["status"] = json!(if gon(c, "restored_at").is_some() {
                "restored"
            } else if cutoff <= ctx.now {
                "effective"
            } else {
                "scheduled"
            });
            item["description"] =
                json!("ERP access ends at this time independently of checklist and directory work.");
            items.push(item);
        }
        if let Some(directory) = gon(c, "directory_at")
            && directory >= ctx.from_ms
            && directory < ctx.to_ms
        {
            let mut item = base(
                "directory",
                "directory",
                format!("{} · Verified directory operation", gs(c, "person_name")),
            );
            item["startsAt"] = json!(directory);
            item["endsAt"] = json!(directory + 1);
            item["status"] = json!("verified");
            item["description"] =
                json!("A directory disable operation was verified. This does not change the ERPX access cutoff.");
            items.push(item);
        }
    }
    Ok(items)
}

fn purchased_filter(items: &mut [Value], manual: &ManualAccess) {
    for item in items.iter_mut() {
        if let Some(actions) = item.get_mut("permittedActions").and_then(Value::as_array_mut) {
            actions.retain(|action| {
                let name = action.as_str().unwrap_or_default();
                if matches!(name, "appointment.save" | "announcement.save" | "announcement.published") {
                    manual.new_work
                } else {
                    manual.settle_existing
                }
            });
        }
    }
}

#[derive(Clone)]
struct Rule {
    frequency: String,
    interval: i64,
    weekdays: Vec<i64>,
    end_kind: String,
    occurrence_count: Option<i64>,
    until_date: Option<String>,
}

fn rule_json(rule: &Rule) -> Value {
    json!({
        "frequency": rule.frequency,
        "intervalCount": rule.interval,
        "weekdays": rule.weekdays,
        "endKind": rule.end_kind,
        "occurrenceCount": rule.occurrence_count,
        "untilDate": rule.until_date,
    })
}

fn series_matches(date: &str, start: &str, rule: &Rule) -> bool {
    let (y, m, d) = parse_ymd(date);
    let (sy, sm, sd) = parse_ymd(start);
    let delta = days_from_civil(y, m, d) - days_from_civil(sy, sm, sd);
    if delta < 0 || rule.interval <= 0 {
        return false;
    }
    match rule.frequency.as_str() {
        "daily" => delta % rule.interval == 0,
        "weekly" => {
            delta.div_euclid(7) % rule.interval == 0
                && if rule.weekdays.is_empty() {
                    weekday_mon1(date) == weekday_mon1(start)
                } else {
                    rule.weekdays.contains(&weekday_mon1(date))
                }
        }
        "monthly" => ((y - sy) * 12 + m as i64 - sm as i64) % rule.interval == 0 && d == sd,
        "yearly" => (y - sy) % rule.interval == 0 && m == sm && d == sd,
        _ => false,
    }
}

struct ExpandSeries<'a> {
    company: &'a str,
    start_local: &'a str,
    end_local: &'a str,
    timezone: &'a str,
    rule: &'a Rule,
    from_ms: i64,
    to_ms: i64,
    limit: i64,
}

async fn expand_series(
    connection: &mut PgConnection,
    expand: ExpandSeries<'_>,
) -> Result<Vec<(String, i64, i64)>, BusinessError> {
    let ExpandSeries {
        company,
        start_local,
        end_local,
        timezone,
        rule,
        from_ms,
        to_ms,
        limit,
    } = expand;
    let duration = local_minutes(end_local) - local_minutes(start_local);
    if duration <= 0 || duration > 31 * 1440 {
        return Err(BusinessError::invalid(
            "WORK_CALENDAR_READ_INVALID",
            "Invalid recurrence duration.",
        ));
    }
    let start_date = &start_local[..10];
    let (sy, sm, sd) = civil_from_days((to_ms + 31 * 86_400_000).div_euclid(86_400_000));
    let stop_date = fmt_ymd(sy, sm, sd);
    let mut result: Vec<(String, i64, i64)> = Vec::new();
    let mut date = start_date.to_owned();
    let mut ordinal: i64 = 0;
    let mut examined: i64 = 0;
    while date.as_str() <= stop_date.as_str() && examined < 400_000 {
        examined += 1;
        if rule.end_kind == "until"
            && let Some(until) = &rule.until_date
            && date.as_str() > until.as_str()
        {
            break;
        }
        if series_matches(&date, start_date, rule) {
            ordinal += 1;
            if rule.end_kind == "count"
                && let Some(count) = rule.occurrence_count
                && count != 0
                && ordinal > count
            {
                break;
            }
            let key = format!("{date}{}", &start_local[10..]);
            let finish = add_local_minutes(&key, duration);
            // DST-gap wall times: PG shifts instead of throwing (OC167
            // documented deviation); conversion failures skip the slot.
            if let Ok((starts_at, ends_at)) = instants(connection, company, &key, timezone, &finish).await
                && ends_at > starts_at
                && starts_at < to_ms
                && ends_at > from_ms
            {
                result.push((key, starts_at, ends_at));
                if (result.len() as i64) >= limit {
                    break;
                }
            }
        }
        date = add_days(&date, 1);
    }
    Ok(result)
}

fn announcement_audience(access: &LocalAccess, actor: &CalendarActor) -> Vec<String> {
    let mut ids = access.scope_ids.clone();
    let roots: Vec<&str> = match (&actor.department_id, &actor.branch_id) {
        (Some(dept), _) => vec![dept.as_str()],
        (None, Some(branch)) => vec![branch.as_str()],
        _ => Vec::new(),
    };
    for root in roots {
        let mut next: Option<String> = Some(root.to_owned());
        let mut seen: Vec<String> = Vec::new();
        while let Some(current) = next {
            if seen.contains(&current) {
                break;
            }
            seen.push(current.clone());
            if !ids.contains(&current) {
                ids.push(current.clone());
            }
            next = access
                .nodes
                .iter()
                .find(|n| n.id == current)
                .and_then(|n| n.parent_id.clone());
        }
    }
    ids
}

fn announcement_item(row: &Value, ctx: &Ctx<'_>, manage: bool) -> Value {
    let a = ctx.actor;
    let in_scope = ctx
        .access
        .scope_ids
        .contains(&go(row, "department_id").or_else(|| go(row, "branch_id")).unwrap_or_else(|| a.company_id.clone()));
    json!({
        "id": format!("announcement:{}", gs(row, "id")),
        "source": "announcements", "sourceId": gs(row, "id"), "kind": "announcement",
        "title": gs(row, "title"), "description": gs(row, "content"),
        "allDay": true, "startDate": gs(row, "start_date"),
        "endDate": add_days(&gs(row, "end_date"), 1),
        "startsAt": Value::Null, "endsAt": Value::Null, "timezone": "Asia/Bangkok",
        "departmentId": cv(row, "department_id"), "branchId": cv(row, "branch_id"),
        "participants": [], "owner": gs(row, "owner_name"),
        "status": cv(row, "status"), "version": cv(row, "version"),
        "permittedActions": if manage && in_scope {
            if gs(row, "status") == "published" {
                json!(["announcement.save", "announcement.reschedule", "announcement.withdrawn"])
            } else {
                json!(["announcement.save", "announcement.reschedule", "announcement.published"])
            }
        } else {
            json!([])
        },
        "warnings": [], "history": [],
    })
}

async fn announcement_items(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
    from: &str,
    to: &str,
    search: &str,
    limit: i64,
    published_only: bool,
) -> Result<Vec<Value>, BusinessError> {
    let a = ctx.actor;
    let manage = has_permission(a, "calendar.announcements.publish");
    let audience = announcement_audience(ctx.access, a);
    let rows = exec_rows(
        connection,
        &a.company_id,
        READ_134,
        vec![
            sv(&a.company_id), id_list(&audience), json!(manage && !published_only),
            id_list(&ctx.access.scope_ids), sv(to), sv(from), sv(search), sv(search),
            sv(search), json!(limit),
        ],
    )
    .await?;
    Ok(rows.iter().map(|r| announcement_item(r, ctx, manage)).collect())
}

async fn layer_announcements(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    if let Some(manual) = &ctx.access.manual
        && !manual.history
    {
        return Ok(Vec::new());
    }
    let mut items = announcement_items(ctx, connection, &ctx.from, &ctx.to, &ctx.search, ctx.take, false).await?;
    if let Some(manual) = &ctx.access.manual {
        purchased_filter(&mut items, manual);
    }
    Ok(items)
}

struct AppointmentWarnings<'a> {
    company: &'a str,
    participant_ids: &'a [String],
    start: i64,
    end: i64,
    timezone: &'a str,
    except: &'a str,
    user_ids: &'a [String],
}

async fn appointment_warnings(
    connection: &mut PgConnection,
    warnings: AppointmentWarnings<'_>,
) -> Result<Vec<String>, BusinessError> {
    let AppointmentWarnings {
        company,
        participant_ids,
        start,
        end,
        timezone,
        except,
        user_ids,
    } = warnings;
    let overlap = !exec(
        connection,
        company,
        READ_132,
        vec![sv(company), sv(except), json!(end), json!(start), id_list(participant_ids)],
    )
    .await?
    .is_null();
    let leave = !exec(
        connection,
        company,
        READ_72,
        vec![sv(company), id_list(participant_ids), json!(end), sv(timezone), json!(start), sv(timezone)],
    )
    .await?
    .is_null();
    let account_overlap = if user_ids.is_empty() {
        false
    } else {
        !exec(
            connection,
            company,
            READ_133,
            vec![sv(company), sv(except), json!(end), json!(start), id_list(user_ids)],
        )
        .await?
        .is_null()
    };
    let mut messages = Vec::new();
    if overlap || account_overlap {
        messages.push("An attendee is unavailable during this time.".to_owned());
    }
    if leave {
        messages.push("An attendee has approved absence during this time.".to_owned());
    }
    Ok(messages)
}

async fn layer_appointments(
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    if let Some(manual) = &ctx.access.manual
        && !manual.history
    {
        return Ok(Vec::new());
    }
    let a = ctx.actor;
    let manager = has_permission(a, "calendar.appointments.manage");
    let staff_pid = ctx.access.staff_person_id.clone();
    let rows = exec_rows(
        connection,
        &a.company_id,
        READ_129,
        vec![
            json!(manager), id_list(&ctx.access.scope_ids), ov(&staff_pid), sv(&a.user_id),
            sv(&a.company_id), json!(ctx.to_ms), json!(ctx.from_ms), id_list(&ctx.access.scope_ids),
            sv(&a.user_id), id_list(&ctx.access.scope_ids), json!(ctx.access.availability),
            ov(&ctx.person), ov(&ctx.person), ov(&ctx.person), sv(&ctx.mode), sv(&a.user_id),
            ov(&staff_pid), sv(&ctx.search), sv(&ctx.search), json!(ctx.take),
        ],
    )
    .await?;
    let ids: Vec<String> = rows.iter().map(|r| gs(r, "id")).collect();
    let participants = if ids.is_empty() {
        Vec::new()
    } else {
        exec_rows(
            connection,
            &a.company_id,
            READ_130,
            vec![id_list(&ctx.access.scope_ids), id_list(&ids)],
        )
        .await?
    };
    let series_rows = if ids.is_empty() {
        Vec::new()
    } else {
        exec_rows(connection, &a.company_id, READ_131, vec![sv(&a.company_id), id_list(&ids)]).await?
    };
    let exceptions = if ids.is_empty() {
        Vec::new()
    } else {
        exec_rows(connection, &a.company_id, READ_63, vec![sv(&a.company_id), id_list(&ids)]).await?
    };
    let responses = if ids.is_empty() {
        Vec::new()
    } else {
        exec_rows(connection, &a.company_id, READ_64, vec![sv(&a.company_id), id_list(&ids)]).await?
    };
    let mut items: Vec<Value> = Vec::new();
    for r in &rows {
        let full = gb(r, "full_detail");
        let manage = ctx.access.within_scope(
            go(r, "branch_id").as_deref(),
            go(r, "department_id").as_deref(),
            &a.company_id,
        ) && (manager
            || (staff_pid.is_some() && go(r, "organizer_person_id") == staff_pid)
            || gs(r, "created_by") == a.user_id);
        let attendee_rows: Vec<&Value> = participants
            .iter()
            .filter(|p| gs(p, "appointment_id") == gs(r, "id"))
            .collect();
        let own = attendee_rows
            .iter()
            .find(|p| gs(p, "user_id") == a.user_id)
            .copied();
        let rule: Option<Rule> = series_rows
            .iter()
            .find(|s| gs(s, "appointment_id") == gs(r, "id"))
            .map(|s| Rule {
                frequency: gs(s, "frequency"),
                interval: gn(s, "interval_count"),
                weekdays: {
                    let text = gs(s, "weekdays");
                    if text.is_empty() {
                        Vec::new()
                    } else {
                        text.split(',').filter_map(|v| v.trim().parse().ok()).collect()
                    }
                },
                end_kind: gs(s, "end_kind"),
                occurrence_count: gon(s, "occurrence_count"),
                until_date: go(s, "until_date"),
            });
        let tz = gs(r, "timezone");
        let starts0 = gn(r, "starts_at");
        let ends0 = gn(r, "ends_at");
        let start_local = local_at(connection, &a.company_id, starts0, &tz).await?;
        let end_local = local_at(connection, &a.company_id, ends0, &tz).await?;
        let mut occurrences: Vec<(String, i64, i64)> = match &rule {
            Some(rule) => {
                expand_series(
                    connection,
                    ExpandSeries {
                        company: &a.company_id,
                        start_local: &start_local,
                        end_local: &end_local,
                        timezone: &tz,
                        rule,
                        from_ms: ctx.from_ms,
                        to_ms: ctx.to_ms,
                        limit: ctx.take,
                    },
                )
                .await?
            }
            None => vec![(start_local.clone(), starts0, ends0)],
        };
        if rule.is_some() {
            let known: Vec<String> = occurrences.iter().map(|(k, _, _)| k.clone()).collect();
            for change in exceptions.iter().filter(|e| {
                gs(e, "appointment_id") == gs(r, "id")
                    && !gb(e, "cancelled")
                    && go(e, "start_local").is_some()
                    && go(e, "end_local").is_some()
                    && !known.contains(&gs(e, "occurrence_key"))
            }) {
                if let Ok((s, e)) = instants(
                    connection,
                    &a.company_id,
                    &gs(change, "start_local"),
                    &tz,
                    &gs(change, "end_local"),
                )
                .await
                    && s < ctx.to_ms
                    && e > ctx.from_ms
                {
                    occurrences.push((gs(change, "occurrence_key"), s, e));
                }
            }
        }
        for (key, occ_start, occ_end) in &occurrences {
            let change = exceptions.iter().find(|e| {
                gs(e, "appointment_id") == gs(r, "id") && gs(e, "occurrence_key") == *key
            });
            if change.is_some_and(|e| gb(e, "cancelled")) {
                continue;
            }
            let (mut starts_at, mut ends_at) = (*occ_start, *occ_end);
            if let Some(change) = change
                && let (Some(cs), Some(ce)) = (go(change, "start_local"), go(change, "end_local"))
            {
                match instants(connection, &a.company_id, &cs, &tz, &ce).await {
                    Ok((s, e)) => {
                        starts_at = s;
                        ends_at = e;
                    }
                    Err(_) => continue,
                }
            }
            if starts_at >= ctx.to_ms || ends_at <= ctx.from_ms {
                continue;
            }
            let my_response = responses
                .iter()
                .find(|x| {
                    gs(x, "appointment_id") == gs(r, "id")
                        && gs(x, "occurrence_key") == *key
                        && gs(x, "user_id") == a.user_id
                })
                .map(|x| gs(x, "response"))
                .or_else(|| own.map(|p| gs(p, "response")));
            if ctx.mode == "mine"
                && own.is_none_or(|p| gs(p, "attendance") != "organizer")
                && my_response.as_deref() == Some("declined")
            {
                continue;
            }
            let all_day = gb(r, "all_day");
            let (start_date, end_date) = if all_day {
                let s_local = local_at(connection, &a.company_id, starts_at, &tz).await?;
                let e_local = local_at(connection, &a.company_id, ends_at, &tz).await?;
                (json!(&s_local[..10]), json!(&e_local[..10]))
            } else {
                (Value::Null, Value::Null)
            };
            let status = if full {
                cv(r, "status")
            } else if gs(r, "status") == "scheduled" {
                json!("busy")
            } else {
                json!("unavailable")
            };
            let mut actions: Vec<Value> = Vec::new();
            if full && gs(r, "status") == "scheduled" {
                if manage {
                    actions.extend([
                        json!("appointment.save"),
                        json!("appointment.reschedule"),
                        json!("appointment.cancelled"),
                    ]);
                    if starts0 <= ctx.now {
                        actions.extend([json!("appointment.completed"), json!("appointment.no_show")]);
                    }
                }
                if own.is_some_and(|p| gs(p, "attendance") != "organizer") {
                    actions.extend([json!("appointment.respond"), json!("appointment.reminder.set")]);
                }
            }
            let guests = match r.get("guests") {
                Some(Value::String(text)) => {
                    serde_json::from_str(text).unwrap_or(Value::Null)
                }
                Some(other) => other.clone(),
                None => Value::Null,
            };
            let mut item = json!({
                "id": if rule.is_some() {
                    format!("appointment:{}@{}", gs(r, "id"), key)
                } else {
                    format!("appointment:{}", gs(r, "id"))
                },
                "source": "appointments",
                "sourceId": gs(r, "id"),
                "kind": "appointment",
                "title": if full { gs(r, "title") } else { "Busy".to_owned() },
                "allDay": all_day,
                "startDate": start_date,
                "endDate": end_date,
                "startsAt": starts_at,
                "endsAt": ends_at,
                "timezone": tz,
                "departmentId": if full { cv(r, "department_id") } else { Value::Null },
                "branchId": if full { cv(r, "branch_id") } else { Value::Null },
                "participants": attendee_rows.iter()
                    .filter(|p| full || gb(p, "in_scope"))
                    .map(|p| json!({
                        "id": go(p, "person_id").unwrap_or_else(|| gs(p, "user_id")),
                        "name": go(p, "name").unwrap_or_else(|| "Colleague".to_owned()),
                    }))
                    .collect::<Vec<_>>(),
                "owner": if full {
                    json!(go(r, "organizer_name").unwrap_or_else(|| "Organizer".to_owned()))
                } else {
                    Value::Null
                },
                "status": status,
                "version": if full { gn(r, "version") } else { 0 },
                "permittedActions": actions,
                "warnings": [],
                "history": [],
                "redacted": !full,
            });
            if full {
                item["description"] = json!(gs(r, "description"));
            }
            if let Some(rule) = &rule {
                item["occurrenceId"] = json!(key);
                item["seriesId"] = json!(gs(r, "id"));
                item["recurrence"] = rule_json(rule);
            }
            if full && let Some(response) = &my_response {
                item["myResponse"] = json!(response);
            }
            if full {
                let mut details = json!({
                    "location": cv(r, "location"),
                    "meetingUrl": cv(r, "meeting_url"),
                    "guests": guests,
                    "private": cv(r, "private"),
                    "attendees": attendee_rows.iter().map(|p| json!({
                        "userId": gs(p, "user_id"),
                        "name": go(p, "name").unwrap_or_else(|| "Colleague".to_owned()),
                        "attendance": gs(p, "attendance"),
                        "response": responses.iter()
                            .find(|x| gs(x, "appointment_id") == gs(r, "id")
                                && gs(x, "occurrence_key") == *key
                                && gs(x, "user_id") == gs(p, "user_id"))
                            .map(|x| gs(x, "response"))
                            .unwrap_or_else(|| gs(p, "response")),
                    })).collect::<Vec<_>>(),
                });
                if let Some(organizer) = go(r, "organizer_person_id") {
                    details["organizerPersonId"] = json!(organizer);
                }
                item["details"] = details;
            }
            let redacted = !full;
            let busy = item["status"] == json!("busy");
            if !redacted || busy {
                items.push(item);
            }
        }
    }
    if let Some(manual) = &ctx.access.manual {
        purchased_filter(&mut items, manual);
    }
    Ok(items)
}

async fn run_layer(
    layer: &str,
    ctx: &Ctx<'_>,
    connection: &mut PgConnection,
) -> Result<Vec<Value>, BusinessError> {
    match layer {
        "support" => layer_support(ctx, connection).await,
        "crm" => layer_crm(ctx, connection).await,
        "customer_followups" => layer_followups(ctx, connection).await,
        "stock_transit" => layer_transit(ctx, connection).await,
        "supplier_promises" => layer_promises(ctx, connection).await,
        "procurement_rfqs" => layer_rfqs(ctx, connection).await,
        "supplier_bills" => layer_bills(ctx, connection).await,
        "quality_holds" => layer_quality(ctx, connection).await,
        "supplier_batches" => layer_batches(ctx, connection).await,
        "refunds" => layer_refunds(ctx, connection).await,
        "maintenance" => layer_maintenance(ctx, connection).await,
        "legal" => layer_legal(ctx, connection).await,
        "roster" => layer_roster(ctx, connection).await,
        "leave" => layer_leave(ctx, connection).await,
        "appointments" => layer_appointments(ctx, connection).await,
        "announcements" => layer_announcements(ctx, connection).await,
        "lifecycle" => layer_lifecycle(ctx, connection).await,
        _ => Ok(Vec::new()),
    }
}

fn capitalize_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn is_redacted(item: &Value) -> bool {
    item.get("redacted").and_then(Value::as_bool).unwrap_or(false)
}

fn append_history(page: &mut [Value], rows: &[Value]) {
    for item in page.iter_mut() {
        if is_redacted(item) {
            continue;
        }
        let source_id = gs(item, "sourceId");
        let mut entries: Vec<Value> = rows
            .iter()
            .filter(|h| gs(h, "record_id") == source_id)
            .map(|h| {
                json!({
                    "action": gs(h, "action"),
                    "actor": gs(h, "actor"),
                    "at": gn(h, "at"),
                })
            })
            .collect();
        if let Some(history) = item.get_mut("history").and_then(Value::as_array_mut) {
            history.append(&mut entries);
        }
    }
}

async fn calendar_data(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    input: CalendarQueryInput,
    clock: &Arc<dyn Clock + Send + Sync>,
    pinned: Option<PackageEnforcementMode>,
) -> Result<Value, BusinessError> {
    let now = clock.now().get();
    let date = input.date.clone().unwrap_or_else(|| bangkok_today(now));
    let mut access = build_access(connection, actor, clock, pinned, true).await?;
    let mode = match &input.preset {
        Some(preset) => {
            if preset == "mine" {
                "mine".to_owned()
            } else {
                "team".to_owned()
            }
        }
        None => match &input.mode {
            Some(mode) => mode.clone(),
            None => {
                if access.team_default {
                    "team".to_owned()
                } else {
                    "mine".to_owned()
                }
            }
        },
    };
    if let Some(node) = &input.node {
        if !access.scope_ids.contains(node) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "CALENDAR_FORBIDDEN",
                "Choose a unit in this workspace.",
            ));
        }
        let selected = descendants(&access.nodes, node);
        access.scope_ids.retain(|id| selected.contains(id));
        access.roster_ids.retain(|id| selected.contains(id));
    }
    if let Some(person) = &input.person {
        let probe = exec(
            connection,
            &actor.company_id,
            READ_71,
            vec![sv(person), sv(&actor.company_id), id_list(&access.people_ids)],
        )
        .await?;
        if probe.is_null() {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "CALENDAR_FORBIDDEN",
                "This person is outside your calendar people scope.",
            ));
        }
    }
    let (from, to) = calendar_range(&date, &input.view);
    let (from_ms, to_ms) = instants(connection, &actor.company_id, &from, &input.timezone, &to).await?;
    let take = input.cursor + input.limit + 1;
    let ctx = Ctx {
        actor,
        access: &access,
        mode: mode.clone(),
        person: input.person.clone(),
        search: input.search.clone(),
        timezone: input.timezone.clone(),
        from: from.clone(),
        to: to.clone(),
        from_ms,
        to_ms,
        take,
        pinned,
        now,
    };
    let selected: Vec<&str> = CALENDAR_LAYERS
        .iter()
        .copied()
        .filter(|layer| input.layers.iter().any(|l| l == layer))
        .collect();
    let mut sources: Vec<Value> = Vec::new();
    let mut all: Vec<Value> = Vec::new();
    for layer in &selected {
        match run_layer(layer, &ctx, connection).await {
            Ok(items) => {
                sources.push(json!({"source": layer, "status": "ready"}));
                all.extend(items);
            }
            Err(_) => {
                sources.push(json!({
                    "source": layer,
                    "status": "error",
                    "message": format!(
                        "{} could not be loaded. Refresh to retry.",
                        capitalize_first(layer)
                    ),
                }));
            }
        }
    }
    // TS Map semantics: a later duplicate overwrites the value at the
    // first insertion position; the id sort then fixes the final order.
    let mut unique: Vec<Value> = Vec::new();
    let mut positions: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for item in all {
        let id = gs(&item, "id");
        match positions.get(&id) {
            Some(&index) => unique[index] = item,
            None => {
                positions.insert(id, unique.len());
                unique.push(item);
            }
        }
    }
    unique.sort_by_key(|x| gs(x, "id"));
    let cursor = input.cursor.max(0) as usize;
    let limit = input.limit.max(0) as usize;
    let total = unique.len();
    let mut page: Vec<Value> = unique.into_iter().skip(cursor).take(limit).collect();
    let next_cursor = if total > cursor + limit {
        json!(input.cursor + input.limit)
    } else {
        Value::Null
    };
    for item in &mut page {
        if gs(item, "source") == "appointments"
            && !is_redacted(item)
            && gs(item, "status") == "scheduled"
            && let (Some(start), Some(end)) = (gon(item, "startsAt"), gon(item, "endsAt"))
        {
            let participant_ids: Vec<String> = item
                .get("participants")
                .and_then(Value::as_array)
                .map(|list| list.iter().map(|p| gs(p, "id")).collect())
                .unwrap_or_default();
            let user_ids: Vec<String> = item
                .pointer("/details/attendees")
                .and_then(Value::as_array)
                .map(|list| list.iter().map(|p| gs(p, "userId")).collect())
                .unwrap_or_default();
            let tz = gs(item, "timezone");
            let source_id = gs(item, "sourceId");
            let messages = appointment_warnings(
                connection,
                AppointmentWarnings {
                    company: &actor.company_id,
                    participant_ids: &participant_ids,
                    start,
                    end,
                    timezone: &tz,
                    except: &source_id,
                    user_ids: &user_ids,
                },
            )
            .await?;
            if let Some(warnings) = item.get_mut("warnings").and_then(Value::as_array_mut) {
                warnings.extend(messages.into_iter().map(|m| json!(m)));
            }
        }
        if gs(item, "source") == "roster"
            && let (Some(start), Some(end)) = (gon(item, "startsAt"), gon(item, "endsAt"))
        {
            let pp_ids: Vec<String> = item
                .get("participants")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .map(|p| gs(p, "id"))
                        .filter(|id| access.availability || Some(id) == access.staff_person_id.as_ref())
                        .collect()
                })
                .unwrap_or_default();
            if !pp_ids.is_empty() {
                let tz = gs(item, "timezone");
                let witness = exec(
                    connection,
                    &actor.company_id,
                    READ_72,
                    vec![
                        sv(&actor.company_id), id_list(&pp_ids), json!(end), sv(&tz),
                        json!(start), sv(&tz),
                    ],
                )
                .await?;
                if !witness.is_null()
                    && let Some(warnings) = item.get_mut("warnings").and_then(Value::as_array_mut)
                {
                    warnings.push(json!("Assigned staff have approved absence during this shift."));
                }
            }
        }
    }
    let legacy_ids: Vec<String> = page
        .iter()
        .filter(|x| {
            !is_redacted(x) && matches!(gs(x, "source").as_str(), "roster" | "leave" | "lifecycle")
        })
        .map(|x| gs(x, "sourceId"))
        .collect();
    if !legacy_ids.is_empty() {
        let rows = exec_rows(
            connection,
            &actor.company_id,
            READ_73,
            vec![sv(&actor.company_id), sv(&actor.company_id), id_list(&legacy_ids)],
        )
        .await?;
        append_history(&mut page, &rows);
    }
    let history_ids: Vec<String> = page
        .iter()
        .filter(|x| {
            !is_redacted(x)
                && matches!(gs(x, "kind").as_str(), "appointment" | "announcement" | "task")
        })
        .map(|x| gs(x, "sourceId"))
        .collect();
    if !history_ids.is_empty() {
        let rows = exec_rows(
            connection,
            &actor.company_id,
            READ_69,
            vec![sv(&actor.company_id), id_list(&history_ids)],
        )
        .await?;
        append_history(&mut page, &rows);
    }
    let shifts: Vec<&Value> = page
        .iter()
        .filter(|x| gs(x, "source") == "roster")
        .collect();
    let coverage = json!({
        "shifts": shifts.len(),
        "assigned": shifts.iter().map(|s| gn(s, "assigned")).sum::<i64>(),
        "open": shifts
            .iter()
            .map(|s| (gn(s, "capacity") - gn(s, "assigned")).max(0))
            .sum::<i64>(),
        "warnings": page
            .iter()
            .filter(|s| s.get("warnings").and_then(Value::as_array).is_some_and(|w| !w.is_empty()))
            .count(),
        "partial": !next_cursor.is_null()
            || input.cursor > 0
            || sources.iter().any(|s| gs(s, "status") == "error"),
    });
    let mut query = json!({
        "date": date,
        "view": input.view,
        "hierarchy": input.hierarchy,
        "mode": mode,
        "search": input.search,
        "layers": input.layers.join(","),
        "timezone": input.timezone,
        "cursor": input.cursor,
        "limit": input.limit,
    });
    if let Some(preset) = &input.preset {
        query["preset"] = json!(preset);
    }
    if let Some(person) = &input.person {
        query["person"] = json!(person);
    }
    if let Some(node) = &input.node {
        query["node"] = json!(node);
    }
    let manual_new_work = access.manual.as_ref().is_none_or(|m| m.new_work);
    let mut result = json!({
        "query": query,
        "from": from,
        "to": to,
        "items": page,
        "nextCursor": next_cursor,
        "sources": sources,
        "coverage": coverage,
        "selfPersonId": access.staff_person_id.clone().map_or(Value::Null, |v| json!(v)),
        "canManageRoster": has_permission(actor, "roster.manage"),
        "canSchedule": manual_new_work,
        "canAnnounce": has_permission(actor, "calendar.announcements.publish") && manual_new_work,
        "teamDefault": access.team_default,
    });
    if let Some(manual) = &access.manual {
        result["purchase"] = manual.to_json();
    }
    Ok(result)
}

async fn calendar_availability(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    user_ids: Vec<String>,
    from_ms: i64,
    to_ms: i64,
    now: i64,
) -> Result<Value, BusinessError> {
    let mut deduped: Vec<String> = Vec::new();
    for id in user_ids {
        if !deduped.contains(&id) {
            deduped.push(id);
        }
    }
    deduped.truncate(100);
    let mut active_binds = vec![sv(&actor.company_id), sv(&deduped.join(","))];
    active_binds.push(json!(now));
    active_binds.push(json!(now));
    let active = exec_rows(connection, &actor.company_id, READ_137, active_binds).await?;
    if active.len() != deduped.len() {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "INVITEE_UNAVAILABLE",
            "Choose active Company accounts.",
        ));
    }
    let mut source_binds = vec![sv(&actor.company_id), json!(to_ms)];
    source_binds.extend(deduped.iter().map(|id| sv(id)));
    let sources = exec_rows(connection, &actor.company_id, READ_138, source_binds).await?;
    let mut intervals: Vec<Value> = Vec::new();
    let push_interval = |intervals: &mut Vec<Value>, user_id: &str, start: i64, end: i64| {
        intervals.push(json!({
            "userId": user_id,
            "startsAt": start.max(from_ms),
            "endsAt": end.min(to_ms),
        }));
    };
    for row in &sources {
        let user_id = gs(row, "user_id");
        let starts_at = gn(row, "starts_at");
        let ends_at = gn(row, "ends_at");
        let Some(frequency) = go(row, "frequency") else {
            if ends_at > from_ms {
                push_interval(&mut intervals, &user_id, starts_at, ends_at);
            }
            continue;
        };
        let tz = gs(row, "timezone");
        let rule = Rule {
            frequency,
            interval: gn(row, "interval_count"),
            weekdays: {
                let text = gs(row, "weekdays");
                if text.is_empty() {
                    Vec::new()
                } else {
                    text.split(',').filter_map(|v| v.trim().parse().ok()).collect()
                }
            },
            end_kind: gs(row, "end_kind"),
            occurrence_count: gon(row, "occurrence_count"),
            until_date: go(row, "until_date"),
        };
        let start_local = local_at(connection, &actor.company_id, starts_at, &tz).await?;
        let end_local = local_at(connection, &actor.company_id, ends_at, &tz).await?;
        let occurrences = expand_series(
            connection,
            ExpandSeries {
                company: &actor.company_id,
                start_local: &start_local,
                end_local: &end_local,
                timezone: &tz,
                rule: &rule,
                from_ms,
                to_ms,
                limit: 500,
            },
        )
        .await?;
        let mut considered: Vec<String> = Vec::new();
        for (key, occ_start, occ_end) in &occurrences {
            considered.push(key.clone());
            let exception = exec(
                connection,
                &actor.company_id,
                READ_60,
                vec![sv(&gs(row, "id")), sv(&actor.company_id), sv(key)],
            )
            .await?;
            if gb(&exception, "cancelled") {
                continue;
            }
            let response = exec(
                connection,
                &actor.company_id,
                READ_61,
                vec![sv(&gs(row, "id")), sv(&actor.company_id), sv(key), sv(&user_id)],
            )
            .await?;
            if gs(&response, "response") == "declined" {
                continue;
            }
            let (mut s, mut e) = (*occ_start, *occ_end);
            if let (Some(cs), Some(ce)) = (go(&exception, "start_local"), go(&exception, "end_local")) {
                match instants(connection, &actor.company_id, &cs, &tz, &ce).await {
                    Ok((is, ie)) => {
                        s = is;
                        e = ie;
                    }
                    Err(_) => continue,
                }
            }
            if s < to_ms && e > from_ms {
                push_interval(&mut intervals, &user_id, s, e);
            }
        }
        let moved = exec_rows(
            connection,
            &actor.company_id,
            READ_62,
            vec![sv(&gs(row, "id")), sv(&actor.company_id)],
        )
        .await?;
        for change in &moved {
            let key = gs(change, "occurrence_key");
            if considered.contains(&key) {
                continue;
            }
            let response = exec(
                connection,
                &actor.company_id,
                READ_61,
                vec![sv(&gs(row, "id")), sv(&actor.company_id), sv(&key), sv(&user_id)],
            )
            .await?;
            if gs(&response, "response") == "declined" {
                continue;
            }
            if let Ok((s, e)) = instants(
                connection,
                &actor.company_id,
                &gs(change, "start_local"),
                &tz,
                &gs(change, "end_local"),
            )
            .await
                && s < to_ms
                && e > from_ms
            {
                push_interval(&mut intervals, &user_id, s, e);
            }
        }
    }
    let from_date = {
        let (y, m, d) = civil_from_days((from_ms - 86_400_000).div_euclid(86_400_000));
        fmt_ymd(y, m, d)
    };
    let to_date = {
        let (y, m, d) = civil_from_days((to_ms + 86_400_000).div_euclid(86_400_000));
        fmt_ymd(y, m, d)
    };
    let mut leave_binds = vec![sv(&actor.company_id)];
    leave_binds.extend(deduped.iter().map(|id| sv(id)));
    leave_binds.push(sv(&from_date));
    leave_binds.push(sv(&to_date));
    let leave_rows = exec_rows(connection, &actor.company_id, READ_139, leave_binds).await?;
    for row in &leave_rows {
        let leave_date = gs(row, "leave_date");
        let start_local = format!("{leave_date}T00:00");
        let end_local = format!("{}T00:00", add_days(&leave_date, 1));
        if let Ok((s, e)) =
            instants(connection, &actor.company_id, &start_local, "Asia/Bangkok", &end_local).await
            && s < to_ms
            && e > from_ms
        {
            push_interval(&mut intervals, &gs(row, "user_id"), s, e);
        }
    }
    intervals.sort_by_key(|item| gn(item, "startsAt"));
    Ok(json!({"intervals": intervals, "from": from_ms, "to": to_ms}))
}

async fn calendar_hierarchy(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    cursor: i64,
    search: String,
    limit: i64,
    clock: &Arc<dyn Clock + Send + Sync>,
    pinned: Option<PackageEnforcementMode>,
) -> Result<Value, BusinessError> {
    let apps_mode = match pinned {
        Some(mode) => mode,
        None => apps_enforcement_mode()?,
    };
    if apps_mode != PackageEnforcementMode::Disabled {
        require_actor_scope(
            connection,
            actor,
            &actor.company_id,
            actor.branch_id.as_deref(),
            actor.department_id.as_deref(),
        )
        .await
        .map_err(business)?;
    }
    let access = build_access(connection, actor, clock, pinned, false).await?;
    let people = exec_rows(
        connection,
        &actor.company_id,
        READ_74,
        vec![
            sv(&actor.company_id), id_list(&access.people_ids), json!(access.lifecycle_reader),
            sv(&search), sv(&search), json!(limit + 1), json!(cursor),
        ],
    )
    .await?;
    let mut visible = access.people_ids.clone();
    for node in &access.nodes {
        if visible.contains(&node.id) {
            let mut parent = node.parent_id.clone();
            let mut seen: Vec<String> = Vec::new();
            while let Some(current) = parent {
                if seen.contains(&current) {
                    break;
                }
                seen.push(current.clone());
                if !visible.contains(&current) {
                    visible.push(current.clone());
                }
                parent = access
                    .nodes
                    .iter()
                    .find(|n| n.id == current)
                    .and_then(|n| n.parent_id.clone());
            }
        }
    }
    let nodes: Vec<Value> = access
        .nodes
        .iter()
        .filter(|n| visible.contains(&n.id))
        .map(|n| {
            json!({
                "id": n.id,
                "parentId": n.parent_id,
                "name": n.name,
                "kind": n.kind,
                "branchId": n.branch_id,
                "inScope": access.scope_ids.contains(&n.id),
            })
        })
        .collect();
    let total = people.len() as i64;
    let page: Vec<Value> = people.into_iter().take(limit.max(0) as usize).collect();
    Ok(json!({
        "nodes": nodes,
        "people": page,
        "nextCursor": if total > limit { json!(cursor + limit) } else { Value::Null },
        "selfPersonId": access.staff_person_id.clone().map_or(Value::Null, |v| json!(v)),
    }))
}

async fn published_announcements(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    clock: &Arc<dyn Clock + Send + Sync>,
    pinned: Option<PackageEnforcementMode>,
) -> Result<Value, BusinessError> {
    let now = clock.now().get();
    let access = build_access(connection, actor, clock, pinned, true).await?;
    let day = bangkok_today(now);
    let ctx = Ctx {
        actor,
        access: &access,
        mode: "mine".to_owned(),
        person: None,
        search: String::new(),
        timezone: "Asia/Bangkok".to_owned(),
        from: day.clone(),
        to: add_days(&day, 1),
        from_ms: now,
        to_ms: now,
        take: 30,
        pinned,
        now,
    };
    let items = if access.manual.as_ref().is_some_and(|m| !m.history) {
        Vec::new()
    } else {
        let mut items =
            announcement_items(&ctx, connection, &day, &add_days(&day, 1), "", 30, true).await?;
        if let Some(manual) = &access.manual {
            purchased_filter(&mut items, manual);
        }
        items
    };
    Ok(json!({
        "items": items,
        "sources": [{"source": "announcements", "status": "ready"}],
    }))
}

/// GET dispatch (OC222): the connection-scoped dispatch supplied to
/// `CalendarService::read`, which invokes it exactly once over its own
/// connection, actor and clock (OC328, OC167 §3.2). Pool and transaction
/// ownership stay here; layer/availability/hierarchy/published
/// orchestration lives in this adapter per the OC222 file scope.
async fn calendar_read_dispatch(
    connection: &mut PgConnection,
    actor: CalendarActor,
    kind: CalendarReadKind,
    clock: Arc<dyn Clock + Send + Sync>,
    pinned: Option<PackageEnforcementMode>,
) -> Result<CalendarHttpReadReply, BusinessError> {
    use crate::adapters::collaboration_work_http::canonical_destination_links;
    let now = clock.now().get();
    match kind {
        CalendarReadKind::Data(input) => {
            let value = calendar_data(connection, &actor, *input, &clock, pinned).await?;
            Ok(CalendarHttpReadReply::Data(canonical_destination_links(&value)))
        }
        CalendarReadKind::Availability { user_ids, from, to } => {
            let value =
                calendar_availability(connection, &actor, user_ids, from, to, now).await?;
            Ok(CalendarHttpReadReply::Availability(canonical_destination_links(&value)))
        }
        CalendarReadKind::Hierarchy { cursor, search, limit } => {
            let value =
                calendar_hierarchy(connection, &actor, cursor, search, limit, &clock, pinned).await?;
            Ok(CalendarHttpReadReply::Hierarchy(canonical_destination_links(&value)))
        }
        CalendarReadKind::PublishedAnnouncements => {
            let value = published_announcements(connection, &actor, &clock, pinned).await?;
            Ok(CalendarHttpReadReply::PublishedAnnouncements(canonical_destination_links(&value)))
        }
    }
}

type TxError = PgTransactionError<BusinessError>;

fn source_changed() -> TxError {
    BusinessError::new(
        FailureKind::Conflict,
        "CALENDAR_SOURCE_CHANGED",
        "The original Calendar acknowledgement no longer matches its source.",
    )
    .into()
}

/// Retained announcement record-authority pre-check inside the manual
/// boundary: an existing record must be inside the actor's current
/// scope (else `CALENDAR_SOURCE_CHANGED`) and the actor must hold the
/// publish permission both in snapshot and in the current role plan
/// (else `PERMISSION_REQUIRED`). A create with no stored row skips
/// the check, exactly as retained.
async fn require_announcement_authority(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    company: &CompanyId,
    id: &str,
    existing: bool,
) -> Result<(), TxError> {
    match announcement_authority(connection, id, company.as_str()).await? {
        None => {
            if existing {
                Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "The original Calendar record is unavailable.",
                )
                .into())
            } else {
                Ok(())
            }
        }
        Some((row_company, row_branch, row_department)) => {
            require_actor_scope(
                connection,
                actor,
                &row_company,
                row_branch.as_deref(),
                row_department.as_deref(),
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(_) => BusinessError::new(
                    FailureKind::Forbidden,
                    "CALENDAR_SOURCE_CHANGED",
                    "The original Calendar workspace is outside the selected role.",
                )
                .into(),
                persistence => persistence,
            })?;
            let publishable = actor.has_permission("calendar.announcements.publish")
                && role_publish_allowed(
                    connection,
                    actor.role.as_deref(),
                    company.as_str(),
                )
                .await?;
            if publishable {
                Ok(())
            } else {
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PERMISSION_REQUIRED",
                    "The current role cannot publish or manage Calendar announcements.",
                )
                .into())
            }
        }
    }
}

/// Retained appointment invited-authority pre-check inside the manual
/// boundary (Slice 2 arms): the appointment must exist in the
/// actor's Company, its placement must be inside the actor's current
/// scope (else `CALENDAR_SOURCE_CHANGED`), and the actor must be an
/// invited attendee (else the boundary-text `INVITATION_UNAVAILABLE`).
/// No role-manage/organizer check: the retained boundary returns
/// after the invited check for these two actions.
async fn require_appointment_invited_authority(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    company: &CompanyId,
    id: &str,
) -> Result<(), TxError> {
    let Some((row_company, row_branch, row_department, _created_by, _organizer)) =
        appointment_authority(connection, id, company.as_str()).await?
    else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "The original Calendar record is unavailable.",
        )
        .into());
    };
    require_actor_scope(
        connection,
        actor,
        &row_company,
        row_branch.as_deref(),
        row_department.as_deref(),
    )
    .await
    .map_err(|error| match error {
        PgTransactionError::Business(_) => BusinessError::new(
            FailureKind::Forbidden,
            "CALENDAR_SOURCE_CHANGED",
            "The original Calendar workspace is outside the selected role.",
        )
        .into(),
        persistence => persistence,
    })?;
    if invited_attendee_exists(connection, id, company.as_str(), &actor.user_id).await? {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "INVITATION_UNAVAILABLE",
            "The original Calendar invitation is unavailable.",
        )
        .into())
    }
}

/// Retained appointment manage-authority pre-check inside the manual
/// boundary (Slice 3 lifecycle arms): the appointment must exist when
/// the command is an update/replay, its placement must be inside the
/// actor's current scope (else `CALENDAR_SOURCE_CHANGED`), and the
/// actor must be creator or organizer-person, or hold the manage
/// permission in snapshot and current role plan (else the boundary
/// `PERMISSION_REQUIRED`). A create with no stored row skips.
async fn require_appointment_manage_authority(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    company: &CompanyId,
    id: &str,
    existing: bool,
) -> Result<(), TxError> {
    let Some((row_company, row_branch, row_department, created_by, organizer_person_id)) =
        appointment_authority(connection, id, company.as_str()).await?
    else {
        if existing {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "The original Calendar record is unavailable.",
            )
            .into());
        }
        return Ok(());
    };
    require_actor_scope(
        connection,
        actor,
        &row_company,
        row_branch.as_deref(),
        row_department.as_deref(),
    )
    .await
    .map_err(|error| match error {
        PgTransactionError::Business(_) => BusinessError::new(
            FailureKind::Forbidden,
            "CALENDAR_SOURCE_CHANGED",
            "The original Calendar workspace is outside the selected role.",
        )
        .into(),
        persistence => persistence,
    })?;
    let own = created_by == actor.user_id
        || organizer_person_exists(
            connection,
            organizer_person_id.as_deref(),
            company.as_str(),
            &actor.user_id,
        )
        .await?;
    if own {
        return Ok(());
    }
    let manageable = actor.has_permission("calendar.appointments.manage")
        && role_manage_allowed(connection, actor.role.as_deref(), company.as_str()).await?;
    if manageable {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "The current role cannot manage this original Calendar appointment.",
        )
        .into())
    }
}

fn queued_changed() -> TxError {
    BusinessError::new(
        FailureKind::Forbidden,
        "QUEUED_AUTHORITY_CHANGED",
        "The original queued assignment or principal is no longer current.",
    )
    .into()
}

/// The bound current IAM authority plus its assignment-version stamp
/// (`{...actor, iam: {...current, queuedAssignmentVersion}}`).
struct BoundCalendarIam {
    current: CurrentIamAuthority,
    queued_assignment_version: i64,
}

/// The actor's captured IAM fields for queued step 6. `emergencyUntil`
/// is tri-state: an actor carrying IAM facts captures null-or-number,
/// an actor without any captures `undefined` (skip).
fn captured_from_actor(actor: &CalendarActor) -> CapturedIamAuthority {
    let emergency_until =
        if actor.identity_version.is_some() || actor.role_revision.is_some() || actor.authority {
            Some(actor.emergency_until)
        } else {
            None
        };
    CapturedIamAuthority {
        identity_version: actor.identity_version,
        role_revision: actor.role_revision,
        hr_appointment_version: actor.hr_appointment_version,
        emergency_until,
    }
}

/// The bound snapshot's fields, for the post-dispatch queued recheck.
fn captured_from_current(current: &CurrentIamAuthority) -> CapturedIamAuthority {
    CapturedIamAuthority {
        identity_version: Some(current.identity_version),
        role_revision: Some(current.role_revision),
        hr_appointment_version: current.hr_appointment_version,
        emergency_until: Some(current.emergency_until),
    }
}

/// Phased `requireQueuedAccountAuthority` for one calendar actor:
/// account plan + active context (`require_queued_account_authority_
/// pre_version`), then steps 6–7 (`require_queued_iam_authority`,
/// permission-free), then the assignment-version stamp. Missing
/// assignment/role facts fail closed; a header actor cannot reach
/// here in an enforced boundary because the plain scope plan has
/// already rejected it.
async fn require_queued_account(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    captured: CapturedIamAuthority,
    queued_stamp: Option<i64>,
    now: i64,
) -> Result<BoundCalendarIam, TxError> {
    let assignment_id = actor
        .assignment_id
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(queued_changed)?;
    let role = actor
        .role
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(queued_changed)?;
    let authority = if actor.authority {
        let (Some(session_id), Some(revision), Some(assignment_version)) = (
            actor.session_id.as_deref(),
            actor.revision,
            actor.assignment_version,
        ) else {
            return Err(unavailable().into());
        };
        Some(QueuedWorkAuthority {
            session_id,
            revision,
            assignment_version,
        })
    } else {
        None
    };
    let input = QueuedAccountAuthority {
        assignment_id,
        user_id: &actor.user_id,
        role,
        company_id: &actor.company_id,
        branch_id: actor.branch_id.as_deref(),
        department_id: actor.department_id.as_deref(),
        authority,
        identity_version: captured.identity_version,
        role_revision: captured.role_revision,
        emergency_until: captured.emergency_until.flatten(),
        hr_appointment_version: captured.hr_appointment_version,
        queued_assignment_version: queued_stamp,
    };
    require_queued_account_authority_pre_version(connection, &input, now).await?;
    let current = require_queued_iam_authority(
        connection,
        &QueuedIamAuthority {
            company_id: &actor.company_id,
            user_id: &actor.user_id,
            role,
            session_id: authority.map(|authority| authority.session_id),
            captured,
            permission: None,
            scope: None,
        },
        now,
    )
    .await?;
    let queued = queued_assignment_version(
        connection,
        assignment_id,
        &actor.company_id,
        &actor.user_id,
        role,
    )
    .await?;
    Ok(BoundCalendarIam {
        current,
        queued_assignment_version: queued,
    })
}

fn snapshot_text(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn snapshot_string_list(values: &[String]) -> String {
    let items = values.iter().map(|value| snapshot_text(value)).collect::<Vec<_>>();
    format!("[{}]", items.join(","))
}

fn snapshot_opt_text(fields: &mut Vec<String>, name: &str, value: &Option<String>) {
    if let Some(value) = value {
        fields.push(format!("\"{name}\":{}", snapshot_text(value)));
    }
}

/// The TS `snapshot(bound)` object (`reminder-authority.ts`) in
/// `JSON.stringify` semantics: `undefined` members omitted, `null`
/// members kept (`branchId`/`departmentId`, `emergencyUntil`,
/// `personId`, `freshUntil`). `hrAppointmentVersion` is `undefined`
/// when the current authority has no HR appointment row. Members
/// with no proven actor source are omitted until a port proves them
/// (Slice 2 risk R5: cross-runtime acceptance is still unproven).
fn reminder_snapshot_json(
    actor: &CalendarActor,
    bound: &CurrentIamAuthority,
    queued_assignment_version: i64,
) -> String {
    let mut fields: Vec<String> = Vec::new();
    snapshot_opt_text(&mut fields, "holdingId", &actor.holding_id);
    snapshot_opt_text(&mut fields, "holdingSlug", &actor.holding_slug);
    snapshot_opt_text(&mut fields, "holdingName", &actor.holding_name);
    fields.push(format!("\"companyId\":{}", snapshot_text(&actor.company_id)));
    match &actor.branch_id {
        Some(branch) => fields.push(format!("\"branchId\":{}", snapshot_text(branch))),
        None => fields.push("\"branchId\":null".to_owned()),
    }
    match &actor.department_id {
        Some(department) => {
            fields.push(format!("\"departmentId\":{}", snapshot_text(department)))
        }
        None => fields.push("\"departmentId\":null".to_owned()),
    }
    fields.push(format!("\"userId\":{}", snapshot_text(&actor.user_id)));
    snapshot_opt_text(&mut fields, "assignmentId", &actor.assignment_id);
    snapshot_opt_text(&mut fields, "role", &actor.role);
    if actor.authority {
        let mut authority: Vec<String> = Vec::new();
        if let Some(session) = &actor.session_id {
            authority.push(format!("\"sessionId\":{}", snapshot_text(session)));
        }
        if let Some(revision) = actor.revision {
            authority.push(format!("\"revision\":{revision}"));
        }
        if let Some(version) = actor.assignment_version {
            authority.push(format!("\"assignmentVersion\":{version}"));
        }
        fields.push(format!("\"authority\":{{{}}}", authority.join(",")));
    }
    // `createIamAuthority` key order, with the queued stamp last.
    let mut iam: Vec<String> = Vec::new();
    iam.push(format!(
        "\"personUserIds\":{}",
        snapshot_string_list(&bound.person_user_ids)
    ));
    match bound.emergency_until {
        Some(emergency) => iam.push(format!("\"emergencyUntil\":{emergency}")),
        None => iam.push("\"emergencyUntil\":null".to_owned()),
    }
    iam.push(format!("\"roleRevision\":{}", bound.role_revision));
    iam.push(format!("\"identityVersion\":{}", bound.identity_version));
    iam.push(format!(
        "\"permissions\":{}",
        snapshot_string_list(&bound.permissions)
    ));
    if let Some(hr_version) = bound.hr_appointment_version {
        iam.push(format!("\"hrAppointmentVersion\":{hr_version}"));
    }
    iam.push(format!(
        "\"grantablePermissions\":{}",
        snapshot_string_list(&bound.grantable_permissions)
    ));
    iam.push(format!(
        "\"principalId\":{}",
        snapshot_text(&bound.principal_id)
    ));
    match &bound.person_id {
        Some(person) => iam.push(format!("\"personId\":{}", snapshot_text(person))),
        None => iam.push("\"personId\":null".to_owned()),
    }
    match bound.fresh_until {
        Some(fresh) => iam.push(format!("\"freshUntil\":{fresh}")),
        None => iam.push("\"freshUntil\":null".to_owned()),
    }
    iam.push(format!("\"queuedAssignmentVersion\":{queued_assignment_version}"));
    fields.push(format!("\"iam\":{{{}}}", iam.join(",")));
    snapshot_opt_text(&mut fields, "name", &actor.snapshot_name);
    snapshot_opt_text(&mut fields, "email", &actor.snapshot_email);
    if let Some(scope) = &actor.snapshot_scope_json {
        fields.push(format!("\"scope\":{scope}"));
    }
    snapshot_opt_text(&mut fields, "assignmentScope", &actor.assignment_scope);
    if let Some(inherited) = actor.snapshot_inherited {
        fields.push(format!("\"inherited\":{inherited}"));
    }
    fields.push(format!(
        "\"modules\":{}",
        snapshot_string_list(&actor.modules)
    ));
    fields.push("\"assignments\":[]".to_owned());
    fields.push("\"workspaces\":[]".to_owned());
    format!("{{{}}}", fields.join(","))
}

/// Retained reminder capture (`captureCalendarReminderAuthority`):
/// `appointment.save`/`appointment.reschedule` capture every
/// scheduled reminder recipient of each completed id, a non-null
/// `appointment.reminder.set` captures only the actor's own. The
/// queued account binds first; a missing configuration image fails
/// the boundary. Disabled mode and receipt replay never reach here.
async fn capture_reminder_authority(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    kind: &CalendarCommandKind,
    key: &str,
    ids: &[String],
    now: i64,
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<Option<BoundCalendarIam>, TxError> {
    let single = matches!(
        kind,
        CalendarCommandKind::AppointmentReminderSet {
            minutes: Some(_),
            ..
        }
    );
    let capture = single
        || matches!(
            kind,
            CalendarCommandKind::AppointmentSave(_)
                | CalendarCommandKind::AppointmentReschedule { .. }
        );
    if !capture {
        return Ok(None);
    }
    let bound = require_queued_account(connection, actor, captured_from_actor(actor), None, now)
        .await?;
    let assignment_id = actor
        .assignment_id
        .as_deref()
        .ok_or_else(queued_changed)?;
    for id in ids {
        let recipients: Vec<(String, i64)> = if single {
            reminder_recipient(connection, id, &actor.company_id, &actor.user_id)
                .await?
                .into_iter()
                .collect()
        } else {
            reminder_recipients(connection, id, &actor.company_id).await?
        };
        for (recipient_id, version) in recipients {
            let image = {
                let mut service = CalendarService::new(connection, actor.clone(), clock.clone()).with_ports(Arc::new(CalendarReadPg), Arc::new(CalendarWritePg));
                service
                    .reminder_configuration(id, &recipient_id)
                    .await?
            };
            let Some(image) = image else {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "CALENDAR_REMINDER_SOURCE_CHANGED",
                    "The exact reminder configuration is unavailable.",
                )
                .into());
            };
            let snapshot =
                reminder_snapshot_json(actor, &bound.current, bound.queued_assignment_version);
            let source_hash = Sha256::digest(image.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            reminder_authorization_insert(
                connection,
                key,
                id,
                &recipient_id,
                &actor.company_id,
                &actor.user_id,
                assignment_id,
                kind.action(),
                &snapshot,
                &source_hash,
                version,
                now,
            )
            .await?;
        }
    }
    Ok(Some(bound))
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ManualFamily {
    Announcement,
    Appointment,
    AppointmentLifecycle,
}

fn manual_family(kind: &CalendarCommandKind) -> ManualFamily {
    match kind {
        CalendarCommandKind::AppointmentRespond { .. }
        | CalendarCommandKind::AppointmentReminderSet { .. } => ManualFamily::Appointment,
        CalendarCommandKind::AppointmentSave(_)
        | CalendarCommandKind::AppointmentReschedule { .. }
        | CalendarCommandKind::AppointmentStatusChange { .. } => {
            ManualFamily::AppointmentLifecycle
        }
        _ => ManualFamily::Announcement,
    }
}

async fn family_image(
    connection: &mut PgConnection,
    family: ManualFamily,
    id: &str,
    company: &CompanyId,
) -> Result<Option<String>, TxError> {
    match family {
        ManualFamily::Announcement => {
            announcement_image(connection, id, company.as_str()).await
        }
        ManualFamily::Appointment | ManualFamily::AppointmentLifecycle => {
            appointment_image(connection, id, company.as_str()).await
        }
    }
}

async fn family_version(
    connection: &mut PgConnection,
    family: ManualFamily,
    id: &str,
    company: &CompanyId,
) -> Result<Option<i64>, TxError> {
    match family {
        ManualFamily::Announcement => {
            announcement_version(connection, id, company.as_str()).await
        }
        ManualFamily::Appointment | ManualFamily::AppointmentLifecycle => {
            appointment_version(connection, id, company.as_str()).await
        }
    }
}

/// The manual purchase boundary (`withCalendarPurchasedTransaction`,
/// announcement and Slice 2 appointment-invitation arms, one shared
/// skeleton): source locks, receipt probe for the `history` purpose,
/// current-actor and release plans, record authority, the
/// purchased-capability check through the Commercial capability
/// reader (the sibling `inbox_*` purchase-history pattern) and the
/// Company purchase-command boundary (the sibling Messaging
/// manual-purchase pattern in composition), then the dispatch, then
/// the image/version revalidation. Slice 2 inserts the reminder
/// capture between the completed image and the version recheck, and
/// the queued recheck after the post-dispatch authority, only when
/// capture bound an actor. The finance deferred-effects flush is a
/// no-op by construction here: these dispatches register no finance
/// deferred statements, and the retained flush only toggles finance
/// book-projection constraint timing.
#[allow(clippy::too_many_arguments)]
async fn run_manual_boundary(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    kind: &CalendarCommandKind,
    key: &str,
    holding: &HoldingId,
    mode: PackageEnforcementMode,
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<CalendarCommandReceipt, TxError> {
    let company = CompanyId::new(actor.company_id.clone())
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    lock_calendar_manual_sources(connection, &company).await?;
    let operation = kind.operation();
    let record_id = kind.record_id(key);
    let receipt = calendar_receipt_exists(
        connection,
        key,
        &actor.user_id,
        &operation,
        &record_id,
        company.as_str(),
    )
    .await?;
    let purpose = if receipt {
        CapabilityPurpose::History
    } else if kind.is_new_work() {
        CapabilityPurpose::NewWork
    } else {
        CapabilityPurpose::SettleExisting
    };
    // Retained `current(..., guards=false)` read half plus the release
    // plan. The retained guard assertion batch (work-context and IAM
    // mutation guards) has no native writer; the scope plan executes
    // the read-equivalent currentness predicates those guards encode.
    require_actor_scope(
        connection,
        actor,
        company.as_str(),
        actor.branch_id.as_deref(),
        actor.department_id.as_deref(),
    )
    .await?;
    require_manual_release(connection, company.as_str()).await?;
    let family = manual_family(kind);
    match family {
        ManualFamily::Announcement => {
            require_announcement_authority(
                connection,
                actor,
                &company,
                &record_id,
                kind.supplied_id().is_some() || receipt,
            )
            .await?
        }
        ManualFamily::Appointment => {
            require_appointment_invited_authority(connection, actor, &company, &record_id).await?
        }
        ManualFamily::AppointmentLifecycle => {
            require_appointment_manage_authority(
                connection,
                actor,
                &company,
                &record_id,
                kind.supplied_id().is_some() || receipt,
            )
            .await?
        }
    }
    let catalogue = current_package_catalogue().map_err(TxError::from)?;
    {
        let mut reader =
            PgCapabilityDecisionReader::new(company.clone(), &mut *connection, &catalogue);
        reader
            .require(
                "work.calendar",
                purpose,
                mode,
                TimestampMillis::new(clock.now().get()),
            )
            .await?;
    }
    let mut boundary = PurchaseCommandBoundary::new(
        mode,
        format!("calendar-purchase:{key}"),
        PurchaseCommandScope {
            company_id: company.clone(),
            capability: "work.calendar".into(),
            purpose,
        },
    )
    .map_err(TxError::from)?
    .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
    boundary.begin(connection, holding, &catalogue).await?;
    let result = {
        let mut service = CalendarService::new(connection, actor.clone(), clock.clone()).with_ports(Arc::new(CalendarReadPg), Arc::new(CalendarWritePg));
        match family {
            ManualFamily::Announcement => service.write_announcement(kind, key).await?,
            ManualFamily::Appointment => {
                service.write_appointment_invitation(kind, key).await?
            }
            ManualFamily::AppointmentLifecycle => {
                service.write_appointment_lifecycle(kind, key).await?
            }
        }
    };
    // Retained completed-id set: the command id and the result id
    // (deduped), plus the future-split child `calendar-{key}` when
    // that row actually exists. Announcement and Slice 2 invitation
    // results always name the command id, so their set is the
    // single result id exactly as before.
    let mut ids: Vec<String> = Vec::new();
    for candidate in [&record_id, &result.id] {
        if (family == ManualFamily::AppointmentLifecycle || candidate == &result.id)
            && !ids.contains(candidate) {
                ids.push(candidate.clone());
            }
    }
    if matches!(
        kind,
        CalendarCommandKind::AppointmentReschedule {
            scope: Some(ChangeScope::Future),
            occurrence_id: Some(_),
            ..
        }
    ) {
        let child = format!("calendar-{key}");
        if !ids.contains(&child)
            && appointment_exists(connection, &child, company.as_str()).await?
        {
            ids.push(child);
        }
    }
    let mut completed: Vec<Option<String>> = Vec::with_capacity(ids.len());
    for completed_id in &ids {
        completed.push(family_image(connection, family, completed_id, &company).await?);
    }
    // Reminder capture, between the completed images and the
    // version recheck exactly as retained; skipped on receipt replay
    // and for every non-capturing command.
    let bound = match family {
        ManualFamily::Appointment | ManualFamily::AppointmentLifecycle if !receipt => {
            capture_reminder_authority(
                connection,
                actor,
                kind,
                key,
                &ids,
                clock.now().get(),
                clock.clone(),
            )
            .await?
        }
        _ => None,
    };
    if !receipt && family_version(connection, family, &result.id, &company).await? != Some(result.version) {
        return Err(source_changed());
    }
    // Finance deferred-effects flush: no-op by construction (see the
    // fn doc); the images below are re-read at the same point the
    // retained boundary re-reads them after flushing.
    for (index, completed_id) in ids.iter().enumerate() {
        if completed[index].is_none()
            || family_image(connection, family, completed_id, &company).await? != completed[index]
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "CALENDAR_SOURCE_CHANGED",
                "The completed Calendar source changed during deferred effects.",
            )
            .into());
        }
    }
    require_actor_scope(
        connection,
        actor,
        company.as_str(),
        actor.branch_id.as_deref(),
        actor.department_id.as_deref(),
    )
    .await?;
    require_manual_release(connection, company.as_str()).await?;
    match family {
        ManualFamily::Announcement => {
            require_announcement_authority(connection, actor, &company, &result.id, true).await?
        }
        ManualFamily::Appointment => {
            require_appointment_invited_authority(connection, actor, &company, &result.id).await?
        }
        ManualFamily::AppointmentLifecycle => {
            require_appointment_manage_authority(connection, actor, &company, &result.id, true)
                .await?
        }
    }
    if let Some(bound) = &bound {
        require_queued_account(
            connection,
            actor,
            captured_from_current(&bound.current),
            Some(bound.queued_assignment_version),
            clock.now().get(),
        )
        .await?;
    }
    boundary.complete(connection, holding, &catalogue).await?;
    Ok(result)
}

/// The retained roster purchase transaction
/// (`withRosterPurchasedTransaction` for `calendar.shift.reschedule`,
/// purpose `settle-existing`): Company purchase fence, replay probe
/// for the `history` purpose, the purchased-capability check for
/// `people.workforce` through the Commercial capability reader, the
/// Company purchase-command boundary, the roster assignment
/// authority lock-read, the dispatch, deferred constraints settled,
/// the authority recheck, then boundary completion. The retained
/// guard-write batch inside the authority check has no native
/// writer and is read-equivalent here, exactly as in
/// [`run_manual_boundary`].
#[allow(clippy::too_many_arguments)]
async fn run_roster_boundary(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    kind: &CalendarCommandKind,
    key: &str,
    holding: &HoldingId,
    mode: PackageEnforcementMode,
    clock: Arc<dyn Clock + Send + Sync>,
    task_ports: Option<&Arc<dyn CalendarTaskPorts>>,
) -> Result<CalendarCommandReceipt, TxError> {
    let company = CompanyId::new(actor.company_id.clone())
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    erpx_commercial_server::public::purchases::lock_purchase_read_sources(connection).await?;
    erpx_commercial_server::public::purchase_command_boundary::lock_company_purchase_read_sources(
        connection, &company,
    )
    .await?;
    let replay = command_receipt_prior(
        connection,
        key,
        &kind.operation(),
        &actor.user_id,
        company.as_str(),
    )
    .await?;
    let purpose = if replay {
        CapabilityPurpose::History
    } else {
        CapabilityPurpose::SettleExisting
    };
    let catalogue = current_package_catalogue().map_err(TxError::from)?;
    {
        let mut reader =
            PgCapabilityDecisionReader::new(company.clone(), &mut *connection, &catalogue);
        reader
            .require(
                "people.workforce",
                purpose,
                mode,
                TimestampMillis::new(clock.now().get()),
            )
            .await?;
    }
    let mut boundary = PurchaseCommandBoundary::new(
        mode,
        format!("roster-purchase:{key}"),
        PurchaseCommandScope {
            company_id: company.clone(),
            capability: "people.workforce".into(),
            purpose,
        },
    )
    .map_err(TxError::from)?
    .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
    boundary.begin(connection, holding, &catalogue).await?;
    require_roster_assignment_authority(connection, actor, company.as_str(), clock.now().get())
        .await?;
    let result = {
        let mut service = CalendarService::new(connection, actor.clone(), clock.clone()).with_ports(Arc::new(CalendarReadPg), Arc::new(CalendarWritePg));
        if let Some(ports) = task_ports {
            service = service.with_task_ports(ports.clone());
        }
        service.write_shift_reschedule(kind, key).await?
    };
    set_constraints_immediate(connection).await?;
    require_roster_assignment_authority(connection, actor, company.as_str(), clock.now().get())
        .await?;
    boundary.complete(connection, holding, &catalogue).await?;
    Ok(result)
}

/// The retained people-preparation purchase transaction
/// (`withPeoplePreparationTransaction` for `calendar.task.plan` /
/// `calendar.task.complete`, purpose `settle-existing`): Company
/// purchase fence, the preparation-task read, permission
/// derivation, the replay probe for the `history` purpose, the
/// source-before read, the purchased-capability check
/// (`people.lifecycle` when the task carries a lifecycle case,
/// else `foundation.identity`), the Company purchase-command
/// boundary, the current-authority read, the dispatch, the
/// source-after compare, deferred constraints settled, then the
/// final current/source recheck before boundary completion. The
/// retained guard-write batch inside `current()` and the finance
/// deferred-effects flush have no native writers; both are
/// read-equivalent here (the constraints step precedes the
/// recheck), exactly as in [`run_roster_boundary`]. Unbound task
/// ports keep the clearance branches fail-closed inside the
/// dispatch; the boundary never admits a write they would refuse.
#[allow(clippy::too_many_arguments)]
async fn run_people_preparation_boundary(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    kind: &CalendarCommandKind,
    key: &str,
    holding: &HoldingId,
    mode: PackageEnforcementMode,
    clock: Arc<dyn Clock + Send + Sync>,
    task_ports: Option<&Arc<dyn CalendarTaskPorts>>,
) -> Result<CalendarCommandReceipt, TxError> {
    let company = CompanyId::new(actor.company_id.clone())
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    erpx_commercial_server::public::purchases::lock_purchase_read_sources(connection).await?;
    erpx_commercial_server::public::purchase_command_boundary::lock_company_purchase_read_sources(
        connection, &company,
    )
    .await?;
    let action_complete = matches!(kind, CalendarCommandKind::TaskComplete { .. });
    let record_id = kind.record_id(key);
    let task_row = preparation_task_on(connection, &record_id, company.as_str())
        .await
        .map_err(TxError::from)?
        .ok_or_else(|| {
            PgTransactionError::Business(BusinessError::new(
                FailureKind::NotFound,
                "PEOPLE_SOURCE_NOT_FOUND",
                "The original preparation task was not found in this Company.",
            ))
        })?;
    let permission = preparation_permission(actor, action_complete, &task_row);
    let replay = command_receipt_prior(
        connection,
        key,
        &kind.operation(),
        &actor.user_id,
        company.as_str(),
    )
    .await?;
    let purpose = if replay {
        CapabilityPurpose::History
    } else {
        CapabilityPurpose::SettleExisting
    };
    let expected = preparation_source_on(connection, &record_id, action_complete)
        .await
        .map_err(TxError::from)?;
    let expected = match expected {
        Some(source) if source.company_id == company.as_str() => source,
        _ => {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "PEOPLE_SOURCE_NOT_FOUND",
                "The People source was not found in this Company.",
            )
            .into());
        }
    };
    let capability = if task_row.case_id.is_some() {
        "people.lifecycle"
    } else {
        "foundation.identity"
    };
    let catalogue = current_package_catalogue().map_err(TxError::from)?;
    {
        let mut reader =
            PgCapabilityDecisionReader::new(company.clone(), &mut *connection, &catalogue);
        reader
            .require(
                capability,
                purpose,
                mode,
                TimestampMillis::new(clock.now().get()),
            )
            .await?;
    }
    let mut boundary = PurchaseCommandBoundary::new(
        mode,
        format!("people-preparation-purchase:{key}"),
        PurchaseCommandScope {
            company_id: company.clone(),
            capability: capability.into(),
            purpose,
        },
    )
    .map_err(TxError::from)?
    .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
    boundary.begin(connection, holding, &catalogue).await?;
    require_people_current_on(connection, actor, permission)
        .await
        .map_err(TxError::from)?;
    let result = {
        let mut service = CalendarService::new(connection, actor.clone(), clock.clone()).with_ports(Arc::new(CalendarReadPg), Arc::new(CalendarWritePg));
        if let Some(ports) = task_ports {
            service = service.with_task_ports(ports.clone());
        }
        service.write_task(kind, key).await?
    };
    let after = preparation_source_on(connection, &record_id, action_complete)
        .await
        .map_err(TxError::from)?;
    if after.as_ref() != Some(&expected) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "PEOPLE_SOURCE_CHANGED",
            "The People source or Company changed.",
        )
        .into());
    }
    set_constraints_immediate(connection).await?;
    require_people_current_on(connection, actor, permission)
        .await
        .map_err(TxError::from)?;
    let after = preparation_source_on(connection, &record_id, action_complete)
        .await
        .map_err(TxError::from)?;
    if after.as_ref() != Some(&expected) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "PEOPLE_SOURCE_CHANGED",
            "The original People owner identity changed.",
        )
        .into());
    }
    boundary.complete(connection, holding, &catalogue).await?;
    Ok(result)
}

impl CalendarPostBackend for CalendarBackend {
    fn write<'a>(
        &'a self,
        request: CalendarPostRequest<'a>,
    ) -> CalendarPostFuture<'a, CalendarPostReply> {
        Box::pin(async move {
            let actor = self
                .resolve_actor(request.headers, request.host, request.holding_slug)
                .await?;
            // Roster and people-preparation writes resolve people
            // mode (their TS purchase transactions read it
            // independently of apps mode); every other kind
            // (including plain `task.reschedule`) resolves apps mode.
            let people_kind = matches!(
                &request.kind,
                CalendarCommandKind::ShiftReschedule { .. }
                    | CalendarCommandKind::TaskPlan { .. }
                    | CalendarCommandKind::TaskComplete { .. }
            );
            let mode = if people_kind {
                self.resolve_roster_mode()?
            } else {
                self.resolve_purchase_mode()?
            };
            let holding = self.holding_id.clone();
            // `task.reschedule` runs a plain transaction in every
            // mode (retained TS), so it needs no bound Holding; the
            // people-preparation kinds use the people transaction
            // guard, roster its own, and everything else the
            // calendar guard.
            let plain_task = matches!(
                &request.kind,
                CalendarCommandKind::TaskReschedule { .. }
            );
            if mode != PackageEnforcementMode::Disabled && holding.is_none() && !plain_task {
                return Err(
                    if matches!(
                        &request.kind,
                        CalendarCommandKind::TaskPlan { .. }
                            | CalendarCommandKind::TaskComplete { .. }
                    ) {
                        people_transaction_required()
                    } else if people_kind {
                        roster_transaction_required()
                    } else {
                        transaction_required()
                    },
                );
            }
            let pool = self.require_pool()?;
            let clock = self.clock.clone();
            let kind = request.kind.clone();
            let key = request.key.clone();
            let task_ports = self.task_ports.clone();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let clock = clock.clone();
                    let kind = kind.clone();
                    let key = key.clone();
                    let holding = holding.clone();
                    let task_ports = task_ports.clone();
                    Box::pin(async move {
                        // A2 landed: task.plan/task.complete run
                        // the people-preparation purchase boundary
                        // in non-disabled (people) modes below;
                        // task.reschedule runs plain in all modes,
                        // exactly as retained. shift.reschedule
                        // runs the roster purchase boundary in
                        // non-disabled (people) modes, mirroring
                        // the retained roster purchase transaction.
                        match mode {
                            // Retained disabled mode: the whole
                            // boundary short-circuits to a plain
                            // transaction over the dispatch.
                            PackageEnforcementMode::Disabled => {
                                let mut service =
                                    CalendarService::new(connection, actor, clock).with_ports(Arc::new(CalendarReadPg), Arc::new(CalendarWritePg));
                                if let Some(ports) = &task_ports {
                                    service = service.with_task_ports(ports.clone());
                                }
                                // Slice 4 kinds dispatch direct in
                                // disabled mode (people-disabled for
                                // plan/complete, apps-disabled for
                                // reschedule); every other kind keeps
                                // its manual-family dispatch.
                                match &kind {
                                    CalendarCommandKind::TaskPlan { .. }
                                    | CalendarCommandKind::TaskComplete { .. }
                                    | CalendarCommandKind::TaskReschedule { .. } => {
                                        return service
                                            .write_task(&kind, &key)
                                            .await
                                            .map_err(TxError::from);
                                    }
                                    CalendarCommandKind::ShiftReschedule { .. } => {
                                        return service
                                            .write_shift_reschedule(&kind, &key)
                                            .await
                                            .map_err(TxError::from);
                                    }
                                    _ => {}
                                }
                                // Disabled mode skips the reminder
                                // capture entirely, exactly as retained.
                                match manual_family(&kind) {
                                    ManualFamily::Announcement => service
                                        .write_announcement(&kind, &key)
                                        .await
                                        .map_err(TxError::from),
                                    ManualFamily::Appointment => service
                                        .write_appointment_invitation(&kind, &key)
                                        .await
                                        .map_err(TxError::from),
                                    ManualFamily::AppointmentLifecycle => service
                                        .write_appointment_lifecycle(&kind, &key)
                                        .await
                                        .map_err(TxError::from),
                                }
                            }
                            _ => match &kind {
                                // Retained plain transaction in
                                // every mode: no purchase boundary
                                // and no bound Holding required.
                                CalendarCommandKind::TaskReschedule { .. } => {
                                    let mut service =
                                        CalendarService::new(connection, actor, clock).with_ports(Arc::new(CalendarReadPg), Arc::new(CalendarWritePg));
                                    if let Some(ports) = &task_ports {
                                        service = service.with_task_ports(ports.clone());
                                    }
                                    service
                                        .write_task(&kind, &key)
                                        .await
                                        .map_err(TxError::from)
                                }
                                _ => match holding {
                                    Some(holding) => match &kind {
                                        CalendarCommandKind::ShiftReschedule { .. } => {
                                            run_roster_boundary(
                                                connection,
                                                &actor,
                                                &kind,
                                                &key,
                                                &holding,
                                                mode,
                                                clock,
                                                task_ports.as_ref(),
                                            )
                                            .await
                                        }
                                        CalendarCommandKind::TaskPlan { .. }
                                        | CalendarCommandKind::TaskComplete { .. } => {
                                            run_people_preparation_boundary(
                                                connection,
                                                &actor,
                                                &kind,
                                                &key,
                                                &holding,
                                                mode,
                                                clock,
                                                task_ports.as_ref(),
                                            )
                                            .await
                                        }
                                        _ => {
                                            run_manual_boundary(
                                                connection, &actor, &kind, &key, &holding, mode,
                                                clock,
                                            )
                                            .await
                                        }
                                    },
                                    None => Err((if matches!(
                                        &kind,
                                        CalendarCommandKind::TaskPlan { .. }
                                            | CalendarCommandKind::TaskComplete { .. }
                                    ) {
                                        people_transaction_required()
                                    } else if matches!(
                                        &kind,
                                        CalendarCommandKind::ShiftReschedule { .. }
                                    ) {
                                        roster_transaction_required()
                                    } else {
                                        transaction_required()
                                    })
                                    .into()),
                                },
                            },
                        }
                    })
                })
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::calendar::CalendarReadKind;
    use erpx_platform_shared_server::public::TimestampMillis;

    struct FixedActors {
        actor: Result<CalendarActor, BusinessError>,
        holding_company: Option<String>,
    }

    impl CalendarActorPort for FixedActors {
        fn work_actor<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _holding_slug: &'a str,
        ) -> CalendarHttpFuture<'a, CalendarActor> {
            let actor = self.actor.clone();
            Box::pin(async move { actor })
        }

        fn holding_company_id<'a>(
            &'a self,
            _holding_slug: &'a str,
        ) -> CalendarHttpFuture<'a, Option<String>> {
            let company = self.holding_company.clone();
            Box::pin(async move { Ok(company) })
        }
    }

    struct FixedClock(i64);

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    fn actor(company: &str) -> CalendarActor {
        CalendarActor {
            company_id: company.into(),
            user_id: "user-1".into(),
            branch_id: None,
            department_id: None,
            ..Default::default()
        }
    }

    fn backend(actors: Arc<dyn CalendarActorPort>) -> CalendarBackend {
        CalendarBackend {
            pool: None,
            actors,
            clock: Arc::new(FixedClock(10)),
            holding_id: None,
            enforcement: None,
            task_ports: None,
        }
    }

    fn request<'a>(headers: &'a HeaderMap) -> CalendarHttpReadRequest<'a> {
        CalendarHttpReadRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            kind: CalendarReadKind::PublishedAnnouncements,
        }
    }

    #[tokio::test]
    async fn fail_closed_actor_default_blocks_before_pool() {
        let backend = CalendarBackend::fail_closed();
        let headers = HeaderMap::default();
        let error = backend
            .read(request(&headers))
            .await
            .err()
            .expect("read must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn empty_actor_is_unauthenticated_before_pool() {
        let actors: Arc<dyn CalendarActorPort> = Arc::new(FixedActors {
            actor: Ok(CalendarActor {
                company_id: String::new(),
                user_id: "user-1".into(),
                branch_id: None,
                department_id: None,
                ..Default::default()
            }),
            holding_company: None,
        });
        let headers = HeaderMap::default();
        let error = backend(actors)
            .read(request(&headers))
            .await
            .err()
            .expect("read must fail");
        assert_eq!(error.code, "UNAUTHENTICATED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }

    #[tokio::test]
    async fn cross_company_actor_is_forbidden_before_pool() {
        let actors: Arc<dyn CalendarActorPort> = Arc::new(FixedActors {
            actor: Ok(actor("company-2")),
            holding_company: Some("company-1".into()),
        });
        let headers = HeaderMap::default();
        let error = backend(actors)
            .read(request(&headers))
            .await
            .err()
            .expect("read must fail");
        assert_eq!(error.code, "CALENDAR_COMPANY_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn resolved_actor_without_pool_fails_closed_unavailable() {
        let actors: Arc<dyn CalendarActorPort> = Arc::new(FixedActors {
            actor: Ok(actor("company-1")),
            holding_company: Some("company-1".into()),
        });
        let headers = HeaderMap::default();
        let error = backend(actors)
            .read(request(&headers))
            .await
            .err()
            .expect("read must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
    }

    #[tokio::test]
    async fn actor_port_errors_pass_through_verbatim() {
        let denied = BusinessError::new(
            FailureKind::Forbidden,
            "CALENDAR_FORBIDDEN",
            "Calendar is unavailable in this workspace.",
        );
        let actors: Arc<dyn CalendarActorPort> = Arc::new(FixedActors {
            actor: Err(denied),
            holding_company: None,
        });
        let headers = HeaderMap::default();
        let error = backend(actors)
            .read(request(&headers))
            .await
            .err()
            .expect("read must fail");
        assert_eq!(error.code, "CALENDAR_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn apps_mode_table_matches_the_retained_enforcement_resolution() {
        assert_eq!(
            apps_mode_for(None, None).unwrap(),
            PackageEnforcementMode::Disabled
        );
        assert_eq!(
            apps_mode_for(Some("disabled"), None).unwrap(),
            PackageEnforcementMode::Disabled
        );
        assert_eq!(
            apps_mode_for(Some("shadow"), Some("local")).unwrap(),
            PackageEnforcementMode::Shadow
        );
        assert_eq!(
            apps_mode_for(Some("enforced"), Some("local")).unwrap(),
            PackageEnforcementMode::Enforced
        );
        assert_eq!(
            apps_mode_for(Some("bogus"), Some("local")).unwrap_err().code,
            "PACKAGE_ENFORCEMENT_CONFIGURATION"
        );
        assert_eq!(
            apps_mode_for(Some("enforced"), None).unwrap_err().code,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT"
        );
        assert_eq!(
            apps_mode_for(Some("shadow"), Some("production"))
                .unwrap_err()
                .code,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT"
        );
    }

    fn write_request<'a>(
        headers: &'a HeaderMap,
        kind: crate::domain::calendar_command::CalendarCommandKind,
    ) -> CalendarPostRequest<'a> {
        CalendarPostRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            key: "key-0001".into(),
            kind,
        }
    }

    #[tokio::test]
    async fn write_fails_closed_without_pool_or_holding_before_any_row() {
        use crate::domain::calendar_command::parse_calendar_command;
        use serde_json::json;
        let kind = parse_calendar_command(&json!({
            "action":"announcement.status","id":"ann-1","expectedVersion":1,"status":"published"
        }))
        .unwrap();
        let actors: Arc<dyn CalendarActorPort> = Arc::new(FixedActors {
            actor: Ok(actor("company-1")),
            holding_company: Some("company-1".into()),
        });
        let headers = HeaderMap::default();
        // Fail-closed backend: unavailable before pool use.
        let error = CalendarBackend::fail_closed()
            .write(write_request(&headers, kind.clone()))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
        // Pinned enforced mode without a bound Holding fails closed
        // with the retained transaction-required code, before pool use.
        let error = backend(actors.clone())
            .with_enforcement_mode(PackageEnforcementMode::Enforced)
            .write(write_request(&headers, kind.clone()))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_TRANSACTION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        // Disabled mode with a resolved actor but no pool still fails
        // closed at the pool gate, never dispatching.
        let error = backend(actors)
            .with_enforcement_mode(PackageEnforcementMode::Disabled)
            .write(write_request(&headers, kind))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
    }

    #[tokio::test]
    async fn write_requires_the_same_actor_guards_as_reads() {
        use crate::domain::calendar_command::parse_calendar_command;
        use serde_json::json;
        let kind = parse_calendar_command(&json!({
            "action":"announcement.save","audienceId":"company-1","title":"T",
            "content":"C","startDate":"2026-12-01","endDate":"2026-12-02"
        }))
        .unwrap();
        let headers = HeaderMap::default();
        let actors: Arc<dyn CalendarActorPort> = Arc::new(FixedActors {
            actor: Ok(CalendarActor {
                company_id: String::new(),
                ..actor("company-1")
            }),
            holding_company: None,
        });
        let error = backend(actors)
            .write(write_request(&headers, kind))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "UNAUTHENTICATED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }

    #[tokio::test]
    async fn appointment_invitation_write_fails_closed_without_pool_or_holding_before_any_row() {
        use crate::domain::calendar_command::parse_calendar_command;
        use serde_json::json;
        let kind = parse_calendar_command(&json!({
            "action":"appointment.respond","id":"appt-1","response":"accepted"
        }))
        .unwrap();
        let actors: Arc<dyn CalendarActorPort> = Arc::new(FixedActors {
            actor: Ok(actor("company-1")),
            holding_company: Some("company-1".into()),
        });
        let headers = HeaderMap::default();
        let error = CalendarBackend::fail_closed()
            .write(write_request(&headers, kind.clone()))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
        let error = backend(actors.clone())
            .with_enforcement_mode(PackageEnforcementMode::Shadow)
            .write(write_request(&headers, kind.clone()))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_TRANSACTION_REQUIRED");
        let error = backend(actors)
            .with_enforcement_mode(PackageEnforcementMode::Disabled)
            .write(write_request(&headers, kind))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
    }

    #[tokio::test]
    async fn appointment_lifecycle_write_fails_closed_without_pool_or_holding_before_any_row() {
        use crate::domain::calendar_command::parse_calendar_command;
        use serde_json::json;
        let kind = parse_calendar_command(&json!({
            "action":"appointment.save","title":"T",
            "startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00"
        }))
        .unwrap();
        let actors: Arc<dyn CalendarActorPort> = Arc::new(FixedActors {
            actor: Ok(actor("company-1")),
            holding_company: Some("company-1".into()),
        });
        let headers = HeaderMap::default();
        let error = CalendarBackend::fail_closed()
            .write(write_request(&headers, kind.clone()))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
        let error = backend(actors.clone())
            .with_enforcement_mode(PackageEnforcementMode::Enforced)
            .write(write_request(&headers, kind.clone()))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_TRANSACTION_REQUIRED");
        let error = backend(actors)
            .with_enforcement_mode(PackageEnforcementMode::Disabled)
            .write(write_request(&headers, kind))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
    }

    #[tokio::test]
    async fn shift_reschedule_write_fails_closed_without_pool_or_holding_before_any_row() {
        use crate::domain::calendar_command::parse_calendar_command;
        use serde_json::json;
        let kind = parse_calendar_command(&json!({
            "action":"shift.reschedule","id":"shift-1","expectedVersion":4,
            "date":"2026-12-21","startTime":"09:00","endTime":"17:30"
        }))
        .unwrap();
        let actors: Arc<dyn CalendarActorPort> = Arc::new(FixedActors {
            actor: Ok(actor("company-1")),
            holding_company: Some("company-1".into()),
        });
        let headers = HeaderMap::default();
        let error = CalendarBackend::fail_closed()
            .write(write_request(&headers, kind.clone()))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
        // Pinned non-disabled (people) mode without a bound Holding
        // fails closed with the retained roster transaction code,
        // before pool use.
        let error = backend(actors.clone())
            .with_enforcement_mode(PackageEnforcementMode::Enforced)
            .write(write_request(&headers, kind.clone()))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "ROSTER_TRANSACTION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let error = backend(actors)
            .with_enforcement_mode(PackageEnforcementMode::Disabled)
            .write(write_request(&headers, kind))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
    }

    #[tokio::test]
    async fn task_plan_write_fails_closed_without_pool_or_holding_before_any_row() {
        use crate::domain::calendar_command::parse_calendar_command;
        use serde_json::json;
        let plan = parse_calendar_command(&json!({
            "action":"task.plan","id":"task-1","expectedVersion":2,
            "dueDate":null,"assigneeId":null,"responsibility":"HR review"
        }))
        .unwrap();
        let complete = parse_calendar_command(&json!({
            "action":"task.complete","id":"task-1","expectedVersion":5
        }))
        .unwrap();
        let actors: Arc<dyn CalendarActorPort> = Arc::new(FixedActors {
            actor: Ok(actor("company-1")),
            holding_company: Some("company-1".into()),
        });
        let headers = HeaderMap::default();
        // Fail-closed backend: unavailable before pool use.
        let error = CalendarBackend::fail_closed()
            .write(write_request(&headers, plan.clone()))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
        // Pinned non-disabled (people) mode without a bound Holding
        // fails closed with the retained people transaction code,
        // before pool use, for both preparation kinds.
        for kind in [plan.clone(), complete] {
            let error = backend(actors.clone())
                .with_enforcement_mode(PackageEnforcementMode::Enforced)
                .write(write_request(&headers, kind))
                .await
                .err()
                .expect("write must fail");
            assert_eq!(error.code, "PEOPLE_TRANSACTION_REQUIRED");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
        // People-disabled mode with a resolved actor but no pool
        // still fails closed at the pool gate, never dispatching.
        let error = backend(actors)
            .with_enforcement_mode(PackageEnforcementMode::Disabled)
            .write(write_request(&headers, plan))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
    }

    #[tokio::test]
    async fn task_reschedule_write_is_plain_without_pool_or_holding_before_any_row() {
        use crate::domain::calendar_command::parse_calendar_command;
        use serde_json::json;
        let kind = parse_calendar_command(&json!({
            "action":"task.reschedule","id":"task-1","expectedVersion":3,
            "dueDate":"2027-01-05"
        }))
        .unwrap();
        let actors: Arc<dyn CalendarActorPort> = Arc::new(FixedActors {
            actor: Ok(actor("company-1")),
            holding_company: Some("company-1".into()),
        });
        let headers = HeaderMap::default();
        // Plain in every mode: pinned enforced mode without a
        // bound Holding still reaches the pool gate (never a
        // transaction-required gate), and fails there unavailable.
        let error = backend(actors.clone())
            .with_enforcement_mode(PackageEnforcementMode::Enforced)
            .write(write_request(&headers, kind.clone()))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
        let error = backend(actors)
            .with_enforcement_mode(PackageEnforcementMode::Disabled)
            .write(write_request(&headers, kind))
            .await
            .err()
            .expect("write must fail");
        assert_eq!(error.code, "CALENDAR_DATA_UNAVAILABLE");
    }

    fn bound_iam() -> CurrentIamAuthority {
        CurrentIamAuthority {
            identity_version: 5,
            role_revision: 4,
            hr_appointment_version: Some(7),
            emergency_until: None,
            permissions: vec!["work.calendar".into()],
            grantable_permissions: vec!["work.calendar".into()],
            principal_id: "local:user-1".into(),
            person_id: None,
            person_user_ids: vec!["user-1".into(), "user-2".into()],
            fresh_until: None,
        }
    }

    #[test]
    fn reminder_snapshot_matches_ts_key_order_and_null_matrix() {
        let mut actor = actor("company-1");
        actor.holding_id = Some("holding-1".into());
        actor.holding_slug = Some("acme".into());
        actor.department_id = Some("dept-1".into());
        actor.assignment_id = Some("assignment-1".into());
        actor.role = Some("hr_admin".into());
        actor.session_id = Some("session-1".into());
        actor.revision = Some(3);
        actor.assignment_version = Some(2);
        actor.authority = true;
        actor.assignment_scope = Some("department".into());
        actor.modules = vec!["work".into()];
        assert_eq!(
            reminder_snapshot_json(&actor, &bound_iam(), 9),
            r#"{"holdingId":"holding-1","holdingSlug":"acme","companyId":"company-1","branchId":null,"departmentId":"dept-1","userId":"user-1","assignmentId":"assignment-1","role":"hr_admin","authority":{"sessionId":"session-1","revision":3,"assignmentVersion":2},"iam":{"personUserIds":["user-1","user-2"],"emergencyUntil":null,"roleRevision":4,"identityVersion":5,"permissions":["work.calendar"],"hrAppointmentVersion":7,"grantablePermissions":["work.calendar"],"principalId":"local:user-1","personId":null,"freshUntil":null,"queuedAssignmentVersion":9},"assignmentScope":"department","modules":["work"],"assignments":[],"workspaces":[]}"#
        );
    }

    #[test]
    fn reminder_snapshot_omits_unproven_members_and_undefined_hr_version() {
        let mut actor = actor("company-1");
        actor.snapshot_name = Some("Ada".into());
        actor.snapshot_email = Some("ada@example.test".into());
        actor.snapshot_scope_json = Some(r#"{"kind":"holding"}"#.into());
        actor.snapshot_inherited = Some(false);
        let mut bound = bound_iam();
        bound.hr_appointment_version = None;
        bound.emergency_until = Some(123);
        bound.person_id = Some("person-1".into());
        bound.fresh_until = Some(456);
        assert_eq!(
            reminder_snapshot_json(&actor, &bound, 2),
            r#"{"companyId":"company-1","branchId":null,"departmentId":null,"userId":"user-1","iam":{"personUserIds":["user-1","user-2"],"emergencyUntil":123,"roleRevision":4,"identityVersion":5,"permissions":["work.calendar"],"grantablePermissions":["work.calendar"],"principalId":"local:user-1","personId":"person-1","freshUntil":456,"queuedAssignmentVersion":2},"name":"Ada","email":"ada@example.test","scope":{"kind":"holding"},"inherited":false,"modules":[],"assignments":[],"workspaces":[]}"#
        );
        // Captured fields: header actors capture nothing (undefined
        // skips); the bound snapshot captures null-or-number emergency.
        let captured = captured_from_actor(&CalendarActor::default());
        assert_eq!(captured.identity_version, None);
        assert_eq!(captured.emergency_until, None);
        assert_eq!(captured_from_current(&bound).emergency_until, Some(Some(123)));
        assert_eq!(
            captured_from_current(&bound).hr_appointment_version,
            None
        );
    }

    #[test]
    fn oc222_has_permission_table_matches_catalog() {
        let mut snapshot_actor = actor("company-1");
        snapshot_actor.permissions = vec!["commerce.read".to_owned()];
        snapshot_actor.role = Some("employee".into());
        assert!(has_permission(&snapshot_actor, "commerce.read"));
        assert!(!has_permission(&snapshot_actor, "finance.read"));

        let mut builtin_actor = actor("company-1");
        builtin_actor.role = Some("warehouse_manager".into());
        assert!(has_permission(&builtin_actor, "inventory.read"));
        assert!(has_permission(&builtin_actor, "commerce.read"));
        assert!(!has_permission(&builtin_actor, "finance.read"));
        assert!(!has_permission(&builtin_actor, "unknown.permission"));

        let mut scoped_actor = actor("company-1");
        scoped_actor.role = Some("warehouse_manager".into());
        scoped_actor.assignment_scope = Some("department".into());
        assert!(!has_permission(&scoped_actor, "inventory.read"));

        let mut director = actor("company-1");
        director.role = Some("it_admin".into());
        director.assignment_scope = Some("branch".into());
        assert!(!has_permission(&director, "iam.directory.manage"));
        director.assignment_scope = Some("holding".into());
        assert!(has_permission(&director, "iam.directory.manage"));
    }

    #[test]
    fn oc222_mode_groups_resolve_like_apps() {
        assert_eq!(
            mode_for(None, None).unwrap(),
            PackageEnforcementMode::Disabled
        );
        assert_eq!(
            mode_for(Some("shadow"), Some("local")).unwrap(),
            PackageEnforcementMode::Shadow
        );
        assert_eq!(
            mode_for(Some("bogus"), Some("local")).unwrap_err().code,
            "PACKAGE_ENFORCEMENT_CONFIGURATION"
        );
        assert_eq!(
            mode_for(Some("enforced"), None).unwrap_err().code,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT"
        );
    }

    #[test]
    fn oc222_date_helpers_match_retained_rules() {
        assert_eq!(add_days("2024-02-28", 1), "2024-02-29");
        assert_eq!(add_days("2024-02-29", 1), "2024-03-01");
        assert_eq!(roster_monday("2026-09-02"), "2026-08-31");
        assert_eq!(roster_monday("2026-08-31"), "2026-08-31");
        assert_eq!(
            calendar_range("2026-09-02", "week"),
            ("2026-08-31".to_owned(), "2026-09-07".to_owned())
        );
        assert_eq!(
            calendar_range("2026-09-02", "month"),
            ("2026-09-01".to_owned(), "2026-10-01".to_owned())
        );
        assert_eq!(
            calendar_range("2026-12-15", "month"),
            ("2026-12-01".to_owned(), "2027-01-01".to_owned())
        );
        assert_eq!(
            calendar_range("2026-09-02", "day"),
            ("2026-09-02".to_owned(), "2026-09-03".to_owned())
        );
        assert_eq!(
            calendar_range("2026-09-02", "agenda"),
            ("2026-09-02".to_owned(), "2026-10-02".to_owned())
        );
        assert_eq!(add_local_minutes("2026-09-02T23:30", 60), "2026-09-03T00:30");
        assert_eq!(js_milli(2000), "2");
        assert_eq!(js_milli(1500), "1.5");
        assert_eq!(js_milli(1234567), "1234.567");
        assert_eq!(uri_component("a b/c?d"), "a%20b%2Fc%3Fd");
    }

    #[test]
    fn oc222_series_matches_and_ticket_shape() {
        let daily = Rule {
            frequency: "daily".into(),
            interval: 2,
            weekdays: vec![],
            end_kind: "never".into(),
            occurrence_count: None,
            until_date: None,
        };
        assert!(series_matches("2026-09-03", "2026-09-01", &daily));
        assert!(!series_matches("2026-09-02", "2026-09-01", &daily));
        let weekly = Rule {
            frequency: "weekly".into(),
            interval: 1,
            weekdays: vec![3],
            end_kind: "never".into(),
            occurrence_count: None,
            until_date: None,
        };
        assert!(series_matches("2026-09-09", "2026-09-02", &weekly));
        assert!(!series_matches("2026-09-08", "2026-09-02", &weekly));

        let row = json!({
            "id": "t1", "title": "Help", "due_date": "2026-09-03", "status": "open",
            "version": 2, "branch_id": "b1", "department_id": null,
            "owner_name": null, "sla_due_at": null, "source_record_json": null,
        });
        let item = ticket_item(&row, "Asia/Bangkok");
        assert_eq!(item["id"], "support_ticket:t1");
        assert_eq!(item["allDay"], true);
        assert_eq!(item["endDate"], "2026-09-04");
        assert_eq!(item["owner"], "Assigned support colleague");
        let timed = json!({
            "id": "t2", "title": "Help", "due_date": "2026-09-03", "status": "open",
            "version": 1, "branch_id": "b1", "department_id": "d1",
            "owner_name": "Ada", "sla_due_at": 1000, "source_record_json": null,
        });
        let item = ticket_item(&timed, "Asia/Bangkok");
        assert_eq!(item["title"], "Help · Resolution target");
        assert_eq!(item["endsAt"], 1001);
        assert_eq!(item["startDate"], Value::Null);
    }
}
