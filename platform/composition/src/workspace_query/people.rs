use super::*;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_people_payroll_server::public::holding_directory::{
    DirectoryPerson, HoldingDirectoryRead, HoldingDirectoryScope, PgHoldingDirectoryRead,
    read_holding_directory,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use std::sync::Arc;

const FIELDS: [&str; 11] = [
    "id",
    "personId",
    "userId",
    "companyId",
    "branchId",
    "departmentId",
    "positionId",
    "legalName",
    "jobTitle",
    "workEmail",
    "workPhone",
];

pub trait PeopleScopePort: Send + Sync {
    fn scope<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, Option<HoldingDirectoryScope>>;
}

pub struct AdmittedPeopleScope;

impl PeopleScopePort for AdmittedPeopleScope {
    fn scope<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, Option<HoldingDirectoryScope>> {
        Box::pin(async move {
            if admitted.target != PeopleOwnerQuery::target()
                || super::assignment::validate_assignment(admitted).is_err()
                || admitted.roles.len() != 1
            {
                return Ok::<Option<HoldingDirectoryScope>, BusinessError>(None);
            }
            let Some(role) = admitted.roles.first() else {
                return Ok::<Option<HoldingDirectoryScope>, BusinessError>(None);
            };
            if !valid_id(&admitted.user_id)
                || !valid_id(&admitted.holding_id)
                || !valid_id(&admitted.company_id)
                || !valid_id(role)
            {
                return Ok::<Option<HoldingDirectoryScope>, BusinessError>(None);
            }
            let assignment_scope = match admitted.assignment_scope {
                WorkScopeKind::Holding => "holding",
                WorkScopeKind::Branch => "branch",
                WorkScopeKind::Department => "department",
            };
            Ok::<Option<HoldingDirectoryScope>, BusinessError>(Some(HoldingDirectoryScope {
                holding_id: admitted.holding_id.clone(),
                binding_id: admitted.holding_id.clone(),
                company_id: admitted.company_id.clone(),
                scope_holding_id: Some(admitted.holding_id.clone()),
                scope_company_id: Some(admitted.company_id.clone()),
                assignment_id: admitted.assignment_id.clone(),
                user_id: admitted.user_id.clone(),
                role: role.clone(),
                assignment_scope: assignment_scope.into(),
            }))
        })
    }
}

pub struct PeopleOwnerQuery {
    reader: Arc<dyn HoldingDirectoryRead>,
    scopes: Arc<dyn PeopleScopePort>,
}

impl PeopleOwnerQuery {
    pub fn new(reader: Arc<dyn HoldingDirectoryRead>, scopes: Arc<dyn PeopleScopePort>) -> Self {
        Self { reader, scopes }
    }

    pub fn for_pool(pool: DatabasePool, scopes: Arc<dyn PeopleScopePort>) -> Self {
        Self::new(Arc::new(PgHoldingDirectoryRead::new(pool)), scopes)
    }

    pub fn registered(
        pool: DatabasePool,
        current: &AuthorizedWorkContext,
    ) -> Result<(Target, Arc<dyn OwnerQuery>), BusinessError> {
        let _ = TrustedActor::from_context(current)?;
        Ok((
            Self::target(),
            Arc::new(Self::for_pool(pool, Arc::new(AdmittedPeopleScope))),
        ))
    }

    pub fn target() -> Target {
        Target {
            app: "ops".to_owned(),
            module: "people".to_owned(),
            record_type: "person".to_owned(),
        }
    }

    async fn run(&self, admitted: &Admitted) -> Result<OwnerReply, BusinessError> {
        if admitted.target != Self::target()
            || admitted.agg.is_some()
            || !admitted.sorts.is_empty()
            || admitted.fields.is_empty()
            || admitted.record_version < 1
            || admitted.identity_version < 0
            || admitted.prepared_at <= 0
            || !admitted
                .fields
                .iter()
                .all(|plan| FIELDS.contains(&plan.field.as_str()))
            || !admitted.filters.iter().all(filter_ok)
        {
            return Err(owner_down());
        }
        super::assignment::validate_assignment(admitted)?;
        if matches!(admitted.assignment_scope, WorkScopeKind::Holding)
            && (admitted.branch_id.is_some() || admitted.department_id.is_some())
        {
            return Err(record_denied());
        }
        let scope = match self.scopes.scope(admitted).await {
            Ok(Some(scope)) => scope,
            Ok(None) => return Err(record_denied()),
            Err(_) => return Err(owner_down()),
        };
        if !scope_ok(&scope, admitted) {
            return Err(record_denied());
        }
        let directory = read_holding_directory(&*self.reader, &scope).await?;
        let mut rows: Vec<BTreeMap<String, Val>> = Vec::new();
        for person in &directory.people {
            if person.company_id != admitted.company_id {
                continue;
            }
            if !admitted.org_wide {
                let in_scope = match admitted.assignment_scope {
                    WorkScopeKind::Holding => false,
                    WorkScopeKind::Branch => {
                        admitted.assignment_scope_node_id.is_some()
                            && person.branch_id.as_deref()
                                == admitted.assignment_scope_node_id.as_deref()
                    }
                    WorkScopeKind::Department => {
                        admitted.assignment_scope_node_id.is_some()
                            && person.department_id.as_deref()
                                == admitted.assignment_scope_node_id.as_deref()
                    }
                };
                if !in_scope {
                    continue;
                }
            }
            if !admitted
                .filters
                .iter()
                .all(|filter| filter_matches(filter, person))
            {
                continue;
            }
            let mut row: BTreeMap<String, Val> = BTreeMap::new();
            for plan in &admitted.fields {
                let value = person_val(person, &plan.field).ok_or_else(owner_down)?;
                if !plan.masked && !value.valid() {
                    return Err(owner_down());
                }
                row.insert(plan.field.clone(), value);
            }
            rows.push(row);
        }
        let out: Vec<BTreeMap<String, Val>> = rows
            .into_iter()
            .skip(admitted.offset as usize)
            .take(admitted.limit as usize)
            .collect();
        Ok(OwnerReply::Rows(out))
    }
}

impl OwnerQuery for PeopleOwnerQuery {
    fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply> {
        Box::pin(async move { self.run(admitted).await })
    }
}

fn filter_ok(filter: &Filter) -> bool {
    if !FIELDS.contains(&filter.field.as_str()) {
        return false;
    }
    match filter.op {
        Op::Eq => {
            filter.values.len() == 1
                && matches!(filter.values[0], Val::Text(_) | Val::Null)
        }
        Op::In => {
            !filter.values.is_empty()
                && filter.values.len() <= MAX_IN
                && filter
                    .values
                    .iter()
                    .all(|value| matches!(value, Val::Text(_)))
        }
        _ => false,
    }
}

fn filter_matches(filter: &Filter, person: &DirectoryPerson) -> bool {
    let Some(value) = person_val(person, &filter.field) else {
        return false;
    };
    match filter.op {
        Op::Eq => filter.values.first() == Some(&value),
        Op::In => filter.values.iter().any(|candidate| candidate == &value),
        _ => false,
    }
}

fn scope_ok(scope: &HoldingDirectoryScope, admitted: &Admitted) -> bool {
    if !valid_id(&scope.assignment_id)
        || !valid_id(&scope.role)
        || scope.assignment_id != admitted.assignment_id
        || scope.holding_id != admitted.holding_id
        || scope.company_id != admitted.company_id
        || scope.user_id != admitted.user_id
        || !admitted.roles.iter().any(|role| role == &scope.role)
        || scope.binding_id != scope.holding_id
        || scope.scope_holding_id.as_deref() != Some(scope.holding_id.as_str())
        || scope.scope_company_id.as_deref() != Some(scope.company_id.as_str())
    {
        return false;
    }
    match (scope.assignment_scope.as_str(), admitted.assignment_scope) {
        ("holding", WorkScopeKind::Holding) => {
            admitted.org_wide && admitted.assignment_scope_node_id.is_none()
        }
        ("branch", WorkScopeKind::Branch) => {
            !admitted.org_wide
                && admitted.branch_id.is_some()
                && admitted.assignment_scope_node_id == admitted.branch_id
        }
        ("department", WorkScopeKind::Department) => {
            !admitted.org_wide
                && admitted.department_id.is_some()
                && admitted.assignment_scope_node_id == admitted.department_id
        }
        _ => false,
    }
}

fn text(value: &str) -> Val {
    Val::Text(value.to_string())
}

fn nullable(value: &Option<String>) -> Val {
    match value {
        Some(inner) => Val::Text(inner.clone()),
        None => Val::Null,
    }
}

fn person_val(person: &DirectoryPerson, field: &str) -> Option<Val> {
    let value = match field {
        "id" => text(&person.id),
        "personId" => text(&person.person_id),
        "userId" => nullable(&person.user_id),
        "companyId" => text(&person.company_id),
        "branchId" => nullable(&person.branch_id),
        "departmentId" => nullable(&person.department_id),
        "positionId" => nullable(&person.position_id),
        "legalName" => text(&person.legal_name),
        "jobTitle" => text(&person.job_title),
        "workEmail" => nullable(&person.work_email),
        "workPhone" => nullable(&person.work_phone),
        _ => return None,
    };
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_people_payroll_server::public::holding_directory::HoldingDirectoryFacts;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};

    struct Reader {
        active: bool,
        people: Vec<DirectoryPerson>,
        calls: Arc<AtomicUsize>,
    }

    impl HoldingDirectoryRead for Reader {
        fn read<'a>(
            &'a self,
            _scope: &'a HoldingDirectoryScope,
        ) -> erpx_people_payroll_server::public::holding_directory::HoldingDirectoryFuture<
            'a,
            HoldingDirectoryFacts,
        > {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let active = self.active;
            let people = self.people.clone();
            Box::pin(async move {
                Ok(HoldingDirectoryFacts {
                    assignment_active: active,
                    companies: Vec::new(),
                    nodes: Vec::new(),
                    levels: Vec::new(),
                    positions: Vec::new(),
                    people,
                })
            })
        }
    }

    struct Scopes {
        scope: Option<HoldingDirectoryScope>,
    }

    impl PeopleScopePort for Scopes {
        fn scope<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, Option<HoldingDirectoryScope>> {
            let scope = self.scope.clone();
            Box::pin(async move { Ok(scope) })
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut context = Context::from_waker(Waker::noop());
        match std::pin::pin!(future).poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("fixture future must complete immediately"),
        }
    }

    fn scope() -> HoldingDirectoryScope {
        HoldingDirectoryScope {
            holding_id: "h1".into(),
            binding_id: "h1".into(),
            company_id: "c1".into(),
            scope_holding_id: Some("h1".into()),
            scope_company_id: Some("c1".into()),
            assignment_id: "a1".into(),
            user_id: "u1".into(),
            role: "holding_owner".into(),
            assignment_scope: "holding".into(),
        }
    }

    fn person(id: &str, company_id: &str, branch_id: Option<&str>) -> DirectoryPerson {
        DirectoryPerson {
            id: id.into(),
            person_id: format!("person-{id}"),
            user_id: Some(format!("user-{id}")),
            engagement_id: id.into(),
            company_id: company_id.into(),
            branch_id: branch_id.map(ToString::to_string),
            department_id: Some("d1".into()),
            position_id: Some("p1".into()),
            legal_name: format!("Name {id}"),
            job_title: "Tech".into(),
            work_email: Some(format!("{id}@example.test")),
            work_phone: None,
        }
    }

    fn admitted() -> Admitted {
        Admitted {
            target: Target {
                app: "ops".into(),
                module: "people".into(),
                record_type: "person".into(),
            },
            user_id: "u1".into(),
            holding_id: "h1".into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            record_version: 1,
            session_id: "s1".into(),
            roles: vec!["holding_owner".into()],
            identity_version: 1,
            assignment_id: "a1".into(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
            prepared_at: 100,
            fields: FIELDS
                .iter()
                .map(|field| FieldPlan {
                    field: (*field).to_string(),
                    masked: false,
                })
                .collect(),
            filters: Vec::new(),
            sorts: Vec::new(),
            limit: 10,
            offset: 0,
            agg: None,
        }
    }

    fn make_owner(
        active: bool,
        people: Vec<DirectoryPerson>,
        scope: Option<HoldingDirectoryScope>,
    ) -> (PeopleOwnerQuery, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        (
            PeopleOwnerQuery::new(
                Arc::new(Reader {
                    active,
                    people,
                    calls: calls.clone(),
                }),
                Arc::new(Scopes { scope }),
            ),
            calls,
        )
    }

    fn run(
        owner: &PeopleOwnerQuery,
        admitted: &Admitted,
    ) -> Result<Vec<BTreeMap<String, Val>>, BusinessError> {
        match block_on(owner.query(admitted))? {
            OwnerReply::Rows(rows) => Ok(rows),
            OwnerReply::Cells(_) => panic!("expected rows"),
        }
    }

    fn down() -> &'static str {
        "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
    }

    #[test]
    fn query_projects_every_retired_directory_field() {
        let (owner, _) = make_owner(true, vec![person("e1", "c1", None)], Some(scope()));
        let rows = run(&owner, &admitted()).unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.len(), FIELDS.len());
        assert_eq!(row.get("id"), Some(&text("e1")));
        assert_eq!(row.get("personId"), Some(&text("person-e1")));
        assert_eq!(row.get("userId"), Some(&text("user-e1")));
        assert_eq!(row.get("companyId"), Some(&text("c1")));
        assert_eq!(row.get("branchId"), Some(&Val::Null));
        assert_eq!(row.get("departmentId"), Some(&text("d1")));
        assert_eq!(row.get("positionId"), Some(&text("p1")));
        assert_eq!(row.get("legalName"), Some(&text("Name e1")));
        assert_eq!(row.get("jobTitle"), Some(&text("Tech")));
        assert_eq!(row.get("workEmail"), Some(&text("e1@example.test")));
        assert_eq!(row.get("workPhone"), Some(&Val::Null));
    }

    #[test]
    fn query_enforces_scope_and_active_assignment() {
        let people = vec![person("e1", "c1", None)];
        let (inactive, _) = make_owner(false, people.clone(), Some(scope()));
        assert_eq!(
            run(&inactive, &admitted()).unwrap_err().code,
            "HOLDING_DIRECTORY_FORBIDDEN"
        );
        let mut foreign = scope();
        foreign.company_id = "c2".into();
        foreign.scope_company_id = Some("c2".into());
        let (wrong_company, calls) = make_owner(true, people.clone(), Some(foreign));
        assert_eq!(
            run(&wrong_company, &admitted()).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let (missing, _) = make_owner(true, people, None);
        assert_eq!(
            run(&missing, &admitted()).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn query_fails_closed_on_agg_sorts_filters_and_stale_revision() {
        let (owner, calls) = make_owner(true, vec![person("e1", "c1", None)], Some(scope()));
        let mut agg = admitted();
        agg.agg = Some(Agg {
            kind: AggKind::Count,
            field: None,
            group_by: None,
        });
        assert_eq!(run(&owner, &agg).unwrap_err().code, down());
        let mut sorted = admitted();
        sorted.sorts = vec![Sort {
            field: "legalName".into(),
            descending: false,
        }];
        assert_eq!(run(&owner, &sorted).unwrap_err().code, down());
        for (op, values) in [
            (Op::Gt, vec![text("x")]),
            (Op::Eq, vec![Val::Int(1)]),
            (Op::Eq, vec![Val::Bool(true)]),
            (Op::In, vec![Val::Null]),
        ] {
            let mut filtered = admitted();
            filtered.filters = vec![Filter {
                field: "legalName".into(),
                op,
                values,
            }];
            assert_eq!(run(&owner, &filtered).unwrap_err().code, down());
        }
        let mut unknown = admitted();
        unknown.filters = vec![Filter {
            field: "salary".into(),
            op: Op::Eq,
            values: vec![text("x")],
        }];
        assert_eq!(run(&owner, &unknown).unwrap_err().code, down());
        let mut stale = admitted();
        stale.record_version = 0;
        assert_eq!(run(&owner, &stale).unwrap_err().code, down());
        let mut unknown_field = admitted();
        unknown_field.fields = vec![FieldPlan {
            field: "salary".into(),
            masked: false,
        }];
        assert_eq!(run(&owner, &unknown_field).unwrap_err().code, down());
        let mut wrong_target = admitted();
        wrong_target.target.record_type = "visit".into();
        assert_eq!(run(&owner, &wrong_target).unwrap_err().code, down());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn query_scopes_filters_and_paginates_in_memory() {
        let people = vec![
            person("e1", "c1", Some("b1")),
            person("e2", "c2", Some("b1")),
            person("e3", "c1", Some("b2")),
        ];
        let (owner, _) = make_owner(true, people, Some(scope()));
        let mut scoped = admitted();
        scoped.org_wide = false;
        scoped.branch_id = Some("b1".into());
        scoped.assignment_scope = WorkScopeKind::Branch;
        scoped.assignment_scope_node_id = Some("b1".into());
        scoped.fields = vec![FieldPlan {
            field: "id".into(),
            masked: false,
        }];
        let mut branch_scope = scope();
        branch_scope.assignment_scope = "branch".into();
        let (branch_owner, _) = make_owner(
            true,
            vec![
                person("e1", "c1", Some("b1")),
                person("e2", "c2", Some("b1")),
                person("e3", "c1", Some("b2")),
            ],
            Some(branch_scope),
        );
        let rows = run(&branch_owner, &scoped).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("id"), Some(&text("e1")));
        let mut filtered = admitted();
        filtered.fields = vec![FieldPlan {
            field: "id".into(),
            masked: false,
        }];
        filtered.filters = vec![Filter {
            field: "branchId".into(),
            op: Op::In,
            values: vec![text("b1"), text("b2")],
        }];
        filtered.offset = 1;
        filtered.limit = 1;
        let rows = run(&owner, &filtered).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("id"), Some(&text("e3")));
    }

    #[test]
    fn query_denies_wrong_assignment_and_scope_before_reader() {
        let people = vec![person("e1", "c1", Some("b1"))];
        let mut foreign_assignment = scope();
        foreign_assignment.assignment_id = "a2".into();
        let (owner, calls) = make_owner(true, people.clone(), Some(foreign_assignment));
        assert_eq!(
            run(&owner, &admitted()).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut department_scope = scope();
        department_scope.assignment_scope = "department".into();
        let (owner, calls) = make_owner(true, people.clone(), Some(department_scope));
        assert_eq!(
            run(&owner, &admitted()).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let (owner, calls) = make_owner(true, people.clone(), Some(scope()));
        let mut blank_assignment = admitted();
        blank_assignment.assignment_id = String::new();
        assert_eq!(
            run(&owner, &blank_assignment).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut stale_assignment = admitted();
        stale_assignment.assignment_version = -1;
        assert_eq!(
            run(&owner, &stale_assignment).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut narrow_holding = admitted();
        narrow_holding.org_wide = false;
        assert_eq!(
            run(&owner, &narrow_holding).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wrong_node = admitted();
        wrong_node.org_wide = false;
        wrong_node.branch_id = Some("b2".into());
        wrong_node.assignment_scope = WorkScopeKind::Branch;
        wrong_node.assignment_scope_node_id = Some("b1".into());
        assert_eq!(
            run(&owner, &wrong_node).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn query_denies_incoherent_assignment_before_reader() {
        let (owner, calls) = make_owner(true, vec![person("e1", "c1", Some("b1"))], Some(scope()));
        let denied = |candidate: &Admitted| {
            assert_eq!(
                run(&owner, candidate).unwrap_err().code,
                "WORKSPACE_QUERY_RECORD_DENIED"
            );
        };
        let mut holding_node = admitted();
        holding_node.assignment_scope_node_id = Some("b1".into());
        denied(&holding_node);
        let mut holding_branch = admitted();
        holding_branch.branch_id = Some("b1".into());
        denied(&holding_branch);
        let mut holding_department = admitted();
        holding_department.department_id = Some("d1".into());
        denied(&holding_department);
        let mut branch_wide = admitted();
        branch_wide.branch_id = Some("b1".into());
        branch_wide.assignment_scope = WorkScopeKind::Branch;
        branch_wide.assignment_scope_node_id = Some("b1".into());
        denied(&branch_wide);
        let mut branch_invalid = admitted();
        branch_invalid.org_wide = false;
        branch_invalid.branch_id = Some("b 1".into());
        branch_invalid.assignment_scope = WorkScopeKind::Branch;
        branch_invalid.assignment_scope_node_id = Some("b 1".into());
        denied(&branch_invalid);
        let mut department_invalid = admitted();
        department_invalid.org_wide = false;
        department_invalid.department_id = Some(String::new());
        department_invalid.assignment_scope = WorkScopeKind::Department;
        department_invalid.assignment_scope_node_id = Some(String::new());
        denied(&department_invalid);
        let mut department_mismatch = admitted();
        department_mismatch.org_wide = false;
        department_mismatch.department_id = Some("d1".into());
        department_mismatch.assignment_scope = WorkScopeKind::Department;
        department_mismatch.assignment_scope_node_id = Some("d2".into());
        denied(&department_mismatch);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn masked_oversized_personal_text_passes_unmasked_fails_closed() {
        let mut oversized = person("e1", "c1", None);
        oversized.legal_name = "x".repeat(MAX_TEXT_LEN + 1);
        let (owner, _) = make_owner(true, vec![oversized], Some(scope()));
        let mut masked = admitted();
        masked.fields = vec![FieldPlan {
            field: "legalName".into(),
            masked: true,
        }];
        let rows = run(&owner, &masked).unwrap();
        assert_eq!(
            rows[0].get("legalName"),
            Some(&Val::Text("x".repeat(MAX_TEXT_LEN + 1)))
        );
        let mut unmasked = admitted();
        unmasked.fields = vec![FieldPlan {
            field: "legalName".into(),
            masked: false,
        }];
        assert_eq!(run(&owner, &unmasked).unwrap_err().code, down());
    }

    #[test]
    fn concrete_scope_denies_ambiguous_or_invalid_roles_before_reader() {
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = PeopleOwnerQuery::new(
            Arc::new(Reader {
                active: true,
                people: vec![person("e1", "c1", None)],
                calls: calls.clone(),
            }),
            Arc::new(AdmittedPeopleScope),
        );
        let denied = |candidate: &Admitted| {
            assert_eq!(
                run(&owner, candidate).unwrap_err().code,
                "WORKSPACE_QUERY_RECORD_DENIED"
            );
        };
        let mut multi_role = admitted();
        multi_role.roles = vec!["holding_owner".into(), "payroll".into()];
        denied(&multi_role);
        let mut no_role = admitted();
        no_role.roles = Vec::new();
        denied(&no_role);
        let mut invalid_company = admitted();
        invalid_company.company_id = "c 1".into();
        denied(&invalid_company);
        let mut wrong_target = admitted();
        wrong_target.target.record_type = "visit".into();
        assert_eq!(run(&owner, &wrong_target).unwrap_err().code, down());
        assert!(
            block_on(AdmittedPeopleScope.scope(&wrong_target))
                .unwrap()
                .is_none()
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(PeopleOwnerQuery::target(), admitted().target);
        let positive = admitted();
        let derived = block_on(AdmittedPeopleScope.scope(&positive))
            .unwrap()
            .unwrap();
        assert_eq!(derived, scope());
        assert!(scope_ok(&derived, &positive));
        let rows = run(&owner, &positive).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
