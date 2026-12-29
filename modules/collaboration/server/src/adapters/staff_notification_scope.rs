use crate::adapters::notification_statement::NotificationStatementInput;
use crate::adapters::staff_notifications::{
    StaffNotificationActor, StaffNotificationScope, plan_staff_notification_list,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StaffNotificationPackageMode {
    Disabled,
    Shadow,
    Enforced,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StaffNotificationScheduled {
    True,
    False,
    Engineering,
}

impl StaffNotificationScheduled {
    fn token(self) -> &'static str {
        match self {
            Self::True => "t",
            Self::False => "f",
            Self::Engineering => "e",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffNotificationAuthorityFacts {
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StaffNotificationPackageModes {
    pub finance: Option<StaffNotificationPackageMode>,
    pub commerce: Option<StaffNotificationPackageMode>,
    pub projects: Option<StaffNotificationPackageMode>,
    pub legal: Option<StaffNotificationPackageMode>,
    pub assets: Option<StaffNotificationPackageMode>,
    pub talent: Option<StaffNotificationPackageMode>,
    pub manufacturing: Option<StaffNotificationPackageMode>,
    pub people: Option<StaffNotificationPackageMode>,
    pub learning: Option<StaffNotificationPackageMode>,
    pub apps: Option<StaffNotificationPackageMode>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffNotificationScopeFacts {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub role: String,
    pub modules: Vec<String>,
    pub permissions: Vec<String>,
    pub authority: Option<StaffNotificationAuthorityFacts>,
    pub queued_assignment_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub identity_version: Option<i64>,
    pub selected_at: Option<i64>,
    pub emergency_until: Option<i64>,
    pub hr_appointment_version: Option<i64>,
    pub modes: StaffNotificationPackageModes,
    pub learning_histories: Option<[bool; 4]>,
    pub learning_scheduled: StaffNotificationScheduled,
    pub benefits_scheduled: StaffNotificationScheduled,
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "STAFF_NOTIFICATION_INPUT_INVALID",
        "Review the staff notification request.",
    )
}

fn present(value: &Option<String>) -> bool {
    value.as_ref().is_some_and(|text| !text.is_empty())
}

fn text(value: &Option<String>) -> Value {
    match value {
        Some(text) => json!(text),
        None => Value::Null,
    }
}

struct Actor<'a> {
    facts: &'a StaffNotificationScopeFacts,
}

impl Actor<'_> {
    fn perm(&self, permission: &str) -> bool {
        self.facts
            .permissions
            .iter()
            .any(|value| value == permission)
    }

    fn module(&self, module: &str) -> bool {
        self.facts.modules.iter().any(|value| value == module)
    }

    fn bit(&self, allowed: bool) -> &'static str {
        if allowed { "1" } else { "0" }
    }

    fn authority_bit(&self) -> bool {
        self.facts.authority.is_some()
    }

    fn hr_bit(&self) -> bool {
        self.facts.hr_appointment_version.is_some()
    }

    fn scoped(&self) -> bool {
        present(&self.facts.branch_id) || present(&self.facts.department_id)
    }

    fn company_heads(&self) -> bool {
        !self.scoped() && self.perm("payroll.read")
    }

    fn assignment_version(&self) -> Option<i64> {
        self.facts
            .authority
            .as_ref()
            .map(|authority| authority.assignment_version)
            .or(self.facts.queued_assignment_version)
    }

    fn current(&self) -> Vec<Value> {
        let assignment_version = self.assignment_version();
        let mut binds = vec![
            json!(self.facts.assignment_id),
            json!(self.facts.user_id),
            json!(self.facts.role),
            assignment_version.map_or(Value::Null, |value| json!(value)),
            assignment_version.map_or(Value::Null, |value| json!(value)),
            self.facts
                .role_revision
                .map_or(Value::Null, |value| json!(value)),
            self.facts
                .role_revision
                .map_or(Value::Null, |value| json!(value)),
            self.facts
                .authority
                .as_ref()
                .map_or(Value::Null, |authority| json!(authority.session_id)),
            json!(self.facts.company_id),
            json!(self.facts.user_id),
            self.facts
                .identity_version
                .map_or(Value::Null, |value| json!(value)),
            json!(self.facts.company_id),
            json!(self.facts.user_id),
            self.facts
                .identity_version
                .map_or(Value::Null, |value| json!(value)),
            self.facts
                .emergency_until
                .map_or(Value::Null, |value| json!(value)),
            self.facts
                .emergency_until
                .map_or(Value::Null, |value| json!(value)),
        ];
        if let Some(authority) = &self.facts.authority {
            binds.extend([
                json!(authority.session_id),
                json!(self.facts.company_id),
                json!(self.facts.user_id),
                json!(self.facts.assignment_id),
                json!(authority.revision),
                json!(authority.assignment_version),
            ]);
        }
        if let Some(hr_version) = self.facts.hr_appointment_version {
            binds.extend([
                json!(self.facts.company_id),
                json!(self.facts.company_id),
                json!(hr_version),
                json!(self.facts.user_id),
            ]);
        }
        binds
    }

    fn current_for(&self, permission: &str) -> Vec<Value> {
        if self.perm(permission) {
            self.current()
        } else {
            Vec::new()
        }
    }

    fn authority_seven(&self, allowed: bool) -> Vec<Value> {
        if !allowed {
            return Vec::new();
        }
        vec![
            json!(self.facts.assignment_id),
            json!(self.facts.user_id),
            json!(self.facts.role),
            text(&self.facts.branch_id),
            text(&self.facts.branch_id),
            text(&self.facts.department_id),
            text(&self.facts.department_id),
        ]
    }

    fn branch_tuple(&self) -> Vec<Value> {
        vec![
            text(&self.facts.branch_id),
            text(&self.facts.branch_id),
            text(&self.facts.department_id),
            text(&self.facts.department_id),
            json!(self.facts.assignment_id),
            json!(self.facts.user_id),
            json!(self.facts.role),
        ]
    }

    fn branch_assign(&self) -> Vec<Value> {
        vec![
            text(&self.facts.branch_id),
            text(&self.facts.branch_id),
            json!(self.facts.assignment_id),
            json!(self.facts.user_id),
            json!(self.facts.role),
        ]
    }

    fn procurement_binds(&self) -> Vec<Value> {
        vec![
            json!(self.facts.company_id),
            text(&self.facts.branch_id),
            text(&self.facts.branch_id),
            text(&self.facts.department_id),
            text(&self.facts.department_id),
            json!(self.facts.assignment_id),
            json!(self.facts.user_id),
            json!(self.facts.role),
        ]
    }
}

fn scope(key: String, binds: Vec<Value>) -> StaffNotificationScope {
    StaffNotificationScope { key, binds }
}

fn finance(actor: &Actor) -> Result<StaffNotificationScope, BusinessError> {
    let enforced = actor.facts.modes.finance == Some(StaffNotificationPackageMode::Enforced);
    let current = vec![
        json!(actor.facts.assignment_id),
        json!(actor.facts.user_id),
        json!(actor.facts.role),
        json!(actor.facts.company_id),
        text(&actor.facts.branch_id),
        text(&actor.facts.department_id),
    ];
    let mut binds = current.clone();
    if enforced {
        binds.extend(current);
    }
    Ok(scope(
        if enforced {
            "finance:enforced".to_owned()
        } else {
            "finance:shadow".to_owned()
        },
        binds,
    ))
}

fn commerce(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.commerce != Some(StaffNotificationPackageMode::Enforced) {
        return scope("commerce:off".to_owned(), Vec::new());
    }
    if actor.perm("commerce.read") {
        scope("commerce:allow".to_owned(), actor.branch_tuple())
    } else {
        scope("commerce:deny".to_owned(), Vec::new())
    }
}

fn payroll(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.people != Some(StaffNotificationPackageMode::Enforced) {
        return scope("payroll:off".to_owned(), Vec::new());
    }
    let company = actor.company_heads();
    let mut binds = actor.authority_seven(company);
    binds.push(json!(actor.facts.user_id));
    binds.extend(actor.authority_seven(true));
    binds.extend(actor.authority_seven(company));
    binds.extend(actor.current());
    scope(
        format!(
            "payroll:{}:{}:{}",
            actor.bit(company),
            actor.bit(actor.authority_bit()),
            actor.bit(actor.hr_bit())
        ),
        binds,
    )
}

fn people(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.people != Some(StaffNotificationPackageMode::Enforced) {
        return scope("people:off".to_owned(), Vec::new());
    }
    let suppress = actor.scoped();
    let hr = actor.perm("people.manage");
    let directory = actor.perm("iam.directory.manage");
    let payroll_bit = actor.perm("payroll.prepare");
    let finance_bit = actor.perm("finance.write");
    let mut binds = vec![json!(actor.facts.user_id), json!(actor.facts.user_id)];
    binds.extend(actor.authority_seven(hr));
    binds.extend(actor.authority_seven(true));
    binds.extend(actor.authority_seven(true));
    binds.extend(actor.authority_seven(directory && !suppress));
    binds.extend(actor.authority_seven(payroll_bit && !suppress));
    binds.extend(actor.authority_seven(finance_bit && !suppress));
    scope(
        format!(
            "people:{}:{}:{}:{}:{}",
            actor.bit(hr),
            actor.bit(directory),
            actor.bit(payroll_bit),
            actor.bit(finance_bit),
            actor.bit(suppress)
        ),
        binds,
    )
}

fn count(actor: &Actor) -> StaffNotificationScope {
    let enforced = actor.facts.modes.commerce == Some(StaffNotificationPackageMode::Enforced);
    let deny = actor
        .facts
        .department_id
        .as_ref()
        .is_some_and(|value| !value.is_empty())
        || !actor.perm("inventory.read");
    let key = format!(
        "count:{}:{}",
        if deny { "deny" } else { "allow" },
        if enforced { "enforced" } else { "shadow" }
    );
    scope(
        key,
        if deny {
            Vec::new()
        } else {
            actor.branch_assign()
        },
    )
}

fn procurement(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.commerce != Some(StaffNotificationPackageMode::Enforced) {
        return scope("procurement:off".to_owned(), Vec::new());
    }
    let commerce = actor.perm("commerce.read");
    let finance = actor.perm("finance.read");
    let variant = match (commerce, finance) {
        (true, true) => "both",
        (true, false) => "commerce",
        (false, true) => "finance",
        (false, false) => "none",
    };
    let mut binds = Vec::new();
    if commerce {
        binds.extend(actor.procurement_binds());
        binds.extend(actor.procurement_binds());
    }
    if finance {
        binds.extend(actor.procurement_binds());
    }
    scope(format!("procurement:{variant}"), binds)
}

fn transfer(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.commerce != Some(StaffNotificationPackageMode::Enforced) {
        return scope("transfer:off".to_owned(), Vec::new());
    }
    if actor
        .facts
        .department_id
        .as_ref()
        .is_some_and(|value| !value.is_empty())
        || !actor.perm("inventory.read")
    {
        scope("transfer:deny".to_owned(), Vec::new())
    } else {
        scope("transfer:allow".to_owned(), actor.branch_assign())
    }
}

fn project(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.projects != Some(StaffNotificationPackageMode::Enforced) {
        return scope("project:off".to_owned(), Vec::new());
    }
    let records = actor.perm("records.read");
    let finance = actor.perm("finance.read");
    let variant = match (records, finance) {
        (true, true) => "RECORDS_FINANCE",
        (true, false) => "RECORDS",
        (false, true) => "FINANCE",
        (false, false) => "NONE",
    };
    scope(
        format!("project:{variant}"),
        vec![
            json!(actor.facts.user_id),
            json!(actor.facts.assignment_id),
            json!(actor.facts.role),
            text(&actor.facts.branch_id),
            text(&actor.facts.department_id),
        ],
    )
}

fn quality(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.commerce != Some(StaffNotificationPackageMode::Enforced) {
        return scope("quality:off".to_owned(), Vec::new());
    }
    if actor
        .facts
        .department_id
        .as_ref()
        .is_some_and(|value| !value.is_empty())
        || !actor.perm("quality.read")
    {
        scope("quality:deny".to_owned(), Vec::new())
    } else {
        scope("quality:allow".to_owned(), actor.branch_assign())
    }
}

fn learning(actor: &Actor) -> Result<StaffNotificationScope, BusinessError> {
    if actor.facts.modes.learning != Some(StaffNotificationPackageMode::Enforced) {
        return Ok(scope("learning:off".to_owned(), Vec::new()));
    }
    let histories = actor.facts.learning_histories.ok_or_else(invalid)?;
    let permitted = actor.module("learning") && actor.perm("records.read");
    let history_bits: String = histories
        .iter()
        .map(|value| if *value { '1' } else { '0' })
        .collect();
    Ok(scope(
        format!(
            "learning:{}:{}:{}",
            actor.bit(permitted),
            history_bits,
            actor.facts.learning_scheduled.token()
        ),
        vec![
            text(&actor.facts.branch_id),
            text(&actor.facts.branch_id),
            text(&actor.facts.department_id),
            text(&actor.facts.department_id),
            text(&actor.facts.branch_id),
            text(&actor.facts.department_id),
            json!(actor.facts.assignment_id),
            json!(actor.facts.user_id),
            json!(actor.facts.role),
        ],
    ))
}

fn assets(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.assets != Some(StaffNotificationPackageMode::Enforced) {
        return scope("assets:off".to_owned(), Vec::new());
    }
    let bits = [
        actor.perm("records.read") && actor.module("assets"),
        actor.perm("records.read") && actor.module("maintenance"),
        actor.perm("records.read") && actor.module("maintenance"),
    ];
    let mut binds = Vec::new();
    for allowed in bits {
        if allowed {
            binds.push(json!(actor.facts.company_id));
            binds.extend(actor.branch_tuple());
        }
    }
    scope(
        format!(
            "assets:{}{}{}",
            actor.bit(bits[0]),
            actor.bit(bits[1]),
            actor.bit(bits[2])
        ),
        binds,
    )
}

fn landed(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.commerce != Some(StaffNotificationPackageMode::Enforced) {
        return scope("landed:off".to_owned(), Vec::new());
    }
    if actor
        .facts
        .department_id
        .as_ref()
        .is_some_and(|value| !value.is_empty())
        || !actor.perm("finance.read")
    {
        scope("landed:deny".to_owned(), Vec::new())
    } else {
        scope("landed:allow".to_owned(), actor.branch_assign())
    }
}

fn manufacturing(actor: &Actor) -> Result<StaffNotificationScope, BusinessError> {
    if actor.facts.modes.manufacturing != Some(StaffNotificationPackageMode::Enforced) {
        return Ok(scope("manufacturing:off".to_owned(), Vec::new()));
    }
    let modules = serde_json::to_string(&actor.facts.modules).map_err(|_| invalid())?;
    Ok(scope(
        "manufacturing:on".to_owned(),
        vec![
            text(&actor.facts.department_id),
            text(&actor.facts.branch_id),
            text(&actor.facts.branch_id),
            json!(actor.facts.assignment_id),
            json!(actor.facts.user_id),
            json!(actor.facts.role),
            json!(actor.facts.assignment_id),
            json!(modules),
        ],
    ))
}

fn talent(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.talent != Some(StaffNotificationPackageMode::Enforced) {
        return scope("talent:off".to_owned(), Vec::new());
    }
    let permitted =
        actor.module("talent") && actor.perm("records.read") && actor.perm("records.review");
    scope(
        format!("talent:{}", actor.bit(permitted)),
        vec![
            json!(actor.facts.company_id),
            text(&actor.facts.branch_id),
            text(&actor.facts.department_id),
            json!(actor.facts.assignment_id),
            json!(actor.facts.user_id),
            json!(actor.facts.role),
            json!(actor.facts.assignment_id),
            json!(actor.facts.user_id),
            json!(actor.facts.role),
        ],
    )
}

fn legal(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.legal != Some(StaffNotificationPackageMode::Enforced) {
        return scope("legal:off".to_owned(), Vec::new());
    }
    let permitted = actor.module("legal") && actor.perm("legal.read");
    let release = !actor.scoped() && actor.perm("legal.manage");
    let requester = actor.facts.role == "legal_requester";
    let mut binds = vec![
        json!(actor.facts.company_id),
        text(&actor.facts.branch_id),
        text(&actor.facts.branch_id),
        text(&actor.facts.department_id),
        text(&actor.facts.department_id),
        json!(actor.facts.user_id),
    ];
    if requester {
        binds.push(json!(actor.facts.user_id));
    }
    binds.extend([
        json!(actor.facts.assignment_id),
        json!(actor.facts.user_id),
        json!(actor.facts.role),
    ]);
    scope(
        format!(
            "legal:{}:{}:{}",
            actor.bit(permitted),
            actor.bit(release),
            actor.bit(requester)
        ),
        binds,
    )
}

fn crm(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.commerce != Some(StaffNotificationPackageMode::Enforced) {
        return scope("crm:off".to_owned(), Vec::new());
    }
    let facts = actor.facts;
    scope(
        format!(
            "crm:{}:{}",
            actor.bit(actor.perm("commerce.read")),
            actor.bit(actor.perm("pms.read"))
        ),
        vec![
            text(&facts.branch_id),
            text(&facts.branch_id),
            text(&facts.department_id),
            text(&facts.department_id),
            text(&facts.branch_id),
            json!(facts.user_id),
            text(&facts.branch_id),
            text(&facts.department_id),
            text(&facts.department_id),
            text(&facts.department_id),
            text(&facts.branch_id),
            json!(facts.assignment_id),
            json!(facts.user_id),
            json!(facts.role),
            text(&facts.branch_id),
            text(&facts.branch_id),
            json!(facts.assignment_id),
            json!(facts.user_id),
            json!(facts.role),
        ],
    )
}

fn marketing(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.commerce != Some(StaffNotificationPackageMode::Enforced) {
        return scope("marketing:off".to_owned(), Vec::new());
    }
    let visible = actor.perm("records.read") && actor.module("marketing");
    scope(
        format!("marketing:{}", actor.bit(visible)),
        vec![
            text(&actor.facts.branch_id),
            text(&actor.facts.branch_id),
            text(&actor.facts.department_id),
            text(&actor.facts.department_id),
            text(&actor.facts.branch_id),
            text(&actor.facts.department_id),
            json!(actor.facts.assignment_id),
            json!(actor.facts.user_id),
            json!(actor.facts.role),
            json!(actor.facts.assignment_id),
        ],
    )
}

fn followup(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.commerce != Some(StaffNotificationPackageMode::Enforced) {
        return scope("followup:off".to_owned(), Vec::new());
    }
    if actor.perm("commerce.read") {
        scope("followup:read".to_owned(), actor.branch_tuple())
    } else {
        scope("followup:deny".to_owned(), actor.branch_tuple())
    }
}

fn workforce(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.people != Some(StaffNotificationPackageMode::Enforced) {
        return scope("workforce:off".to_owned(), Vec::new());
    }
    let facts = actor.facts;
    let current = actor.current();
    let head = vec![
        text(&facts.branch_id),
        text(&facts.branch_id),
        text(&facts.department_id),
        text(&facts.department_id),
    ];
    let mut binds = Vec::new();
    binds.extend(head.clone());
    binds.extend(current.clone());
    binds.extend([
        json!(facts.user_id),
        json!(facts.user_id),
        json!(facts.user_id),
        json!(facts.assignment_id),
        json!(facts.user_id),
        json!(facts.assignment_id),
    ]);
    binds.extend(actor.current_for("leave.evidence.read"));
    binds.extend(head.clone());
    binds.extend(current.clone());
    binds.extend([
        json!(facts.user_id),
        json!(facts.user_id),
        json!(facts.assignment_id),
    ]);
    binds.extend([json!(facts.user_id), json!(facts.user_id)]);
    binds.extend(head.clone());
    binds.extend(current.clone());
    binds.extend([json!(facts.user_id), json!(facts.user_id)]);
    binds.extend(actor.current_for("people.time.manage"));
    binds.extend(actor.current_for("people.compensation.read"));
    binds.extend(actor.current_for("people.compensation.payroll"));
    let department = vec![
        text(&facts.department_id),
        json!(facts.company_id),
        json!(facts.company_id),
        json!(facts.company_id),
        text(&facts.branch_id),
        text(&facts.branch_id),
        text(&facts.department_id),
    ];
    let roster_head = vec![
        json!(facts.company_id),
        json!(facts.user_id),
        text(&facts.branch_id),
        text(&facts.department_id),
    ];
    for request in [false, true] {
        binds.extend(roster_head.clone());
        binds.extend(current.clone());
        binds.extend(department.clone());
        binds.extend(actor.current_for("roster.read"));
        binds.extend(actor.current_for("roster.manage"));
        binds.extend(actor.current_for("roster.approve"));
        if request {
            binds.push(json!(facts.user_id));
        }
    }
    binds.extend(roster_head);
    binds.extend(current);
    binds.extend(department);
    binds.extend(actor.current_for("roster.manage"));
    scope(
        format!(
            "workforce:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            actor.bit(actor.authority_bit()),
            actor.bit(actor.hr_bit()),
            actor.bit(actor.perm("people.time.manage")),
            actor.bit(actor.perm("people.compensation.read")),
            actor.bit(actor.perm("people.compensation.payroll")),
            actor.bit(actor.perm("leave.evidence.read")),
            actor.bit(actor.perm("roster.read")),
            actor.bit(actor.perm("roster.manage")),
            actor.bit(actor.perm("roster.approve"))
        ),
        binds,
    )
}

fn benefits_text(value: &Value) -> Value {
    match value {
        Value::Number(number) => json!(number.to_string()),
        other => other.clone(),
    }
}

fn benefits(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.people != Some(StaffNotificationPackageMode::Enforced) {
        return scope("benefits:off".to_owned(), Vec::new());
    }
    let permitted = actor.module("benefits") && actor.perm("records.read");
    let review = actor.perm("benefits.review");
    let mut binds = vec![
        text(&actor.facts.branch_id),
        text(&actor.facts.department_id),
    ];
    binds.extend(actor.current().iter().map(benefits_text));
    binds.extend([
        json!(actor.facts.role),
        json!(actor.facts.company_id),
        json!(actor.facts.assignment_id),
        json!(actor.facts.user_id),
    ]);
    if review {
        binds.extend([json!(actor.facts.role), json!(actor.facts.company_id)]);
    }
    scope(
        format!(
            "benefits:{}:{}:{}:{}:{}",
            actor.bit(permitted),
            actor.bit(review),
            actor.bit(actor.authority_bit()),
            actor.bit(actor.hr_bit()),
            actor.facts.benefits_scheduled.token()
        ),
        binds,
    )
}

fn work(actor: &Actor) -> StaffNotificationScope {
    if actor.facts.modes.apps != Some(StaffNotificationPackageMode::Enforced) {
        return scope("work:off".to_owned(), Vec::new());
    }
    let mut binds = vec![
        text(&actor.facts.branch_id),
        text(&actor.facts.department_id),
    ];
    binds.extend(actor.current());
    binds.extend([json!(actor.facts.role), json!(actor.facts.user_id)]);
    scope(
        format!(
            "work:{}:{}",
            actor.bit(actor.authority_bit()),
            actor.bit(actor.hr_bit())
        ),
        binds,
    )
}

fn validate(facts: &StaffNotificationScopeFacts) -> Result<(), BusinessError> {
    if facts.company_id.is_empty()
        || facts.user_id.is_empty()
        || facts.assignment_id.is_empty()
        || facts.role.is_empty()
        || facts
            .branch_id
            .as_ref()
            .is_some_and(|value| value.trim().is_empty())
        || facts
            .department_id
            .as_ref()
            .is_some_and(|value| value.trim().is_empty())
    {
        return Err(invalid());
    }
    if let Some(authority) = &facts.authority
        && (authority.session_id.is_empty()
            || authority.revision < 1
            || authority.assignment_version < 1)
    {
        return Err(invalid());
    }
    if facts.modes.finance.is_none()
        || facts.modes.commerce.is_none()
        || facts.modes.projects.is_none()
        || facts.modes.legal.is_none()
        || facts.modes.assets.is_none()
        || facts.modes.talent.is_none()
        || facts.modes.manufacturing.is_none()
        || facts.modes.people.is_none()
        || facts.modes.learning.is_none()
        || facts.modes.apps.is_none()
    {
        return Err(invalid());
    }
    Ok(())
}

impl StaffNotificationScopeFacts {
    pub fn actor(&self) -> Result<StaffNotificationActor, BusinessError> {
        validate(self)?;
        Ok(StaffNotificationActor {
            company_id: self.company_id.clone(),
            user_id: self.user_id.clone(),
            assignment_id: self.assignment_id.clone(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
            role: self.role.clone(),
            modules: self.modules.clone(),
            selected_at: self.selected_at,
        })
    }
}

pub fn staff_notification_finance_clock() -> &'static str {
    "finance_notice_clock"
}

pub fn staff_notification_scopes(
    facts: &StaffNotificationScopeFacts,
) -> Result<Vec<StaffNotificationScope>, BusinessError> {
    validate(facts)?;
    let actor = Actor { facts };
    let scopes = vec![
        finance(&actor)?,
        commerce(&actor),
        payroll(&actor),
        people(&actor),
        count(&actor),
        procurement(&actor),
        transfer(&actor),
        project(&actor),
        quality(&actor),
        learning(&actor)?,
        assets(&actor),
        landed(&actor),
        manufacturing(&actor)?,
        talent(&actor),
        legal(&actor),
        crm(&actor),
        marketing(&actor),
        followup(&actor),
        workforce(&actor),
        benefits(&actor),
        work(&actor),
    ];
    let _ = staff_notification_list_input(facts, &scopes, "[]")?;
    Ok(scopes)
}

fn staff_notification_list_input(
    facts: &StaffNotificationScopeFacts,
    scopes: &[StaffNotificationScope],
    native_rows_json: &str,
) -> Result<NotificationStatementInput, BusinessError> {
    let mut values = vec![
        Value::String(native_rows_json.to_owned()),
        json!(facts.company_id),
        json!(facts.user_id),
    ];
    let mut keys = Vec::with_capacity(scopes.len());
    for item in scopes {
        keys.push(item.key.as_str());
        values.extend(item.binds.iter().cloned());
    }
    let input = NotificationStatementInput {
        company_id: facts.company_id.clone(),
        user_id: facts.user_id.clone(),
        values_json: Some(Value::Array(values).to_string()),
        cte_prefix: Some(staff_notification_finance_clock().to_owned()),
        runtime_predicate: Some(format!("keys:{}", keys.join(","))),
        ..Default::default()
    };
    plan_staff_notification_list(&input)?;
    Ok(input)
}


#[cfg(test)]
mod tests {
    use super::*;

    fn facts(modes: StaffNotificationPackageModes) -> StaffNotificationScopeFacts {
        StaffNotificationScopeFacts {
            company_id: "company-1".to_owned(),
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            branch_id: None,
            department_id: None,
            role: "manager".to_owned(),
            modules: Vec::new(),
            permissions: Vec::new(),
            authority: None,
            queued_assignment_version: None,
            role_revision: None,
            identity_version: None,
            selected_at: None,
            emergency_until: None,
            hr_appointment_version: None,
            modes,
            learning_histories: None,
            learning_scheduled: StaffNotificationScheduled::True,
            benefits_scheduled: StaffNotificationScheduled::True,
        }
    }

    fn keys(scopes: &[StaffNotificationScope]) -> Vec<&str> {
        scopes.iter().map(|item| item.key.as_str()).collect()
    }

    #[test]
    fn disabled_modes_plan_with_only_the_finance_and_count_binds() {
        let disabled = Some(StaffNotificationPackageMode::Disabled);
        let modes = StaffNotificationPackageModes {
            finance: disabled,
            commerce: disabled,
            projects: disabled,
            legal: disabled,
            assets: disabled,
            talent: disabled,
            manufacturing: disabled,
            people: disabled,
            learning: disabled,
            apps: disabled,
        };
        let scopes = staff_notification_scopes(&facts(modes)).unwrap();
        assert_eq!(scopes.len(), 21);
        assert_eq!(keys(&scopes)[0], "finance:shadow");
        assert_eq!(scopes[0].binds.len(), 6);
        assert_eq!(keys(&scopes)[4], "count:deny:shadow");
        assert_eq!(keys(&scopes)[19], "benefits:off");
        assert_eq!(keys(&scopes)[20], "work:off");
    }

    #[test]
    fn enforced_rich_actor_plans_every_scope() {
        use StaffNotificationPackageMode::Enforced;
        let mut rich = facts(StaffNotificationPackageModes {
            finance: Some(Enforced),
            commerce: Some(Enforced),
            projects: Some(Enforced),
            legal: Some(Enforced),
            assets: Some(Enforced),
            talent: Some(Enforced),
            manufacturing: Some(Enforced),
            people: Some(Enforced),
            learning: Some(Enforced),
            apps: Some(Enforced),
        });
        rich.branch_id = Some("branch-1".to_owned());
        rich.department_id = Some("department-1".to_owned());
        rich.modules = vec![
            "learning".to_owned(),
            "assets".to_owned(),
            "maintenance".to_owned(),
            "talent".to_owned(),
            "legal".to_owned(),
            "benefits".to_owned(),
            "marketing".to_owned(),
            "manufacturing".to_owned(),
        ];
        rich.permissions = vec![
            "records.read".into(),
            "records.review".into(),
            "commerce.read".into(),
            "finance.read".into(),
            "inventory.read".into(),
            "quality.read".into(),
            "legal.read".into(),
            "legal.manage".into(),
            "pms.read".into(),
            "payroll.read".into(),
            "payroll.prepare".into(),
            "people.manage".into(),
            "iam.directory.manage".into(),
            "finance.write".into(),
            "people.time.manage".into(),
            "people.compensation.read".into(),
            "people.compensation.payroll".into(),
            "leave.evidence.read".into(),
            "roster.read".into(),
            "roster.manage".into(),
            "roster.approve".into(),
            "benefits.review".into(),
        ];
        rich.authority = Some(StaffNotificationAuthorityFacts {
            session_id: "session-1".to_owned(),
            revision: 2,
            assignment_version: 3,
        });
        rich.role_revision = Some(4);
        rich.identity_version = Some(5);
        rich.hr_appointment_version = Some(6);
        rich.learning_histories = Some([true, false, true, false]);
        rich.learning_scheduled = StaffNotificationScheduled::Engineering;
        rich.benefits_scheduled = StaffNotificationScheduled::False;
        let scopes = staff_notification_scopes(&rich).unwrap();
        assert_eq!(keys(&scopes)[0], "finance:enforced");
        assert_eq!(scopes[0].binds.len(), 12);
        assert_eq!(keys(&scopes)[9], "learning:1:1010:e");
        assert_eq!(keys(&scopes)[19], "benefits:1:1:1:1:f");
    }

    #[test]
    fn blank_branch_or_department_is_rejected_but_none_is_valid() {
        let disabled = Some(StaffNotificationPackageMode::Disabled);
        let modes = StaffNotificationPackageModes {
            finance: disabled,
            commerce: disabled,
            projects: disabled,
            legal: disabled,
            assets: disabled,
            talent: disabled,
            manufacturing: disabled,
            people: disabled,
            learning: disabled,
            apps: disabled,
        };
        for blank in ["", " ", " \t\n"] {
            let mut branch = facts(modes.clone());
            branch.branch_id = Some(blank.to_owned());
            assert_eq!(
                staff_notification_scopes(&branch).unwrap_err().code,
                "STAFF_NOTIFICATION_INPUT_INVALID"
            );
            assert_eq!(
                branch.actor().unwrap_err().code,
                "STAFF_NOTIFICATION_INPUT_INVALID"
            );
            let mut department = facts(modes.clone());
            department.department_id = Some(blank.to_owned());
            assert_eq!(
                staff_notification_scopes(&department).unwrap_err().code,
                "STAFF_NOTIFICATION_INPUT_INVALID"
            );
            assert_eq!(
                department.actor().unwrap_err().code,
                "STAFF_NOTIFICATION_INPUT_INVALID"
            );
        }
        let unscoped = facts(modes.clone());
        assert!(staff_notification_scopes(&unscoped).is_ok());
        assert!(unscoped.actor().is_ok());
        let mut present = facts(modes);
        present.branch_id = Some("branch-1".to_owned());
        present.department_id = Some("department-1".to_owned());
        assert!(staff_notification_scopes(&present).is_ok());
        assert!(present.actor().is_ok());
    }

    #[test]
    fn incomplete_actor_fails_closed() {
        let mut missing = facts(StaffNotificationPackageModes::default());
        missing.assignment_id = String::new();
        assert_eq!(
            staff_notification_scopes(&missing).unwrap_err().code,
            "STAFF_NOTIFICATION_INPUT_INVALID"
        );
        let mut rich = facts(StaffNotificationPackageModes {
            learning: Some(StaffNotificationPackageMode::Enforced),
            ..Default::default()
        });
        rich.modes.finance = Some(StaffNotificationPackageMode::Disabled);
        rich.modes.commerce = Some(StaffNotificationPackageMode::Disabled);
        rich.modes.projects = Some(StaffNotificationPackageMode::Disabled);
        rich.modes.legal = Some(StaffNotificationPackageMode::Disabled);
        rich.modes.assets = Some(StaffNotificationPackageMode::Disabled);
        rich.modes.talent = Some(StaffNotificationPackageMode::Disabled);
        rich.modes.manufacturing = Some(StaffNotificationPackageMode::Disabled);
        rich.modes.people = Some(StaffNotificationPackageMode::Disabled);
        rich.modes.apps = Some(StaffNotificationPackageMode::Disabled);
        assert_eq!(
            staff_notification_scopes(&rich).unwrap_err().code,
            "STAFF_NOTIFICATION_INPUT_INVALID"
        );
    }
}
