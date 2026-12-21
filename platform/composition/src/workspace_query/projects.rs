use super::*;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::CompanyId;
use erpx_projects_server::public::project_read::{
    MilestoneRow, PgProjectRead, ProjectReadFuture, ProjectReadRepository, ProjectReadScope,
    ProjectRow, read_visible_projects,
};

pub const RECORDS_READ_PERMISSION: &str = "records.read";
pub const RECORDS_WRITE_PERMISSION: &str = "records.write";
pub const PROJECTS_MODULE: &str = "projects";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectsAuthority {
    pub user_id: String,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub org_wide: bool,
    pub assignment_id: String,
    pub assignment_version: i64,
    pub assignment_scope: WorkScopeKind,
    pub assignment_scope_node_id: Option<String>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub can_write_records: bool,
    pub expires_at: i64,
    pub identity_version: i64,
}

pub trait ProjectsAuthorityPort: Send + Sync {
    fn authority<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, ProjectsAuthority>;
}

pub struct PgProjectsAuthority {
    authority: ProjectsAuthority,
}

fn authority_from_trusted(
    trusted: TrustedActor,
    modules: Vec<String>,
) -> Result<ProjectsAuthority, BusinessError> {
    if !trusted.permissions.contains(RECORDS_READ_PERMISSION)
        || !modules.iter().any(|module| module == PROJECTS_MODULE)
    {
        return Err(record_denied());
    }
    let can_write_records = trusted.permissions.contains(RECORDS_WRITE_PERMISSION);
    Ok(ProjectsAuthority {
        user_id: trusted.user_id,
        holding_id: trusted.holding_id,
        company_id: trusted.company_id,
        branch_id: trusted.branch_id,
        department_id: trusted.department_id,
        org_wide: trusted.org_wide,
        assignment_id: trusted.assignment_id,
        assignment_version: trusted.assignment_version,
        assignment_scope: trusted.assignment_scope,
        assignment_scope_node_id: trusted.assignment_scope_node_id,
        permissions: trusted.permissions.into_iter().collect(),
        modules,
        can_write_records,
        expires_at: trusted.expires_at,
        identity_version: trusted.identity_version,
    })
}

impl PgProjectsAuthority {
    pub fn from_context(current: &AuthorizedWorkContext) -> Result<Self, BusinessError> {
        let trusted = TrustedActor::from_context(current)?;
        Ok(Self {
            authority: authority_from_trusted(trusted, current.modules().to_vec())?,
        })
    }
}

impl ProjectsAuthorityPort for PgProjectsAuthority {
    fn authority<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, ProjectsAuthority> {
        let authority = self.authority.clone();
        Box::pin(async move { Ok(authority) })
    }
}

pub struct ProjectsOwnerQuery {
    repository: Arc<dyn ProjectReadRepository>,
    authority: Arc<dyn ProjectsAuthorityPort>,
}

const FIELDS: &[&str] = &[
    "id",
    "company_id",
    "branch_id",
    "department_id",
    "title",
    "description",
    "owner_user_id",
    "lifecycle_status",
    "version",
    "updated_at",
    "is_owner",
    "can_write",
];

struct RepoRef<'a>(&'a dyn ProjectReadRepository);

impl ProjectReadRepository for RepoRef<'_> {
    fn visible_project<'a>(
        &'a self,
        scope: &'a ProjectReadScope,
    ) -> ProjectReadFuture<'a, Option<ProjectRow>> {
        self.0.visible_project(scope)
    }

    fn visible_projects<'a>(
        &'a self,
        company: &'a CompanyId,
        user_id: &'a str,
    ) -> ProjectReadFuture<'a, Vec<ProjectRow>> {
        self.0.visible_projects(company, user_id)
    }

    fn milestones<'a>(
        &'a self,
        company: &'a CompanyId,
        project_id: &'a str,
    ) -> ProjectReadFuture<'a, Vec<MilestoneRow>> {
        self.0.milestones(company, project_id)
    }
}

fn text(value: &Option<String>) -> Val {
    value.clone().map_or(Val::Null, Val::Text)
}

fn project_val(row: &ProjectRow, field: &str) -> Result<Val, BusinessError> {
    Ok(match field {
        "id" => Val::Text(row.id.clone()),
        "company_id" => Val::Text(row.company_id.clone()),
        "branch_id" => text(&row.branch_id),
        "department_id" => text(&row.department_id),
        "title" => Val::Text(row.title.clone()),
        "description" => Val::Text(row.description.clone()),
        "owner_user_id" => Val::Text(row.owner_user_id.clone()),
        "lifecycle_status" => Val::Text(row.lifecycle_status.clone()),
        "version" => Val::Int(row.version),
        "updated_at" => Val::Int(row.updated_at),
        "is_owner" => Val::Bool(row.is_owner),
        "can_write" => Val::Bool(row.can_write),
        _ => return Err(field_denied()),
    })
}

fn row_in_scope(row: &ProjectRow, admitted: &Admitted) -> bool {
    match admitted.assignment_scope {
        WorkScopeKind::Holding => true,
        WorkScopeKind::Branch => {
            row.branch_id.is_some() && row.branch_id == admitted.branch_id
        }
        WorkScopeKind::Department => {
            row.department_id.is_some() && row.department_id == admitted.department_id
        }
    }
}

impl ProjectsOwnerQuery {
    pub fn new(
        repository: Arc<dyn ProjectReadRepository>,
        authority: Arc<dyn ProjectsAuthorityPort>,
    ) -> Self {
        Self {
            repository,
            authority,
        }
    }

    pub fn for_pool(pool: DatabasePool, authority: Arc<dyn ProjectsAuthorityPort>) -> Self {
        Self::new(Arc::new(PgProjectRead::new(pool)), authority)
    }

    pub fn scoped(
        pool: DatabasePool,
        current: &AuthorizedWorkContext,
    ) -> Result<Self, BusinessError> {
        let authority = PgProjectsAuthority::from_context(current)?;
        Ok(Self::for_pool(pool, Arc::new(authority)))
    }

    pub fn scoped_registration(
        pool: DatabasePool,
        current: &AuthorizedWorkContext,
    ) -> Result<(Target, Self), BusinessError> {
        Ok((Self::target(), Self::scoped(pool, current)?))
    }

    pub fn registered(
        pool: DatabasePool,
        current: &AuthorizedWorkContext,
    ) -> Result<(Target, Arc<dyn OwnerQuery>), BusinessError> {
        let (target, owner) = Self::scoped_registration(pool, current)?;
        Ok((target, Arc::new(owner)))
    }

    pub fn target() -> Target {
        Target {
            app: "projects".to_owned(),
            module: "projects".to_owned(),
            record_type: "project".to_owned(),
        }
    }
}

impl OwnerQuery for ProjectsOwnerQuery {
    fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply> {
        Box::pin(async move {
            let projected: BTreeSet<&str> = admitted
                .fields
                .iter()
                .map(|plan| plan.field.as_str())
                .collect();
            if admitted.target != Self::target()
                || admitted.record_version < 1
                || admitted.identity_version < 0
                || admitted.prepared_at <= 0
                || admitted.limit == 0
                || admitted.limit > MAX_LIMIT
                || admitted.offset > MAX_OFFSET
                || admitted.fields.is_empty()
                || admitted.fields.len() > MAX_FIELDS
                || projected.len() != admitted.fields.len()
                || admitted.fields.iter().any(|plan| !valid_field(&plan.field))
                || !valid_id(&admitted.user_id)
                || !valid_id(&admitted.holding_id)
                || !valid_id(&admitted.company_id)
                || !valid_id(&admitted.session_id)
                || admitted
                    .branch_id
                    .as_deref()
                    .is_some_and(|value| !valid_id(value))
                || admitted
                    .department_id
                    .as_deref()
                    .is_some_and(|value| !valid_id(value))
                || admitted.roles.len() > MAX_ROLES
                || admitted.roles.iter().any(|role| !valid_id(role))
            {
                return Err(invalid());
            }
            super::assignment::validate_assignment(admitted)?;
            if admitted.agg.is_some() {
                return Err(agg_denied());
            }
            if !admitted.filters.is_empty() || !admitted.sorts.is_empty() {
                return Err(invalid());
            }
            if admitted
                .fields
                .iter()
                .any(|plan| !FIELDS.contains(&plan.field.as_str()))
            {
                return Err(field_denied());
            }
            let authority = self.authority.authority(admitted).await?;
            if authority.user_id != admitted.user_id
                || authority.holding_id != admitted.holding_id
                || authority.company_id != admitted.company_id
                || authority.branch_id != admitted.branch_id
                || authority.department_id != admitted.department_id
                || authority.org_wide != admitted.org_wide
                || authority.assignment_id != admitted.assignment_id
                || authority.assignment_version != admitted.assignment_version
                || authority.assignment_scope != admitted.assignment_scope
                || authority.assignment_scope_node_id != admitted.assignment_scope_node_id
                || authority.identity_version != admitted.identity_version
                || !authority
                    .permissions
                    .iter()
                    .any(|permission| permission == RECORDS_READ_PERMISSION)
                || !authority
                    .modules
                    .iter()
                    .any(|module| module == PROJECTS_MODULE)
                || authority.can_write_records
                    != authority
                        .permissions
                        .iter()
                        .any(|permission| permission == RECORDS_WRITE_PERMISSION)
            {
                return Err(record_denied());
            }
            if authority.expires_at <= admitted.prepared_at {
                return Err(expired());
            }
            let rows = read_visible_projects(
                &authority.company_id,
                &authority.user_id,
                authority.can_write_records,
                &RepoRef(&*self.repository),
            )
            .await?;
            if rows
                .iter()
                .any(|row| row.company_id != admitted.company_id)
            {
                return Err(record_denied());
            }
            let visible: Vec<&ProjectRow> = rows
                .iter()
                .filter(|row| row_in_scope(row, admitted))
                .collect();
            let mut out = Vec::new();
            for row in visible
                .iter()
                .skip(admitted.offset as usize)
                .take(admitted.limit as usize)
            {
                let mut values = BTreeMap::new();
                for plan in &admitted.fields {
                    let value = project_val(row, &plan.field)?;
                    if !plan.masked && !value.valid() {
                        return Err(owner_down());
                    }
                    values.insert(plan.field.clone(), value);
                }
                out.push(values);
            }
            Ok(OwnerReply::Rows(out))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut context = Context::from_waker(Waker::noop());
        match std::pin::pin!(future).poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("fixture future must complete immediately"),
        }
    }

    fn authority() -> ProjectsAuthority {
        ProjectsAuthority {
            user_id: "user-1".to_owned(),
            holding_id: "holding-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            assignment_id: "assignment-1".to_owned(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
            permissions: vec![
                RECORDS_READ_PERMISSION.to_owned(),
                RECORDS_WRITE_PERMISSION.to_owned(),
            ],
            modules: vec![PROJECTS_MODULE.to_owned()],
            can_write_records: true,
            expires_at: 1000,
            identity_version: 1,
        }
    }

    fn project(id: &str, owner: &str, title: &str, updated_at: i64) -> ProjectRow {
        ProjectRow {
            id: id.to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            title: title.to_owned(),
            description: String::new(),
            owner_user_id: owner.to_owned(),
            lifecycle_status: "active".to_owned(),
            version: 1,
            updated_at,
            is_owner: false,
            can_write: false,
        }
    }

    fn admitted(fields: Vec<(&str, bool)>) -> Admitted {
        Admitted {
            target: ProjectsOwnerQuery::target(),
            user_id: "user-1".to_owned(),
            holding_id: "holding-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            record_version: 1,
            session_id: "session-1".to_owned(),
            roles: vec!["role-1".to_owned()],
            identity_version: 1,
            assignment_id: "assignment-1".to_owned(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
            prepared_at: 100,
            fields: fields
                .into_iter()
                .map(|(field, masked)| FieldPlan {
                    field: field.to_owned(),
                    masked,
                })
                .collect(),
            filters: Vec::new(),
            sorts: Vec::new(),
            limit: 10,
            offset: 0,
            agg: None,
        }
    }

    struct FakeRepository {
        rows: Vec<ProjectRow>,
        calls: Arc<AtomicUsize>,
    }

    impl ProjectReadRepository for FakeRepository {
        fn visible_project<'a>(
            &'a self,
            _scope: &'a ProjectReadScope,
        ) -> ProjectReadFuture<'a, Option<ProjectRow>> {
            Box::pin(async move { Ok(None) })
        }

        fn visible_projects<'a>(
            &'a self,
            _company: &'a CompanyId,
            _user_id: &'a str,
        ) -> ProjectReadFuture<'a, Vec<ProjectRow>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let rows = self.rows.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn milestones<'a>(
            &'a self,
            _company: &'a CompanyId,
            _project_id: &'a str,
        ) -> ProjectReadFuture<'a, Vec<MilestoneRow>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    struct FakeAuthority {
        authority: ProjectsAuthority,
        denied: bool,
    }

    impl ProjectsAuthorityPort for FakeAuthority {
        fn authority<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, ProjectsAuthority> {
            let authority = self.authority.clone();
            let denied = self.denied;
            Box::pin(async move {
                if denied {
                    return Err(BusinessError::invalid(
                        "PACKAGE_REQUIRED",
                        "This Project work requires its purchased capability.",
                    ));
                }
                Ok(authority)
            })
        }
    }

    fn owner(
        rows: Vec<ProjectRow>,
        authority: ProjectsAuthority,
    ) -> (ProjectsOwnerQuery, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let repository = Arc::new(FakeRepository {
            rows,
            calls: calls.clone(),
        });
        (
            ProjectsOwnerQuery::new(
                repository,
                Arc::new(FakeAuthority {
                    authority,
                    denied: false,
                }),
            ),
            calls,
        )
    }

    fn code(error: BusinessError) -> &'static str {
        error.code
    }

    #[test]
    fn projects_fields_slice_and_write_proof() {
        let (owner, calls) = owner(
            vec![
                project("project-1", "user-1", "Alpha", 10),
                project("project-2", "user-2", "Beta", 20),
                project("project-3", "user-1", "Gamma", 30),
            ],
            authority(),
        );
        let mut sliced = admitted(vec![
            ("id", false),
            ("title", false),
            ("branch_id", false),
            ("version", false),
            ("updated_at", false),
            ("is_owner", false),
            ("can_write", false),
        ]);
        sliced.limit = 1;
        sliced.offset = 1;
        let OwnerReply::Rows(rows) = block_on(owner.query(&sliced)).unwrap() else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("project-2".to_owned()));
        assert_eq!(rows[0]["title"], Val::Text("Beta".to_owned()));
        assert_eq!(rows[0]["branch_id"], Val::Null);
        assert_eq!(rows[0]["version"], Val::Int(1));
        assert_eq!(rows[0]["updated_at"], Val::Int(20));
        assert_eq!(rows[0]["is_owner"], Val::Bool(false));
        assert_eq!(rows[0]["can_write"], Val::Bool(false));
        let mut admitted =
            admitted(vec![("id", false), ("is_owner", false), ("can_write", false)]);
        admitted.limit = 1;
        let OwnerReply::Rows(rows) = block_on(owner.query(&admitted)).unwrap() else {
            panic!("rows expected");
        };
        assert_eq!(rows[0]["id"], Val::Text("project-1".to_owned()));
        assert_eq!(rows[0]["is_owner"], Val::Bool(true));
        assert_eq!(rows[0]["can_write"], Val::Bool(true));
    }

    #[test]
    fn read_only_authority_never_grants_can_write() {
        let mut read_only = authority();
        read_only.permissions = vec!["records.read".to_owned()];
        read_only.can_write_records = false;
        let (owner, _) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            read_only,
        );
        let admitted = admitted(vec![("is_owner", false), ("can_write", false)]);
        let OwnerReply::Rows(rows) = block_on(owner.query(&admitted)).unwrap() else {
            panic!("rows expected");
        };
        assert_eq!(rows[0]["is_owner"], Val::Bool(true));
        assert_eq!(rows[0]["can_write"], Val::Bool(false));
    }

    #[test]
    fn untrusted_authority_facts_fail_before_repository() {
        let mut wrong_company = authority();
        wrong_company.company_id = "company-2".to_owned();
        let (owner1, calls1) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            wrong_company,
        );
        let error = block_on(owner1.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let mut no_read = authority();
        no_read.permissions = vec!["records.write".to_owned()];
        let (owner2, calls2) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            no_read,
        );
        let error = block_on(owner2.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let mut wrong_module = authority();
        wrong_module.modules = vec!["other".to_owned()];
        let (owner3, calls3) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            wrong_module,
        );
        let error = block_on(owner3.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let mut mismatched_write = authority();
        mismatched_write.permissions = vec!["records.read".to_owned()];
        let (owner, final_calls) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            mismatched_write,
        );
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls1.load(Ordering::SeqCst), 0);
        assert_eq!(calls2.load(Ordering::SeqCst), 0);
        assert_eq!(calls3.load(Ordering::SeqCst), 0);
        assert_eq!(final_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn wrong_assignment_or_scope_denied_before_repository() {
        let mut wrong_id = authority();
        wrong_id.assignment_id = "assignment-2".to_owned();
        let (owner1, calls1) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            wrong_id,
        );
        let error = block_on(owner1.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls1.load(Ordering::SeqCst), 0);
        let mut wrong_version = authority();
        wrong_version.assignment_version = 2;
        let (owner2, calls2) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            wrong_version,
        );
        let error = block_on(owner2.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls2.load(Ordering::SeqCst), 0);
        let mut wrong_scope = authority();
        wrong_scope.assignment_scope = WorkScopeKind::Department;
        let (owner3, calls3) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            wrong_scope,
        );
        let error = block_on(owner3.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls3.load(Ordering::SeqCst), 0);
        let mut wrong_branch = authority();
        wrong_branch.branch_id = Some("branch-9".to_owned());
        let (owner4, calls4) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            wrong_branch,
        );
        let error = block_on(owner4.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls4.load(Ordering::SeqCst), 0);
        let (owner5, calls5) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            authority(),
        );
        let mut incoherent = admitted(vec![("id", false)]);
        incoherent.assignment_scope = WorkScopeKind::Branch;
        incoherent.assignment_scope_node_id = Some("branch-1".to_owned());
        let error = block_on(owner5.query(&incoherent)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let mut narrowed = admitted(vec![("id", false)]);
        narrowed.org_wide = false;
        let error = block_on(owner5.query(&narrowed)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let mut blank = admitted(vec![("id", false)]);
        blank.assignment_id = String::new();
        let error = block_on(owner5.query(&blank)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls5.load(Ordering::SeqCst), 0);
        let mut branch_authority = authority();
        branch_authority.branch_id = Some("branch-1".to_owned());
        branch_authority.org_wide = false;
        branch_authority.assignment_scope = WorkScopeKind::Branch;
        branch_authority.assignment_scope_node_id = Some("branch-1".to_owned());
        let mut own = project("project-1", "user-1", "Alpha", 10);
        own.branch_id = Some("branch-1".to_owned());
        let mut foreign = project("project-2", "user-1", "Beta", 20);
        foreign.branch_id = Some("branch-2".to_owned());
        let (owner, _) = owner(
            vec![own, foreign, project("project-3", "user-1", "Gamma", 30)],
            branch_authority,
        );
        let mut branched = admitted(vec![("id", false)]);
        branched.branch_id = Some("branch-1".to_owned());
        branched.org_wide = false;
        branched.assignment_scope = WorkScopeKind::Branch;
        branched.assignment_scope_node_id = Some("branch-1".to_owned());
        let OwnerReply::Rows(rows) = block_on(owner.query(&branched)).unwrap() else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("project-1".to_owned()));
    }

    #[test]
    fn incoherent_assignment_shape_denied_before_repository() {
        let mut holding_authority = authority();
        holding_authority.assignment_scope_node_id = Some("branch-1".to_owned());
        let (owner, calls) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            holding_authority,
        );
        let mut holding_node = admitted(vec![("id", false)]);
        holding_node.assignment_scope_node_id = Some("branch-1".to_owned());
        assert_eq!(
            code(block_on(owner.query(&holding_node)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut stale_version = admitted(vec![("id", false)]);
        stale_version.assignment_version = -1;
        assert_eq!(
            code(block_on(owner.query(&stale_version)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut branch_wide = admitted(vec![("id", false)]);
        branch_wide.branch_id = Some("branch-1".to_owned());
        branch_wide.assignment_scope = WorkScopeKind::Branch;
        branch_wide.assignment_scope_node_id = Some("branch-1".to_owned());
        assert_eq!(
            code(block_on(owner.query(&branch_wide)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut department_mismatch = admitted(vec![("id", false)]);
        department_mismatch.org_wide = false;
        department_mismatch.department_id = Some("department-1".to_owned());
        department_mismatch.assignment_scope = WorkScopeKind::Department;
        department_mismatch.assignment_scope_node_id = Some("department-2".to_owned());
        assert_eq!(
            code(block_on(owner.query(&department_mismatch)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn stale_identity_or_expired_authority_denied_before_repository() {
        let mut stale = authority();
        stale.identity_version = 2;
        let (stale_owner, calls) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            stale,
        );
        let error = block_on(stale_owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut expired_authority = authority();
        expired_authority.expires_at = 100;
        let (owner, calls) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            expired_authority,
        );
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_CONTEXT_EXPIRED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn denied_authority_port_fails_before_repository() {
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = ProjectsOwnerQuery::new(
            Arc::new(FakeRepository {
                rows: vec![project("project-1", "user-1", "Alpha", 10)],
                calls: calls.clone(),
            }),
            Arc::new(FakeAuthority {
                authority: authority(),
                denied: true,
            }),
        );
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "PACKAGE_REQUIRED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn foreign_company_row_fails_closed() {
        let mut foreign = project("project-1", "user-1", "Alpha", 10);
        foreign.company_id = "company-2".to_owned();
        let (owner, _) = owner(vec![foreign], authority());
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "PROJECT_READ_SOURCE_INVALID");
    }

    #[test]
    fn unsupported_field_filter_sort_agg_and_stale_revision_fail_closed() {
        let (owner, calls) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            authority(),
        );
        let error = block_on(owner.query(&admitted(vec![("secret", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_FIELD_DENIED");
        let mut filtered = admitted(vec![("id", false)]);
        filtered.filters = vec![Filter {
            field: "id".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("project-1".to_owned())],
        }];
        assert_eq!(
            code(block_on(owner.query(&filtered)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut sorted = admitted(vec![("id", false)]);
        sorted.sorts = vec![Sort {
            field: "id".to_owned(),
            descending: false,
        }];
        assert_eq!(
            code(block_on(owner.query(&sorted)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut aggregated = admitted(vec![("id", false)]);
        aggregated.agg = Some(Agg {
            kind: AggKind::Count,
            field: None,
            group_by: None,
        });
        assert_eq!(
            code(block_on(owner.query(&aggregated)).unwrap_err()),
            "WORKSPACE_QUERY_AGGREGATE_DENIED"
        );
        let mut stale = admitted(vec![("id", false)]);
        stale.record_version = 0;
        assert_eq!(
            code(block_on(owner.query(&stale)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut wrong_target = admitted(vec![("id", false)]);
        wrong_target.target.record_type = "other".to_owned();
        assert_eq!(
            code(block_on(owner.query(&wrong_target)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn branch_scoped_member_sees_project_without_owner_proof() {
        let mut branch_authority = authority();
        branch_authority.branch_id = Some("branch-1".to_owned());
        branch_authority.org_wide = false;
        branch_authority.assignment_scope = WorkScopeKind::Branch;
        branch_authority.assignment_scope_node_id = Some("branch-1".to_owned());
        let mut own = project("project-1", "user-1", "Alpha", 10);
        own.branch_id = Some("branch-1".to_owned());
        let mut member = project("project-2", "user-2", "Beta", 20);
        member.branch_id = Some("branch-1".to_owned());
        let mut foreign_member = project("project-3", "user-2", "Gamma", 30);
        foreign_member.branch_id = Some("branch-2".to_owned());
        let (owner, _) = owner(vec![own, member, foreign_member], branch_authority);
        let mut branched = admitted(vec![
            ("id", false),
            ("is_owner", false),
            ("can_write", false),
        ]);
        branched.branch_id = Some("branch-1".to_owned());
        branched.org_wide = false;
        branched.assignment_scope = WorkScopeKind::Branch;
        branched.assignment_scope_node_id = Some("branch-1".to_owned());
        let OwnerReply::Rows(rows) = block_on(owner.query(&branched)).unwrap() else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["id"], Val::Text("project-1".to_owned()));
        assert_eq!(rows[0]["is_owner"], Val::Bool(true));
        assert_eq!(rows[0]["can_write"], Val::Bool(true));
        assert_eq!(rows[1]["id"], Val::Text("project-2".to_owned()));
        assert_eq!(rows[1]["is_owner"], Val::Bool(false));
        assert_eq!(rows[1]["can_write"], Val::Bool(false));
    }

    fn trusted(permissions: &[&str]) -> TrustedActor {
        TrustedActor {
            user_id: "user-1".to_owned(),
            holding_id: "holding-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            session_id: "session-1".to_owned(),
            roles: BTreeSet::from(["role-1".to_owned()]),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            expires_at: 1000,
            identity_version: 1,
            assignment_id: "assignment-1".to_owned(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
        }
    }

    #[test]
    fn scoped_authority_denies_missing_read_or_module_at_construction() {
        let modules = vec![PROJECTS_MODULE.to_owned()];
        assert_eq!(
            code(
                authority_from_trusted(trusted(&[RECORDS_WRITE_PERMISSION]), modules.clone())
                    .unwrap_err()
            ),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(
            code(
                authority_from_trusted(
                    trusted(&[RECORDS_READ_PERMISSION]),
                    vec!["other".to_owned()],
                )
                .unwrap_err()
            ),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn scoped_authority_derives_write_proof_only_from_write_permission() {
        let read_only = authority_from_trusted(
            trusted(&[RECORDS_READ_PERMISSION]),
            vec![PROJECTS_MODULE.to_owned()],
        )
        .unwrap();
        assert!(!read_only.can_write_records);
        let writer = authority_from_trusted(
            trusted(&[RECORDS_READ_PERMISSION, RECORDS_WRITE_PERMISSION]),
            vec![PROJECTS_MODULE.to_owned()],
        )
        .unwrap();
        assert!(writer.can_write_records);
        assert_eq!(writer.user_id, "user-1");
        assert_eq!(writer.company_id, "company-1");
        assert_eq!(writer.identity_version, 1);
    }

    #[test]
    fn stale_scoped_owner_never_touches_repository() {
        let mut stale = authority();
        stale.identity_version = 2;
        let (owner, calls) = owner(
            vec![project("project-1", "user-1", "Alpha", 10)],
            stale,
        );
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}
