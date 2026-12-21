use super::*;
use erpx_identity_access_server::public::assignment::{
    AssignmentActor, AssignmentRepository, AssignmentRow, PgIdentityAssignments,
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_pms_server::public::booking::{
    PgPmsBookingMailRepository, PmsBookingMailFacts, PmsBookingMailRepository,
    PmsBookingSummary, booking_summary,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, RecordId, UserId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsScopeFacts {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub org_wide: bool,
    pub assignment_id: String,
    pub assignment_version: i64,
    pub assignment_scope: WorkScopeKind,
    pub assignment_scope_node_id: Option<String>,
    pub can_read: bool,
}

pub trait PmsScopePort: Send + Sync {
    fn scope<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, Option<PmsScopeFacts>>;
}

pub struct PgPmsScopePort {
    pool: DatabasePool,
}

impl PgPmsScopePort {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn scope_kind_name(scope: WorkScopeKind) -> &'static str {
    match scope {
        WorkScopeKind::Holding => "holding",
        WorkScopeKind::Branch => "branch",
        WorkScopeKind::Department => "department",
    }
}

fn scope_actor(admitted: &Admitted) -> Option<AssignmentActor> {
    Some(AssignmentActor {
        user_id: UserId::new(&admitted.user_id).ok()?,
        session_id: RecordId::new(&admitted.session_id).ok()?,
        holding_id: HoldingId::new(&admitted.holding_id).ok()?,
        company_id: CompanyId::new(&admitted.company_id).ok()?,
        branch_id: admitted
            .branch_id
            .as_deref()
            .map(RecordId::new)
            .transpose()
            .ok()?,
        department_id: admitted
            .department_id
            .as_deref()
            .map(RecordId::new)
            .transpose()
            .ok()?,
        assignment_id: AssignmentId::new(&admitted.assignment_id).ok()?,
        scope_kind: scope_kind_name(admitted.assignment_scope).to_owned(),
        scope_node_id: admitted
            .assignment_scope_node_id
            .as_deref()
            .map(RecordId::new)
            .transpose()
            .ok()?,
        role: admitted.roles.first().cloned(),
        role_revision: None,
        assignment_version: Some(admitted.assignment_version),
        identity_version: Some(admitted.identity_version),
        authority_revision: None,
        permissions: Vec::new(),
        person_user_ids: Vec::new(),
        platform: false,
        emergency_until: None,
        expires_at: admitted.prepared_at,
    })
}

fn scope_facts(rows: &[AssignmentRow], admitted: &Admitted) -> Option<PmsScopeFacts> {
    let row = rows.iter().find(|row| {
        row.id == admitted.assignment_id
            && row.user_id == admitted.user_id
            && row.company_id == admitted.company_id
            && row.active
            && row.revoked_at.is_none()
            && row.version == admitted.assignment_version
            && admitted.roles.len() == 1
            && admitted.roles.first() == Some(&row.role)
    })?;
    let assignment_scope = match row.scope_kind.as_str() {
        "holding" => WorkScopeKind::Holding,
        "branch" => WorkScopeKind::Branch,
        "department" => WorkScopeKind::Department,
        _ => return None,
    };
    let modules = serde_json::from_str::<serde_json::Value>(&row.modules_json).ok()?;
    let can_read = modules
        .as_array()?
        .iter()
        .any(|module| module.as_str() == Some("pms"));
    Some(PmsScopeFacts {
        user_id: row.user_id.clone(),
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        department_id: if assignment_scope == WorkScopeKind::Department {
            row.scope_node_id.clone()
        } else {
            None
        },
        org_wide: assignment_scope == WorkScopeKind::Holding,
        assignment_id: row.id.clone(),
        assignment_version: row.version,
        assignment_scope,
        assignment_scope_node_id: row.scope_node_id.clone(),
        can_read,
    })
}

impl PmsScopePort for PgPmsScopePort {
    fn scope<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, Option<PmsScopeFacts>> {
        let Some(actor) = scope_actor(admitted) else {
            return Box::pin(async move { Ok(None) });
        };
        let prepared_at = admitted.prepared_at;
        let snapshot = admitted.clone();
        Box::pin(async move {
            PgUnitOfWork::new(self.pool.clone())
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let actor = actor.clone();
                        let snapshot = snapshot.clone();
                        Box::pin(async move {
                            let mut repository =
                                PgIdentityAssignments::new(&mut *connection);
                            let rows = repository.workspace_rows(&actor, prepared_at).await?;
                            Ok(scope_facts(&rows, &snapshot))
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

const PMS_READ: &str = "pms.read";

pub fn pms_scope_from_context(
    current: &AuthorizedWorkContext,
    holding: &HoldingId,
    company: &CompanyId,
) -> Result<PmsScopeFacts, BusinessError> {
    if current.holding_id() != holding || current.require_permission(PMS_READ).is_err() {
        return Err(record_denied());
    }
    let trusted = TrustedActor::from_context(current)?;
    pms_scope_from_trusted(&trusted, current.modules(), holding, company)
}

fn pms_scope_from_trusted(
    trusted: &TrustedActor,
    modules: &[String],
    holding: &HoldingId,
    company: &CompanyId,
) -> Result<PmsScopeFacts, BusinessError> {
    if trusted.holding_id != holding.as_str()
        || trusted.company_id != company.as_str()
        || !trusted.permissions.contains(PMS_READ)
        || !modules.iter().any(|module| module == "pms")
    {
        return Err(record_denied());
    }
    Ok(PmsScopeFacts {
        user_id: trusted.user_id.clone(),
        company_id: trusted.company_id.clone(),
        branch_id: trusted.branch_id.clone(),
        department_id: if trusted.assignment_scope == WorkScopeKind::Department {
            trusted.assignment_scope_node_id.clone()
        } else {
            None
        },
        org_wide: trusted.org_wide,
        assignment_id: trusted.assignment_id.clone(),
        assignment_version: trusted.assignment_version,
        assignment_scope: trusted.assignment_scope,
        assignment_scope_node_id: trusted.assignment_scope_node_id.clone(),
        can_read: true,
    })
}

pub struct PmsWorkContextScopePort {
    facts: PmsScopeFacts,
}

impl PmsWorkContextScopePort {
    pub fn from_context(
        current: &AuthorizedWorkContext,
        holding: &HoldingId,
        company: &CompanyId,
    ) -> Result<Self, BusinessError> {
        Ok(Self {
            facts: pms_scope_from_context(current, holding, company)?,
        })
    }
}

impl PmsScopePort for PmsWorkContextScopePort {
    fn scope<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, Option<PmsScopeFacts>> {
        let facts = self.facts.clone();
        Box::pin(async move { Ok(Some(facts)) })
    }
}

fn ensure_scope(
    facts: Option<PmsScopeFacts>,
    admitted: &Admitted,
) -> Result<PmsScopeFacts, BusinessError> {
    let facts = facts.ok_or_else(record_denied)?;
    if !facts.can_read
        || !valid_id(&facts.user_id)
        || !valid_id(&facts.company_id)
        || !valid_id(&facts.assignment_id)
        || facts.assignment_version < 0
        || facts.branch_id.as_deref().is_some_and(|branch| !valid_id(branch))
        || facts
            .department_id
            .as_deref()
            .is_some_and(|department| !valid_id(department))
        || facts.user_id != admitted.user_id
        || facts.company_id != admitted.company_id
        || facts.assignment_id != admitted.assignment_id
        || facts.assignment_version != admitted.assignment_version
        || facts.assignment_scope != admitted.assignment_scope
        || facts.assignment_scope_node_id != admitted.assignment_scope_node_id
        || facts.org_wide != admitted.org_wide
        || admitted
            .branch_id
            .as_deref()
            .is_some_and(|branch| facts.branch_id.as_deref() != Some(branch))
        || admitted
            .department_id
            .as_deref()
            .is_some_and(|department| facts.department_id.as_deref() != Some(department))
    {
        return Err(record_denied());
    }
    Ok(facts)
}

pub struct PmsOwnerQuery {
    pool: DatabasePool,
    holding: HoldingId,
    company: CompanyId,
    scopes: Arc<dyn PmsScopePort>,
}

const FIELDS: [&str; 10] = [
    "advance",
    "currency",
    "guestAccountDue",
    "id",
    "number",
    "paymentState",
    "postedRoomTotal",
    "state",
    "total",
    "version",
];

impl PmsOwnerQuery {
    pub fn new(
        pool: DatabasePool,
        holding: HoldingId,
        company: CompanyId,
        scopes: Arc<dyn PmsScopePort>,
    ) -> Self {
        Self {
            pool,
            holding,
            company,
            scopes,
        }
    }

    pub fn for_pool(
        pool: DatabasePool,
        holding: HoldingId,
        company: CompanyId,
        scopes: Arc<dyn PmsScopePort>,
    ) -> Self {
        Self::new(pool, holding, company, scopes)
    }

    pub fn registration(
        pool: DatabasePool,
        holding: HoldingId,
        company: CompanyId,
        scopes: Arc<dyn PmsScopePort>,
    ) -> (Target, Arc<dyn OwnerQuery>) {
        (Self::target(), Arc::new(Self::new(pool, holding, company, scopes)))
    }

    pub fn registered(
        pool: DatabasePool,
        holding: HoldingId,
        company: CompanyId,
        current: &AuthorizedWorkContext,
    ) -> Result<(Target, Arc<dyn OwnerQuery>), BusinessError> {
        let scopes = PmsWorkContextScopePort::from_context(current, &holding, &company)?;
        Ok((
            Self::target(),
            Arc::new(Self::new(pool, holding, company, Arc::new(scopes))),
        ))
    }

    pub fn target() -> Target {
        Target {
            app: "pms".to_owned(),
            module: "pms".to_owned(),
            record_type: "booking".to_owned(),
        }
    }
}

fn position(
    admitted: &Admitted,
    holding_id: &str,
    company_id: &str,
) -> Result<(String, String), BusinessError> {
    if admitted.target != PmsOwnerQuery::target() {
        return Err(invalid());
    }
    if admitted.agg.is_some() {
        return Err(agg_denied());
    }
    if admitted.holding_id != holding_id || admitted.company_id != company_id {
        return Err(record_denied());
    }
    if admitted.record_version < 1 {
        return Err(record_denied());
    }
    if admitted.identity_version < 0 || admitted.prepared_at <= 0 {
        return Err(invalid());
    }
    if !valid_id(&admitted.user_id)
        || !valid_id(&admitted.session_id)
        || admitted.roles.len() > MAX_ROLES
        || admitted.roles.iter().any(|role| !valid_id(role))
        || admitted
            .branch_id
            .as_deref()
            .is_some_and(|branch| !valid_id(branch))
        || admitted
            .department_id
            .as_deref()
            .is_some_and(|department| !valid_id(department))
    {
        return Err(invalid());
    }
    super::assignment::validate_assignment(admitted)?;
    if admitted.department_id.is_some() {
        return Err(record_denied());
    }
    if matches!(admitted.assignment_scope, WorkScopeKind::Holding)
        && admitted.branch_id.is_some()
    {
        return Err(record_denied());
    }
    if !admitted.sorts.is_empty() || admitted.offset != 0 {
        return Err(invalid());
    }
    if admitted.limit == 0 || admitted.limit > MAX_LIMIT {
        return Err(invalid());
    }
    if admitted.fields.is_empty() || admitted.fields.len() > MAX_FIELDS {
        return Err(invalid());
    }
    let projected: BTreeSet<&str> = admitted
        .fields
        .iter()
        .map(|field| field.field.as_str())
        .collect();
    if projected.len() != admitted.fields.len()
        || !projected.iter().all(|field| FIELDS.contains(field))
    {
        return Err(field_denied());
    }
    if admitted.filters.len() != 2 {
        return Err(invalid());
    }
    let mut property_id: Option<String> = None;
    let mut reservation_id: Option<String> = None;
    for filter in &admitted.filters {
        if filter.op != Op::Eq || filter.values.len() != 1 {
            return Err(invalid());
        }
        let Val::Text(value) = &filter.values[0] else {
            return Err(invalid());
        };
        if !valid_id(value) {
            return Err(invalid());
        }
        match filter.field.as_str() {
            "propertyId" if property_id.is_none() => {
                property_id = Some(value.clone());
            }
            "reservationId" if reservation_id.is_none() => {
                reservation_id = Some(value.clone());
            }
            _ => return Err(invalid()),
        }
    }
    match (property_id, reservation_id) {
        (Some(property_id), Some(reservation_id)) => Ok((property_id, reservation_id)),
        _ => Err(invalid()),
    }
}

fn property_in_scope(
    property_company: &str,
    property_branch: &str,
    company_id: &str,
    assignment_scope: WorkScopeKind,
    assignment_scope_node_id: Option<&str>,
) -> Result<(), BusinessError> {
    if property_company != company_id {
        return Err(record_denied());
    }
    match assignment_scope {
        WorkScopeKind::Holding => Ok(()),
        WorkScopeKind::Branch => match assignment_scope_node_id {
            Some(branch) if property_branch == branch => Ok(()),
            _ => Err(record_denied()),
        },
        WorkScopeKind::Department => Err(record_denied()),
    }
}

fn facts_bound(
    facts: &PmsBookingMailFacts,
    property_id: &str,
    reservation_id: &str,
) -> Result<(), BusinessError> {
    let guest_id = facts
        .reservation
        .data
        .get("guestId")
        .and_then(serde_json::Value::as_str);
    if facts.property.id != property_id
        || facts.reservation.id != reservation_id
        || guest_id != Some(facts.guest.id.as_str())
    {
        return Err(record_denied());
    }
    Ok(())
}

fn summary_val(summary: &PmsBookingSummary, field: &str) -> Result<Val, BusinessError> {
    Ok(match field {
        "id" => Val::Text(summary.id.clone()),
        "number" => Val::Text(summary.number.clone()),
        "state" => Val::Text(summary.state.clone()),
        "paymentState" => Val::Text(summary.payment_state.clone()),
        "currency" => Val::Text(summary.currency.clone()),
        "version" => Val::Int(summary.version),
        "total" => Val::Int(summary.total),
        "advance" => Val::Int(summary.advance),
        "guestAccountDue" => Val::Int(summary.guest_account_due),
        "postedRoomTotal" => Val::Int(summary.posted_room_total),
        _ => return Err(field_denied()),
    })
}

fn summary_row(
    summary: &PmsBookingSummary,
    fields: &[FieldPlan],
) -> Result<BTreeMap<String, Val>, BusinessError> {
    let mut row = BTreeMap::new();
    for plan in fields {
        let value = summary_val(summary, &plan.field)?;
        if !plan.masked && !value.valid() {
            return Err(owner_down());
        }
        row.insert(plan.field.clone(), value);
    }
    Ok(row)
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => owner_down(),
    }
}

impl OwnerQuery for PmsOwnerQuery {
    fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply> {
        Box::pin(async move {
            let (property_id, reservation_id) =
                position(admitted, self.holding.as_str(), self.company.as_str())?;
            let fresh = self.scopes.scope(admitted).await?;
            ensure_scope(fresh, admitted)?;
            let pool = self.pool.clone();
            let company_id = admitted.company_id.clone();
            let assignment_scope = admitted.assignment_scope;
            let assignment_scope_node_id = admitted.assignment_scope_node_id.clone();
            let prepared_at = admitted.prepared_at;
            let summary = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let company_id = company_id.clone();
                        let assignment_scope_node_id = assignment_scope_node_id.clone();
                        let property_id = property_id.clone();
                        let reservation_id = reservation_id.clone();
                        Box::pin(async move {
                            let mut repository =
                                PgPmsBookingMailRepository::new(&mut *connection);
                            let facts = repository
                                .load_mail_facts(&property_id, &reservation_id)
                                .await?;
                            property_in_scope(
                                &facts.property.company_id,
                                &facts.property.branch_id,
                                &company_id,
                                assignment_scope,
                                assignment_scope_node_id.as_deref(),
                            )
                            .map_err(PgTransactionError::Business)?;
                            facts_bound(&facts, &property_id, &reservation_id)
                                .map_err(PgTransactionError::Business)?;
                            let summary = booking_summary(&facts, prepared_at)
                                .map_err(PgTransactionError::Business)?;
                            Ok(summary)
                        })
                    },
                )
                .await
                .map_err(business)?;
            Ok(OwnerReply::Rows(vec![summary_row(&summary, &admitted.fields)?]))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_pms_server::public::booking::{
        PmsBookingCancellation, PmsBookingGuest, PmsBookingHotel, PmsBookingMailFacts,
    };
    use erpx_pms_server::public::room_board::{PmsPropertyRow, PmsRecord};

    fn text(value: &str) -> Val {
        Val::Text(value.to_string())
    }

    fn admitted() -> Admitted {
        Admitted {
            target: PmsOwnerQuery::target(),
            user_id: "u1".to_string(),
            holding_id: "h1".to_string(),
            company_id: "c1".to_string(),
            branch_id: Some("b1".to_string()),
            department_id: None,
            org_wide: false,
            record_version: 1,
            session_id: "s1".to_string(),
            roles: vec!["front_desk".to_string()],
            identity_version: 1,
            assignment_id: "a1".to_string(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".to_string()),
            prepared_at: 100,
            fields: vec![FieldPlan {
                field: "id".to_string(),
                masked: false,
            }],
            filters: vec![
                Filter {
                    field: "propertyId".to_string(),
                    op: Op::Eq,
                    values: vec![text("prop1")],
                },
                Filter {
                    field: "reservationId".to_string(),
                    op: Op::Eq,
                    values: vec![text("res1")],
                },
            ],
            sorts: Vec::new(),
            limit: 1,
            offset: 0,
            agg: None,
        }
    }

    fn summary() -> PmsBookingSummary {
        PmsBookingSummary {
            posted_room_total: 400,
            id: "res1".to_string(),
            number: "B-100".to_string(),
            state: "confirmed".to_string(),
            hotel: PmsBookingHotel {
                id: "prop1".to_string(),
                name: "Hotel".to_string(),
                address: "1 Road".to_string(),
                contact_email: "stay@hotel.test".to_string(),
                contact_phone: "555".to_string(),
            },
            guest: PmsBookingGuest {
                name: "Guest".to_string(),
                email: "guest@example.test".to_string(),
            },
            payment_state: "pay_at_hotel".to_string(),
            currency: "THB".to_string(),
            version: 3,
            history: serde_json::Value::Null,
            total: 1000,
            advance: 200,
            guest_account_due: 800,
            policy: serde_json::Value::Null,
            rooms: Vec::new(),
            cancellation: PmsBookingCancellation {
                allowed: true,
                reason: "Cancel all rooms without a fee".to_string(),
            },
        }
    }

    #[test]
    fn valid_position_passes_in_either_filter_order() {
        assert_eq!(
            position(&admitted(), "h1", "c1").unwrap(),
            ("prop1".to_string(), "res1".to_string())
        );
        let mut swapped = admitted();
        swapped.filters.reverse();
        assert_eq!(
            position(&swapped, "h1", "c1").unwrap(),
            ("prop1".to_string(), "res1".to_string())
        );
    }

    #[test]
    fn wrong_holding_company_target_and_department_fail_closed() {
        let admitted = admitted();
        assert_eq!(
            position(&admitted, "h2", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(
            position(&admitted, "h1", "c2").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wrong_target = admitted.clone();
        wrong_target.target.record_type = "stay".to_string();
        assert_eq!(
            position(&wrong_target, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut department = admitted.clone();
        department.department_id = Some("d1".to_string());
        assert_eq!(
            position(&department, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn stale_revision_agg_sorts_offset_and_limit_fail_closed() {
        let mut stale = admitted();
        stale.record_version = 0;
        assert_eq!(
            position(&stale, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut aggregated = admitted();
        aggregated.agg = Some(Agg {
            kind: AggKind::Count,
            field: None,
            group_by: None,
        });
        assert_eq!(
            position(&aggregated, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_AGGREGATE_DENIED"
        );
        let mut sorted = admitted();
        sorted.sorts = vec![Sort {
            field: "id".to_string(),
            descending: false,
        }];
        assert_eq!(
            position(&sorted, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut offset = admitted();
        offset.offset = 1;
        assert_eq!(
            position(&offset, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut limited = admitted();
        limited.limit = 0;
        assert_eq!(
            position(&limited, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
    }

    #[test]
    fn nested_and_unknown_fields_fail_closed() {
        for field in ["hotel", "guest", "rooms", "policy", "history", "cancellation", "secret"] {
            let mut admitted = admitted();
            admitted.fields = vec![FieldPlan {
                field: field.to_string(),
                masked: false,
            }];
            assert_eq!(
                position(&admitted, "h1", "c1").unwrap_err().code,
                "WORKSPACE_QUERY_FIELD_DENIED"
            );
        }
    }

    #[test]
    fn position_requires_exact_eq_text_pair() {
        let mut in_filter = admitted();
        in_filter.filters[0].op = Op::In;
        in_filter.filters[0].values = vec![text("prop1"), text("prop2")];
        assert_eq!(
            position(&in_filter, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut missing = admitted();
        missing.filters.pop();
        assert_eq!(
            position(&missing, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut extra = admitted();
        extra.filters.push(Filter {
            field: "state".to_string(),
            op: Op::Eq,
            values: vec![text("confirmed")],
        });
        assert_eq!(
            position(&extra, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut duplicate = admitted();
        duplicate.filters[1].field = "propertyId".to_string();
        assert_eq!(
            position(&duplicate, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut int_value = admitted();
        int_value.filters[0].values = vec![Val::Int(1)];
        assert_eq!(
            position(&int_value, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
    }

    #[test]
    fn property_scope_requires_company_and_branch() {
        assert!(property_in_scope("c1", "b1", "c1", WorkScopeKind::Branch, Some("b1")).is_ok());
        assert!(property_in_scope("c1", "b2", "c1", WorkScopeKind::Holding, None).is_ok());
        assert_eq!(
            property_in_scope("c2", "b1", "c1", WorkScopeKind::Branch, Some("b1"))
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(
            property_in_scope("c1", "b2", "c1", WorkScopeKind::Branch, Some("b1"))
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(
            property_in_scope("c1", "b1", "c1", WorkScopeKind::Branch, None)
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(
            property_in_scope("c1", "b1", "c1", WorkScopeKind::Department, Some("d1"))
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn wrong_assignment_or_scope_fails_closed() {
        let mut blank = admitted();
        blank.assignment_id = String::new();
        assert_eq!(
            position(&blank, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut noncanonical = admitted();
        noncanonical.assignment_id = "a 1".to_string();
        assert_eq!(
            position(&noncanonical, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut stale = admitted();
        stale.assignment_version = -1;
        assert_eq!(
            position(&stale, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut invalid_node = admitted();
        invalid_node.assignment_scope_node_id = Some("b 1".to_string());
        assert_eq!(
            position(&invalid_node, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wrong_node = admitted();
        wrong_node.assignment_scope_node_id = Some("b2".to_string());
        assert_eq!(
            position(&wrong_node, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut missing_branch = admitted();
        missing_branch.branch_id = None;
        assert_eq!(
            position(&missing_branch, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut fake_org_wide = admitted();
        fake_org_wide.org_wide = true;
        assert_eq!(
            position(&fake_org_wide, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding = admitted();
        holding.assignment_scope = WorkScopeKind::Holding;
        holding.assignment_scope_node_id = None;
        holding.branch_id = None;
        holding.org_wide = true;
        assert_eq!(
            position(&holding, "h1", "c1").unwrap(),
            ("prop1".to_string(), "res1".to_string())
        );
        let mut department = admitted();
        department.assignment_scope = WorkScopeKind::Department;
        department.assignment_scope_node_id = Some("d1".to_string());
        department.department_id = Some("d1".to_string());
        assert_eq!(
            position(&department, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut department_wide = admitted();
        department_wide.assignment_scope = WorkScopeKind::Department;
        department_wide.assignment_scope_node_id = Some("d1".to_string());
        department_wide.department_id = Some("d1".to_string());
        department_wide.org_wide = true;
        assert_eq!(
            position(&department_wide, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_node = admitted();
        holding_node.assignment_scope = WorkScopeKind::Holding;
        holding_node.assignment_scope_node_id = Some("b1".to_string());
        holding_node.branch_id = None;
        holding_node.org_wide = true;
        assert_eq!(
            position(&holding_node, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_branch = admitted();
        holding_branch.assignment_scope = WorkScopeKind::Holding;
        holding_branch.assignment_scope_node_id = None;
        holding_branch.org_wide = true;
        assert_eq!(
            position(&holding_branch, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    fn scope_facts() -> PmsScopeFacts {
        PmsScopeFacts {
            user_id: "u1".to_string(),
            company_id: "c1".to_string(),
            branch_id: Some("b1".to_string()),
            department_id: None,
            org_wide: false,
            assignment_id: "a1".to_string(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".to_string()),
            can_read: true,
        }
    }

    fn mail_facts() -> PmsBookingMailFacts {
        PmsBookingMailFacts {
            property: PmsPropertyRow {
                id: "prop1".to_string(),
                company_id: "c1".to_string(),
                branch_id: "b1".to_string(),
                name: "Hotel".to_string(),
                business_date: "2026-01-01".to_string(),
                state: "open".to_string(),
                config_json: "{}".to_string(),
                version: 1,
            },
            reservation: PmsRecord {
                id: "res1".to_string(),
                kind: "reservation".to_string(),
                version: 3,
                updated_at: 100,
                data: serde_json::json!({ "guestId": "g1" }),
            },
            guest: PmsRecord {
                id: "g1".to_string(),
                kind: "guest".to_string(),
                version: 1,
                updated_at: 100,
                data: serde_json::json!({
                    "name": "Guest",
                    "email": "guest@example.test"
                }),
            },
            room_types: Vec::new(),
            stays: Vec::new(),
            accounts: Vec::new(),
            entries: Vec::new(),
            refunds: Vec::new(),
        }
    }

    #[test]
    fn facts_bound_requires_selected_property_reservation_and_guest() {
        assert!(facts_bound(&mail_facts(), "prop1", "res1").is_ok());
        assert_eq!(
            facts_bound(&mail_facts(), "prop2", "res1")
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(
            facts_bound(&mail_facts(), "prop1", "res2")
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut foreign_guest = mail_facts();
        foreign_guest.guest.id = "g2".to_string();
        assert_eq!(
            facts_bound(&foreign_guest, "prop1", "res1")
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut missing_guest = mail_facts();
        missing_guest.reservation.data = serde_json::json!({});
        assert_eq!(
            facts_bound(&missing_guest, "prop1", "res1")
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn fresh_scope_mismatch_and_unreadable_assignment_fail_closed() {
        let admitted = admitted();
        assert!(ensure_scope(Some(scope_facts()), &admitted).is_ok());
        assert_eq!(
            ensure_scope(None, &admitted).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut stale = scope_facts();
        stale.assignment_version = 2;
        assert_eq!(
            ensure_scope(Some(stale), &admitted).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wrong_company = scope_facts();
        wrong_company.company_id = "c2".to_string();
        assert_eq!(
            ensure_scope(Some(wrong_company), &admitted).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wrong_user = scope_facts();
        wrong_user.user_id = "u2".to_string();
        assert_eq!(
            ensure_scope(Some(wrong_user), &admitted).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wrong_node = scope_facts();
        wrong_node.assignment_scope_node_id = Some("b2".to_string());
        assert_eq!(
            ensure_scope(Some(wrong_node), &admitted).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wrong_branch = scope_facts();
        wrong_branch.branch_id = Some("b2".to_string());
        assert_eq!(
            ensure_scope(Some(wrong_branch), &admitted).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut unreadable = scope_facts();
        unreadable.can_read = false;
        assert_eq!(
            ensure_scope(Some(unreadable), &admitted).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding = scope_facts();
        holding.org_wide = true;
        holding.assignment_scope = WorkScopeKind::Holding;
        holding.assignment_scope_node_id = None;
        holding.branch_id = None;
        let mut wide = admitted.clone();
        wide.branch_id = None;
        wide.org_wide = true;
        wide.assignment_scope = WorkScopeKind::Holding;
        wide.assignment_scope_node_id = None;
        assert!(ensure_scope(Some(holding), &wide).is_ok());
    }

    #[test]
    fn summary_values_map_all_ten_scalars() {
        let summary = summary();
        assert_eq!(summary_val(&summary, "id").unwrap(), text("res1"));
        assert_eq!(summary_val(&summary, "number").unwrap(), text("B-100"));
        assert_eq!(summary_val(&summary, "state").unwrap(), text("confirmed"));
        assert_eq!(
            summary_val(&summary, "paymentState").unwrap(),
            text("pay_at_hotel")
        );
        assert_eq!(summary_val(&summary, "currency").unwrap(), text("THB"));
        assert_eq!(summary_val(&summary, "version").unwrap(), Val::Int(3));
        assert_eq!(summary_val(&summary, "total").unwrap(), Val::Int(1000));
        assert_eq!(summary_val(&summary, "advance").unwrap(), Val::Int(200));
        assert_eq!(
            summary_val(&summary, "guestAccountDue").unwrap(),
            Val::Int(800)
        );
        assert_eq!(
            summary_val(&summary, "postedRoomTotal").unwrap(),
            Val::Int(400)
        );
        assert_eq!(
            summary_val(&summary, "hotel").unwrap_err().code,
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        let row = summary_row(
            &summary,
            &[
                FieldPlan {
                    field: "id".to_string(),
                    masked: false,
                },
                FieldPlan {
                    field: "total".to_string(),
                    masked: true,
                },
            ],
        )
        .unwrap();
        assert_eq!(row["id"], text("res1"));
        assert_eq!(row["total"], Val::Int(1000));
    }

    fn assignment_row() -> AssignmentRow {
        AssignmentRow {
            id: "a1".to_string(),
            user_id: "u1".to_string(),
            role: "front_desk".to_string(),
            modules_json: "[\"pms\"]".to_string(),
            company_id: "c1".to_string(),
            branch_id: Some("b1".to_string()),
            valid_from: 0,
            valid_until: 200,
            revoked_at: None,
            version: 1,
            scope_kind: "branch".to_string(),
            scope_node_id: Some("b1".to_string()),
            parent_id: None,
            source: "manual".to_string(),
            source_id: None,
            identity_status: None,
            login_policy: None,
            person_id: None,
            connection_id: None,
            identity_version: Some(1),
            group_name: None,
            mapping_connection_id: None,
            directory_enabled: None,
            observed_at: None,
            connection_status: None,
            active: true,
        }
    }

    #[test]
    fn scope_facts_reads_real_assignment_rows() {
        let admitted = admitted();
        let facts = super::scope_facts(&[assignment_row()], &admitted).unwrap();
        assert_eq!(facts.user_id, "u1");
        assert_eq!(facts.branch_id.as_deref(), Some("b1"));
        assert_eq!(facts.department_id, None);
        assert!(!facts.org_wide);
        assert_eq!(facts.assignment_scope, WorkScopeKind::Branch);
        assert!(facts.can_read);
        assert!(ensure_scope(Some(facts), &admitted).is_ok());
        let mut revoked = assignment_row();
        revoked.revoked_at = Some(50);
        assert!(super::scope_facts(&[revoked], &admitted).is_none());
        let mut inactive = assignment_row();
        inactive.active = false;
        assert!(super::scope_facts(&[inactive], &admitted).is_none());
        let mut stale = assignment_row();
        stale.version = 2;
        assert!(super::scope_facts(&[stale], &admitted).is_none());
        let mut unreadable = assignment_row();
        unreadable.modules_json = "[\"finance\"]".to_string();
        let facts = super::scope_facts(&[unreadable], &admitted).unwrap();
        assert!(!facts.can_read);
        assert_eq!(
            ensure_scope(Some(facts), &admitted).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding = assignment_row();
        holding.scope_kind = "holding".to_string();
        holding.scope_node_id = None;
        holding.branch_id = None;
        let mut wide = admitted.clone();
        wide.branch_id = None;
        wide.org_wide = true;
        wide.assignment_scope = WorkScopeKind::Holding;
        wide.assignment_scope_node_id = None;
        let facts = super::scope_facts(&[holding], &wide).unwrap();
        assert!(facts.org_wide && facts.can_read);
        assert!(ensure_scope(Some(facts), &wide).is_ok());
    }

    fn trusted_actor() -> TrustedActor {
        TrustedActor {
            user_id: "u1".to_string(),
            holding_id: "h1".to_string(),
            company_id: "c1".to_string(),
            branch_id: Some("b1".to_string()),
            department_id: None,
            org_wide: false,
            session_id: "s1".to_string(),
            roles: BTreeSet::from(["front_desk".to_string()]),
            permissions: BTreeSet::from(["pms.read".to_string()]),
            expires_at: 1000,
            identity_version: 1,
            assignment_id: "a1".to_string(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".to_string()),
        }
    }

    #[test]
    fn work_context_scope_denies_wrong_holding_company_and_module() {
        let holding = HoldingId::new("h1").unwrap();
        let company = CompanyId::new("c1").unwrap();
        let modules = vec!["pms".to_string()];
        let facts = pms_scope_from_trusted(&trusted_actor(), &modules, &holding, &company).unwrap();
        assert!(facts.can_read);
        assert!(ensure_scope(Some(facts), &admitted()).is_ok());
        let mut wrong_holding = trusted_actor();
        wrong_holding.holding_id = "h2".to_string();
        assert_eq!(
            pms_scope_from_trusted(&wrong_holding, &modules, &holding, &company)
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wrong_company = trusted_actor();
        wrong_company.company_id = "c2".to_string();
        assert_eq!(
            pms_scope_from_trusted(&wrong_company, &modules, &holding, &company)
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(
            pms_scope_from_trusted(
                &trusted_actor(),
                &["finance".to_string()],
                &holding,
                &company
            )
            .unwrap_err()
            .code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn pms_scope_denies_missing_pms_read_permission() {
        let holding = HoldingId::new("h1").unwrap();
        let company = CompanyId::new("c1").unwrap();
        let modules = vec!["pms".to_string()];
        assert!(
            pms_scope_from_trusted(&trusted_actor(), &modules, &holding, &company).is_ok()
        );
        for permissions in [
            BTreeSet::new(),
            BTreeSet::from(["finance.read".to_string()]),
            BTreeSet::from(["pms.write".to_string()]),
            BTreeSet::from(["pms.*".to_string()]),
            BTreeSet::from(["module.pms.read".to_string()]),
            BTreeSet::from(["PMS.READ".to_string()]),
        ] {
            let mut denied = trusted_actor();
            denied.permissions = permissions;
            assert_eq!(
                pms_scope_from_trusted(&denied, &modules, &holding, &company)
                    .unwrap_err()
                    .code,
                "WORKSPACE_QUERY_RECORD_DENIED"
            );
        }
        let mut authorized = trusted_actor();
        authorized.permissions = BTreeSet::from(["pms.read".to_string()]);
        let facts =
            pms_scope_from_trusted(&authorized, &modules, &holding, &company).unwrap();
        assert!(facts.can_read);
        assert!(ensure_scope(Some(facts), &admitted()).is_ok());
    }
}


