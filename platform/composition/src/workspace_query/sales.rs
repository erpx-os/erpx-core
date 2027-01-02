use super::*;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_shared_server::public::TimestampMillis;
use erpx_sales_server::public::sales_documents::{
    PgSalesDocumentRead, SalesDocumentKind, SalesDocumentReadActor, SalesDocumentRow,
    normalize_status, sales_documents,
};

pub trait SalesActorPort: Send + Sync {
    fn actor<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, SalesDocumentReadActor>;
}

pub struct SalesWorkContextActorPort {
    snapshot: SalesDocumentReadActor,
    trusted: TrustedActor,
}

impl SalesWorkContextActorPort {
    pub fn from_context(current: &AuthorizedWorkContext) -> Result<Self, BusinessError> {
        Ok(Self {
            snapshot: sales_actor_from_context(current)?,
            trusted: TrustedActor::from_context(current)?,
        })
    }
}

impl SalesActorPort for SalesWorkContextActorPort {
    fn actor<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, SalesDocumentReadActor> {
        let trusted = &self.trusted;
        if admitted.user_id != trusted.user_id
            || admitted.holding_id != trusted.holding_id
            || admitted.company_id != trusted.company_id
            || admitted.branch_id != trusted.branch_id
            || admitted.department_id != trusted.department_id
            || admitted.org_wide != trusted.org_wide
            || admitted.session_id != trusted.session_id
            || admitted.identity_version != trusted.identity_version
            || admitted.assignment_id != trusted.assignment_id
            || admitted.assignment_version != trusted.assignment_version
            || admitted.assignment_scope != trusted.assignment_scope
            || admitted.assignment_scope_node_id != trusted.assignment_scope_node_id
            || admitted.roles.len() != trusted.roles.len()
            || admitted
                .roles
                .iter()
                .any(|role| !trusted.roles.contains(role))
        {
            return Box::pin(async move { Err(record_denied()) });
        }
        let actor = self.snapshot.clone();
        Box::pin(async move { Ok(actor) })
    }
}

pub fn sales_actor_from_context(
    current: &AuthorizedWorkContext,
) -> Result<SalesDocumentReadActor, BusinessError> {
    let trusted = TrustedActor::from_context(current)?;
    let workspace = current.selection().workspace();
    Ok(SalesDocumentReadActor {
        user_id: trusted.user_id,
        company_id: workspace.company_id.clone(),
        branch_id: if trusted.org_wide {
            None
        } else {
            workspace.branch_id.clone()
        },
        department_id: if trusted.org_wide {
            None
        } else {
            workspace.department_id.clone()
        },
        permissions: trusted.permissions.into_iter().collect(),
        modules: current.modules().to_vec(),
        expires_at: trusted.expires_at,
    })
}

pub trait SalesPagePort: Send + Sync {
    fn page<'a>(
        &'a self,
        actor: &'a SalesDocumentReadActor,
        kind: SalesDocumentKind,
        status: Option<String>,
        limit: u32,
        now: TimestampMillis,
    ) -> Fut<'a, Vec<SalesDocumentRow>>;
}

struct PgSalesPages {
    pool: DatabasePool,
}

impl SalesPagePort for PgSalesPages {
    fn page<'a>(
        &'a self,
        actor: &'a SalesDocumentReadActor,
        kind: SalesDocumentKind,
        status: Option<String>,
        limit: u32,
        now: TimestampMillis,
    ) -> Fut<'a, Vec<SalesDocumentRow>> {
        let pool = self.pool.clone();
        let actor = actor.clone();
        let now_value = now.get();
        let limit = limit as usize;
        Box::pin(async move {
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let actor = actor.clone();
                        let status = status.clone();
                        Box::pin(async move {
                            let mut repository = PgSalesDocumentRead::new(&mut *connection);
                            let mut rows = Vec::new();
                            let mut cursor: Option<String> = None;
                            while rows.len() < limit {
                                let page = sales_documents(
                                    &actor,
                                    &mut repository,
                                    kind,
                                    "",
                                    status.as_deref(),
                                    cursor.as_deref(),
                                    TimestampMillis::new(now_value),
                                )
                                .await
                                .map_err(|error| match error {
                                    PgTransactionError::Business(error) => error,
                                    PgTransactionError::Persistence(_) => owner_down(),
                                })?;
                                let done = !page.has_more;
                                let next = page.next_cursor;
                                rows.extend(page.items);
                                if done {
                                    break;
                                }
                                cursor = Some(next.ok_or_else(owner_down)?);
                            }
                            rows.truncate(limit);
                            Ok(rows)
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => owner_down(),
                })
        })
    }
}

pub struct SalesOwnerQuery {
    pages: Arc<dyn SalesPagePort>,
    authority: Arc<dyn SalesActorPort>,
    kind: SalesDocumentKind,
}

const FIELDS: &[&str] = &[
    "id",
    "company_id",
    "branch_id",
    "department_id",
    "kind",
    "number",
    "party_id",
    "party_name",
    "state",
    "order_date",
    "due_date",
    "currency",
    "subtotal_minor",
    "tax_minor",
    "total_minor",
    "version",
    "created_at",
];

fn text(value: &Option<String>) -> Val {
    value.clone().map_or(Val::Null, Val::Text)
}

fn row_val(row: &SalesDocumentRow, field: &str) -> Result<Val, BusinessError> {
    Ok(match field {
        "id" => Val::Text(row.id.clone()),
        "company_id" => Val::Text(row.company_id.clone()),
        "branch_id" => text(&row.branch_id),
        "department_id" => text(&row.department_id),
        "kind" => Val::Text(row.kind.clone()),
        "number" => Val::Text(row.number.clone()),
        "party_id" => Val::Text(row.party_id.clone()),
        "party_name" => Val::Text(row.party_name.clone()),
        "state" => Val::Text(row.state.clone()),
        "order_date" => Val::Text(row.order_date.clone()),
        "due_date" => Val::Text(row.due_date.clone()),
        "currency" => Val::Text(row.currency.clone()),
        "subtotal_minor" => Val::Int(row.subtotal_minor),
        "tax_minor" => Val::Int(row.tax_minor),
        "total_minor" => Val::Int(row.total_minor),
        "version" => Val::Int(row.version),
        "created_at" => Val::Int(row.created_at),
        _ => return Err(field_denied()),
    })
}

fn status_filter(admitted: &Admitted) -> Result<Option<String>, BusinessError> {
    match admitted.filters.as_slice() {
        [] => Ok(None),
        [filter] if filter.field == "state" && filter.op == Op::Eq => {
            let [Val::Text(value)] = filter.values.as_slice() else {
                return Err(invalid());
            };
            if value.is_empty() {
                return Err(BusinessError::invalid(
                    "SALES_DOCUMENT_STATUS_INVALID",
                    "Choose an available sales document status.",
                ));
            }
            normalize_status(Some(value.as_str()))
        }
        _ => Err(invalid()),
    }
}

fn check_actor(actor: &SalesDocumentReadActor, admitted: &Admitted) -> Result<(), BusinessError> {
    if actor.user_id != admitted.user_id
        || actor.company_id.as_str() != admitted.company_id
    {
        return Err(record_denied());
    }
    let branch = actor.branch_id.as_ref().map(|value| value.as_str());
    let department = actor.department_id.as_ref().map(|value| value.as_str());
    if branch != admitted.branch_id.as_deref() || department != admitted.department_id.as_deref()
    {
        return Err(record_denied());
    }
    Ok(())
}

impl SalesOwnerQuery {
    pub fn new(
        pages: Arc<dyn SalesPagePort>,
        authority: Arc<dyn SalesActorPort>,
        kind: SalesDocumentKind,
    ) -> Self {
        Self {
            pages,
            authority,
            kind,
        }
    }

    pub fn for_pool(
        pool: DatabasePool,
        authority: Arc<dyn SalesActorPort>,
        kind: SalesDocumentKind,
    ) -> Self {
        Self::new(Arc::new(PgSalesPages { pool }), authority, kind)
    }

    pub fn target(kind: SalesDocumentKind) -> Target {
        Target {
            app: "sales".to_owned(),
            module: "sales".to_owned(),
            record_type: kind.as_str().to_owned(),
        }
    }

    pub fn kind(&self) -> SalesDocumentKind {
        self.kind
    }

    pub fn targets() -> [Target; 2] {
        [
            Self::target(SalesDocumentKind::Quote),
            Self::target(SalesDocumentKind::Sales),
        ]
    }

    pub fn registration(
        pool: DatabasePool,
        authority: Arc<dyn SalesActorPort>,
        kind: SalesDocumentKind,
    ) -> Result<(Target, Self), BusinessError> {
        let target = Self::target(kind);
        if !target.valid() {
            return Err(invalid());
        }
        Ok((target, Self::for_pool(pool, authority, kind)))
    }

    pub fn registered(
        pool: DatabasePool,
        current: &AuthorizedWorkContext,
        kind: SalesDocumentKind,
    ) -> Result<(Target, Arc<dyn OwnerQuery>), BusinessError> {
        let authority = SalesWorkContextActorPort::from_context(current)?;
        let (target, owner) = Self::registration(pool, Arc::new(authority), kind)?;
        Ok((target, Arc::new(owner)))
    }
}

impl OwnerQuery for SalesOwnerQuery {
    fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply> {
        Box::pin(async move {
            if admitted.target != Self::target(self.kind)
                || admitted.record_version < 0
                || admitted.identity_version < 0
                || admitted.prepared_at <= 0
                || admitted.limit == 0
                || admitted.limit > MAX_LIMIT
                || admitted.offset > MAX_OFFSET
                || !valid_id(&admitted.user_id)
                || !valid_id(&admitted.holding_id)
                || !valid_id(&admitted.session_id)
                || admitted.roles.len() > MAX_ROLES
                || admitted.roles.iter().any(|role| !valid_id(role))
                || admitted.fields.is_empty()
                || admitted.fields.len() > MAX_FIELDS
                || admitted.fields.iter().any(|plan| !valid_field(&plan.field))
            {
                return Err(invalid());
            }
            super::assignment::validate_assignment(admitted)?;
            if admitted.assignment_scope == WorkScopeKind::Holding
                && (admitted.branch_id.is_some() || admitted.department_id.is_some())
            {
                return Err(record_denied());
            }
            if admitted
                .branch_id
                .as_deref()
                .is_some_and(|branch| !valid_id(branch))
                || admitted
                    .department_id
                    .as_deref()
                    .is_some_and(|department| !valid_id(department))
            {
                return Err(record_denied());
            }
            if admitted.agg.is_some() {
                return Err(agg_denied());
            }
            if !admitted.sorts.is_empty() {
                return Err(invalid());
            }
            let status = status_filter(admitted)?;
            if admitted
                .fields
                .iter()
                .any(|plan| !FIELDS.contains(&plan.field.as_str()))
            {
                return Err(field_denied());
            }
            let projected: BTreeSet<&str> = admitted
                .fields
                .iter()
                .map(|plan| plan.field.as_str())
                .collect();
            if projected.len() != admitted.fields.len() {
                return Err(invalid());
            }
            let actor = self.authority.actor(admitted).await?;
            check_actor(&actor, admitted)?;
            let now = TimestampMillis::new(admitted.prepared_at);
            actor.require_documents(now)?;
            let fetch = admitted.offset + admitted.limit;
            let rows = self
                .pages
                .page(&actor, self.kind, status.clone(), fetch, now)
                .await?;
            if rows.iter().any(|row| {
                row.company_id != admitted.company_id
                    || row.kind != self.kind.as_str()
                    || admitted.branch_id.is_some()
                        && row.branch_id.as_deref() != admitted.branch_id.as_deref()
                    || admitted.department_id.is_some()
                        && row.department_id.as_deref() != admitted.department_id.as_deref()
                    || actor
                        .branch_id
                        .as_ref()
                        .is_some_and(|branch| row.branch_id.as_deref() != Some(branch.as_str()))
                    || actor.department_id.as_ref().is_some_and(|department| {
                        row.department_id.as_deref() != Some(department.as_str())
                    })
                    || status.as_ref().is_some_and(|state| &row.state != state)
            }) {
                return Err(record_denied());
            }
            for row in &rows {
                row.validate(&actor, self.kind)?;
            }
            let mut out = Vec::new();
            for row in rows
                .iter()
                .skip(admitted.offset as usize)
                .take(admitted.limit as usize)
            {
                let mut values = BTreeMap::new();
                for plan in &admitted.fields {
                    let value = row_val(row, &plan.field)?;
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
    use erpx_platform_shared_server::public::{CompanyId, RecordId};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut context = Context::from_waker(Waker::noop());
        match std::pin::pin!(future).poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("fixture future must complete immediately"),
        }
    }

    fn actor() -> SalesDocumentReadActor {
        SalesDocumentReadActor {
            user_id: "u1".to_owned(),
            company_id: CompanyId::new("c1").unwrap(),
            branch_id: Some(RecordId::new("b1").unwrap()),
            department_id: None,
            permissions: vec!["commerce.read".to_owned()],
            modules: vec!["sales".to_owned()],
            expires_at: 1000,
        }
    }

    fn row(id: &str, company: &str, number: &str, state: &str) -> SalesDocumentRow {
        SalesDocumentRow {
            id: id.to_owned(),
            company_id: company.to_owned(),
            branch_id: Some("b1".to_owned()),
            department_id: None,
            kind: "sales".to_owned(),
            number: number.to_owned(),
            party_id: "p1".to_owned(),
            party_name: "Acme".to_owned(),
            state: state.to_owned(),
            order_date: "2026-01-02".to_owned(),
            due_date: "2026-02-02".to_owned(),
            currency: "USD".to_owned(),
            subtotal_minor: 1000,
            tax_minor: 70,
            total_minor: 1070,
            version: 2,
            created_at: 42,
        }
    }

    fn admitted(fields: Vec<(&str, bool)>) -> Admitted {
        Admitted {
            target: SalesOwnerQuery::target(SalesDocumentKind::Sales),
            user_id: "u1".to_owned(),
            holding_id: "h1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: Some("b1".to_owned()),
            department_id: None,
            org_wide: false,
            record_version: 1,
            session_id: "s1".to_owned(),
            roles: vec!["r1".to_owned()],
            identity_version: 1,
            assignment_id: "a1".to_owned(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".to_owned()),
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

    struct FakePages {
        rows: Vec<SalesDocumentRow>,
        calls: Arc<AtomicUsize>,
        raw: bool,
    }

    impl SalesPagePort for FakePages {
        fn page<'a>(
            &'a self,
            _actor: &'a SalesDocumentReadActor,
            kind: SalesDocumentKind,
            status: Option<String>,
            limit: u32,
            _now: TimestampMillis,
        ) -> Fut<'a, Vec<SalesDocumentRow>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let raw = self.raw;
            let rows = self
                .rows
                .iter()
                .filter(|row| {
                    raw || (row.kind == kind.as_str()
                        && status.as_deref().is_none_or(|state| row.state == state))
                })
                .take(limit as usize)
                .cloned()
                .collect();
            Box::pin(async move { Ok(rows) })
        }
    }

    struct FakePort {
        actor: SalesDocumentReadActor,
    }

    impl SalesActorPort for FakePort {
        fn actor<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, SalesDocumentReadActor> {
            let actor = self.actor.clone();
            Box::pin(async move { Ok(actor) })
        }
    }

    fn mk_owner(
        rows: Vec<SalesDocumentRow>,
        actor: SalesDocumentReadActor,
    ) -> (SalesOwnerQuery, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let pages = Arc::new(FakePages {
            rows,
            calls: calls.clone(),
            raw: false,
        });
        (
            SalesOwnerQuery::new(pages, Arc::new(FakePort { actor }), SalesDocumentKind::Sales),
            calls,
        )
    }

    fn code(error: BusinessError) -> &'static str {
        error.code
    }

    #[test]
    fn projects_fields_and_slices_rows() {
        let (owner, calls) = mk_owner(
            vec![
                row("o1", "c1", "SO-1", "draft"),
                row("o2", "c1", "SO-2", "confirmed"),
                row("o3", "c1", "SO-3", "draft"),
            ],
            actor(),
        );
        let mut admitted = admitted(vec![
            ("id", false),
            ("number", false),
            ("total_minor", false),
            ("party_name", true),
        ]);
        admitted.limit = 2;
        let reply = block_on(owner.query(&admitted)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["id"], Val::Text("o1".to_owned()));
        assert_eq!(rows[0]["number"], Val::Text("SO-1".to_owned()));
        assert_eq!(rows[0]["total_minor"], Val::Int(1070));
        assert_eq!(rows[0]["party_name"], Val::Text("Acme".to_owned()));
        assert_eq!(rows[1]["number"], Val::Text("SO-2".to_owned()));
    }

    #[test]
    fn state_filter_passes_to_owner_and_narrows_rows() {
        let (owner, calls) = mk_owner(
            vec![
                row("o1", "c1", "SO-1", "draft"),
                row("o2", "c1", "SO-2", "confirmed"),
            ],
            actor(),
        );
        let mut admitted = admitted(vec![("id", false), ("state", false)]);
        admitted.filters = vec![Filter {
            field: "state".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("confirmed".to_owned())],
        }];
        let OwnerReply::Rows(rows) = block_on(owner.query(&admitted)).unwrap() else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("o2".to_owned()));
    }

    #[test]
    fn wrong_company_actor_fails_before_reader() {
        let mut wrong = actor();
        wrong.company_id = CompanyId::new("c2").unwrap();
        let (owner, calls) = mk_owner(vec![row("o1", "c1", "SO-1", "draft")], wrong);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn wrong_assignment_or_scope_fails_before_reader() {
        let (owner, calls) = mk_owner(vec![row("o1", "c1", "SO-1", "draft")], actor());
        let mut blank = admitted(vec![("id", false)]);
        blank.assignment_id = String::new();
        assert_eq!(
            code(block_on(owner.query(&blank)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut stale = admitted(vec![("id", false)]);
        stale.assignment_version = -1;
        assert_eq!(
            code(block_on(owner.query(&stale)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wrong_node = admitted(vec![("id", false)]);
        wrong_node.assignment_scope_node_id = Some("b2".to_owned());
        assert_eq!(
            code(block_on(owner.query(&wrong_node)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding = admitted(vec![("id", false)]);
        holding.assignment_scope = WorkScopeKind::Holding;
        assert_eq!(
            code(block_on(owner.query(&holding)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut department = admitted(vec![("id", false)]);
        department.assignment_scope = WorkScopeKind::Department;
        assert_eq!(
            code(block_on(owner.query(&department)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wide_branch = admitted(vec![("id", false)]);
        wide_branch.org_wide = true;
        assert_eq!(
            code(block_on(owner.query(&wide_branch)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut wrong_branch_actor = actor();
        wrong_branch_actor.branch_id = Some(RecordId::new("b2").unwrap());
        let (owner2, calls2) = mk_owner(vec![row("o1", "c1", "SO-1", "draft")], wrong_branch_actor);
        let error = block_on(owner2.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls2.load(Ordering::SeqCst), 0);
        let mut wrong_department_actor = actor();
        wrong_department_actor.department_id = Some(RecordId::new("d1").unwrap());
        let (owner2, calls2) = mk_owner(
            vec![row("o1", "c1", "SO-1", "draft")],
            wrong_department_actor,
        );
        let error = block_on(owner2.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls2.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn holding_assignment_with_branch_department_or_node_fails_before_reader() {
        let (owner, calls) = mk_owner(vec![row("o1", "c1", "SO-1", "draft")], actor());
        let mut holding_branch = admitted(vec![("id", false)]);
        holding_branch.assignment_scope = WorkScopeKind::Holding;
        holding_branch.org_wide = true;
        holding_branch.assignment_scope_node_id = None;
        assert_eq!(
            code(block_on(owner.query(&holding_branch)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_department = admitted(vec![("id", false)]);
        holding_department.assignment_scope = WorkScopeKind::Holding;
        holding_department.org_wide = true;
        holding_department.branch_id = None;
        holding_department.department_id = Some("d1".to_owned());
        holding_department.assignment_scope_node_id = None;
        assert_eq!(
            code(block_on(owner.query(&holding_department)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_node = admitted(vec![("id", false)]);
        holding_node.assignment_scope = WorkScopeKind::Holding;
        holding_node.org_wide = true;
        holding_node.branch_id = None;
        holding_node.assignment_scope_node_id = Some("b1".to_owned());
        assert_eq!(
            code(block_on(owner.query(&holding_node)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut malformed_node = admitted(vec![("id", false)]);
        malformed_node.assignment_scope_node_id = Some("b 1".to_owned());
        assert_eq!(
            code(block_on(owner.query(&malformed_node)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut malformed_branch = admitted(vec![("id", false)]);
        malformed_branch.branch_id = Some("b 1".to_owned());
        malformed_branch.assignment_scope_node_id = Some("b 1".to_owned());
        assert_eq!(
            code(block_on(owner.query(&malformed_branch)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut holding = admitted(vec![("id", false)]);
        holding.assignment_scope = WorkScopeKind::Holding;
        holding.org_wide = true;
        holding.branch_id = None;
        holding.assignment_scope_node_id = None;
        assert_eq!(
            code(block_on(owner.query(&holding)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut department_actor = actor();
        department_actor.branch_id = None;
        department_actor.department_id = Some(RecordId::new("d1").unwrap());
        let (department_owner, department_calls) =
            mk_owner(vec![row("o1", "c1", "SO-1", "draft")], department_actor);
        assert_eq!(
            code(block_on(department_owner.query(&holding)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(department_calls.load(Ordering::SeqCst), 0);
        let mut wide_actor = actor();
        wide_actor.branch_id = None;
        let (wide_owner, wide_calls) =
            mk_owner(vec![row("o1", "c1", "SO-1", "draft")], wide_actor);
        let OwnerReply::Rows(rows) = block_on(wide_owner.query(&holding)).unwrap() else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(wide_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn missing_permission_and_expired_actor_fail_before_reader() {
        let mut limited = actor();
        limited.permissions.clear();
        let (owner, calls) = mk_owner(vec![row("o1", "c1", "SO-1", "draft")], limited);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "SALES_PERMISSION_REQUIRED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut expired_actor = actor();
        expired_actor.expires_at = 100;
        let (owner2, calls2) = mk_owner(vec![row("o1", "c1", "SO-1", "draft")], expired_actor);
        let error = block_on(owner2.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORK_CONTEXT_CHANGED");
        assert_eq!(calls2.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn foreign_company_or_kind_row_fails_closed() {
        let (owner, _calls) = mk_owner(vec![row("o1", "c2", "SO-1", "draft")], actor());
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let mut wrong_kind = row("o1", "c1", "SO-1", "draft");
        wrong_kind.kind = "quote".to_owned();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner2 = SalesOwnerQuery::new(
            Arc::new(FakePages {
                rows: vec![wrong_kind],
                calls,
                raw: true,
            }),
            Arc::new(FakePort { actor: actor() }),
            SalesDocumentKind::Sales,
        );
        let error = block_on(owner2.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
    }

    #[test]
    fn quote_owner_honors_kind_constraint() {
        let calls = Arc::new(AtomicUsize::new(0));
        let mut quote_row = row("q1", "c1", "QT-1", "draft");
        quote_row.kind = "quote".to_owned();
        let owner = SalesOwnerQuery::new(
            Arc::new(FakePages {
                rows: vec![quote_row, row("o1", "c1", "SO-1", "draft")],
                calls: calls.clone(),
                raw: false,
            }),
            Arc::new(FakePort { actor: actor() }),
            SalesDocumentKind::Quote,
        );
        let mut quote_admitted = admitted(vec![("id", false), ("kind", false)]);
        quote_admitted.target = SalesOwnerQuery::target(SalesDocumentKind::Quote);
        let OwnerReply::Rows(rows) = block_on(owner.query(&quote_admitted)).unwrap() else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("q1".to_owned()));
        assert_eq!(rows[0]["kind"], Val::Text("quote".to_owned()));
        let sales_admitted = admitted(vec![("id", false)]);
        assert_eq!(
            code(block_on(owner.query(&sales_admitted)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn foreign_branch_department_or_wrong_state_row_fails_closed() {
        let mut wrong_branch = row("o1", "c1", "SO-1", "draft");
        wrong_branch.branch_id = Some("b2".to_owned());
        let (owner, _calls) = mk_owner(vec![wrong_branch], actor());
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let mut department_actor = actor();
        department_actor.department_id = Some(RecordId::new("d1").unwrap());
        let mut wrong_department = row("o1", "c1", "SO-1", "draft");
        wrong_department.department_id = Some("d2".to_owned());
        let (owner2, _calls) = mk_owner(vec![wrong_department], department_actor);
        let mut department_admitted = admitted(vec![("id", false)]);
        department_admitted.department_id = Some("d1".to_owned());
        department_admitted.assignment_scope = WorkScopeKind::Department;
        department_admitted.assignment_scope_node_id = Some("d1".to_owned());
        let error = block_on(owner2.query(&department_admitted)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = SalesOwnerQuery::new(
            Arc::new(FakePages {
                rows: vec![row("o1", "c1", "SO-1", "draft")],
                calls: calls.clone(),
                raw: true,
            }),
            Arc::new(FakePort { actor: actor() }),
            SalesDocumentKind::Sales,
        );
        let mut filtered = admitted(vec![("id", false)]);
        filtered.filters = vec![Filter {
            field: "state".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("confirmed".to_owned())],
        }];
        let error = block_on(owner.query(&filtered)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn malformed_row_fails_closed_and_valid_row_projects() {
        let mut bad_total = row("o1", "c1", "SO-1", "draft");
        bad_total.total_minor = 1071;
        let (owner, _calls) = mk_owner(vec![bad_total], actor());
        let error = block_on(owner.query(&admitted(vec![("id", false), ("total_minor", false)])))
            .unwrap_err();
        assert_eq!(code(error), "SALES_DOCUMENTS_SOURCE_INVALID");
        let mut bad_currency = row("o1", "c1", "SO-1", "draft");
        bad_currency.currency = "usd".to_owned();
        let (owner, _calls) = mk_owner(vec![bad_currency], actor());
        let error = block_on(owner.query(&admitted(vec![("id", false), ("currency", false)])))
            .unwrap_err();
        assert_eq!(code(error), "SALES_DOCUMENTS_SOURCE_INVALID");
        let (owner, _calls) = mk_owner(vec![row("o1", "c1", "SO-1", "draft")], actor());
        let OwnerReply::Rows(rows) =
            block_on(owner.query(&admitted(vec![("id", false), ("total_minor", false)]))).unwrap()
        else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("o1".to_owned()));
        assert_eq!(rows[0]["total_minor"], Val::Int(1070));
    }

    #[test]
    fn limit_above_page_size_returns_rows_beyond_first_page() {
        let rows: Vec<SalesDocumentRow> = (1..=35)
            .map(|index| row(&format!("o{}", index), "c1", &format!("SO-{}", index), "draft"))
            .collect();
        let (owner, calls) = mk_owner(rows, actor());
        let mut wide = admitted(vec![("id", false)]);
        wide.limit = MAX_LIMIT;
        let OwnerReply::Rows(out) = block_on(owner.query(&wide)).unwrap() else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(out.len(), 35);
        assert_eq!(out[30]["id"], Val::Text("o31".to_owned()));
        assert_eq!(out[34]["id"], Val::Text("o35".to_owned()));
        let mut bad_rows: Vec<SalesDocumentRow> = (1..=35)
            .map(|index| row(&format!("o{}", index), "c1", &format!("SO-{}", index), "draft"))
            .collect();
        bad_rows[34].total_minor = 1071;
        let (owner, _calls) = mk_owner(bad_rows, actor());
        let error = block_on(owner.query(&wide)).unwrap_err();
        assert_eq!(code(error), "SALES_DOCUMENTS_SOURCE_INVALID");
    }

    #[test]
    fn missing_sales_module_fails_before_reader() {
        let mut limited = actor();
        limited.modules.clear();
        let (owner, calls) = mk_owner(vec![row("o1", "c1", "SO-1", "draft")], limited);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "SALES_MODULE_FORBIDDEN");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn unsupported_field_filter_sort_status_and_agg_fail_closed() {
        let (owner, calls) = mk_owner(vec![row("o1", "c1", "SO-1", "draft")], actor());
        let error = block_on(owner.query(&admitted(vec![("secret", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_FIELD_DENIED");
        for filter in [
            Filter {
                field: "number".to_owned(),
                op: Op::Eq,
                values: vec![Val::Text("SO-1".to_owned())],
            },
            Filter {
                field: "state".to_owned(),
                op: Op::Gt,
                values: vec![Val::Text("draft".to_owned())],
            },
            Filter {
                field: "state".to_owned(),
                op: Op::In,
                values: vec![Val::Text("draft".to_owned())],
            },
            Filter {
                field: "state".to_owned(),
                op: Op::Eq,
                values: vec![Val::Int(1)],
            },
        ] {
            let mut filtered = admitted(vec![("id", false)]);
            filtered.filters = vec![filter];
            assert_eq!(
                code(block_on(owner.query(&filtered)).unwrap_err()),
                "WORKSPACE_QUERY_INVALID"
            );
        }
        let mut bogus_status = admitted(vec![("id", false)]);
        bogus_status.filters = vec![Filter {
            field: "state".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("bogus".to_owned())],
        }];
        assert_eq!(
            code(block_on(owner.query(&bogus_status)).unwrap_err()),
            "SALES_DOCUMENT_STATUS_INVALID"
        );
        let mut empty_status = admitted(vec![("id", false)]);
        empty_status.filters = vec![Filter {
            field: "state".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text(String::new())],
        }];
        assert_eq!(
            code(block_on(owner.query(&empty_status)).unwrap_err()),
            "SALES_DOCUMENT_STATUS_INVALID"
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
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn stale_revision_wrong_target_oversized_limit_and_offset_fail_closed() {
        let (owner, calls) = mk_owner(vec![row("o1", "c1", "SO-1", "draft")], actor());
        let mut stale = admitted(vec![("id", false)]);
        stale.record_version = -1;
        assert_eq!(
            code(block_on(owner.query(&stale)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut wrong = admitted(vec![("id", false)]);
        wrong.target.record_type = "quote".to_owned();
        assert_eq!(
            code(block_on(owner.query(&wrong)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut oversized = admitted(vec![("id", false)]);
        oversized.limit = MAX_LIMIT + 1;
        assert_eq!(
            code(block_on(owner.query(&oversized)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut offset = admitted(vec![("id", false)]);
        offset.offset = MAX_OFFSET + 1;
        assert_eq!(
            code(block_on(owner.query(&offset)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn malformed_identity_duplicate_and_oversized_fields_fail_before_reader() {
        let (owner, calls) = mk_owner(vec![row("o1", "c1", "SO-1", "draft")], actor());
        let mut bad_user = admitted(vec![("id", false)]);
        bad_user.user_id = "u 1".to_owned();
        assert_eq!(
            code(block_on(owner.query(&bad_user)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut bad_holding = admitted(vec![("id", false)]);
        bad_holding.holding_id = "h 1".to_owned();
        assert_eq!(
            code(block_on(owner.query(&bad_holding)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut bad_session = admitted(vec![("id", false)]);
        bad_session.session_id = String::new();
        assert_eq!(
            code(block_on(owner.query(&bad_session)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut bad_role = admitted(vec![("id", false)]);
        bad_role.roles = vec!["r 1".to_owned()];
        assert_eq!(
            code(block_on(owner.query(&bad_role)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut bad_department = admitted(vec![("id", false)]);
        bad_department.department_id = Some("d 1".to_owned());
        assert_eq!(
            code(block_on(owner.query(&bad_department)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false), ("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut oversized = admitted(vec![("id", false)]);
        oversized.fields = (0..=MAX_FIELDS)
            .map(|index| FieldPlan {
                field: format!("f{index}"),
                masked: false,
            })
            .collect();
        assert_eq!(
            code(block_on(owner.query(&oversized)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let OwnerReply::Rows(rows) =
            block_on(owner.query(&admitted(vec![("id", false)]))).unwrap()
        else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn wrong_user_actor_fails_before_reader() {
        let mut wrong = actor();
        wrong.user_id = "u2".to_owned();
        let (owner, calls) = mk_owner(vec![row("o1", "c1", "SO-1", "draft")], wrong);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn registered_targets_are_valid_and_distinct() {
        let targets = SalesOwnerQuery::targets();
        assert!(targets.iter().all(|target| target.valid()));
        assert_ne!(targets[0], targets[1]);
        assert_eq!(
            targets[0],
            SalesOwnerQuery::target(SalesDocumentKind::Quote)
        );
        assert_eq!(
            targets[1],
            SalesOwnerQuery::target(SalesDocumentKind::Sales)
        );
    }

    fn trusted() -> TrustedActor {
        TrustedActor {
            user_id: "u1".to_owned(),
            holding_id: "h1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: Some("b1".to_owned()),
            department_id: None,
            org_wide: false,
            session_id: "s1".to_owned(),
            roles: BTreeSet::from(["r1".to_owned()]),
            permissions: BTreeSet::from(["commerce.read".to_owned()]),
            expires_at: 1000,
            identity_version: 1,
            assignment_id: "a1".to_owned(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".to_owned()),
        }
    }

    fn context_owner(
        rows: Vec<SalesDocumentRow>,
        snapshot: SalesDocumentReadActor,
    ) -> (SalesOwnerQuery, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        (
            SalesOwnerQuery::new(
                Arc::new(FakePages {
                    rows,
                    calls: calls.clone(),
                    raw: false,
                }),
                Arc::new(SalesWorkContextActorPort {
                    snapshot,
                    trusted: trusted(),
                }),
                SalesDocumentKind::Sales,
            ),
            calls,
        )
    }

    #[test]
    fn work_context_actor_port_returns_independent_snapshot_and_reads() {
        let port = SalesWorkContextActorPort {
            snapshot: actor(),
            trusted: trusted(),
        };
        let admitted = admitted(vec![("id", false)]);
        let mut first = block_on(port.actor(&admitted)).unwrap();
        assert_eq!(first.user_id, "u1");
        assert_eq!(first.company_id.as_str(), "c1");
        assert_eq!(first.branch_id.as_ref().unwrap().as_str(), "b1");
        assert_eq!(first.permissions, vec!["commerce.read".to_owned()]);
        assert_eq!(first.modules, vec!["sales".to_owned()]);
        assert_eq!(first.expires_at, 1000);
        first.company_id = CompanyId::new("c2").unwrap();
        first.permissions.clear();
        let second = block_on(port.actor(&admitted)).unwrap();
        assert_eq!(second.company_id.as_str(), "c1");
        assert_eq!(second.permissions, vec!["commerce.read".to_owned()]);
        let (owner, calls) = context_owner(vec![row("o1", "c1", "SO-1", "draft")], actor());
        let OwnerReply::Rows(rows) = block_on(owner.query(&admitted)).unwrap() else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("o1".to_owned()));
    }

    #[test]
    fn work_context_actor_port_wrong_scope_and_expiry_fail_before_reader() {
        let mut wrong = actor();
        wrong.company_id = CompanyId::new("c2").unwrap();
        let (owner, calls) = context_owner(vec![row("o1", "c1", "SO-1", "draft")], wrong);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut expired = actor();
        expired.expires_at = 100;
        let (owner, calls) = context_owner(vec![row("o1", "c1", "SO-1", "draft")], expired);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORK_CONTEXT_CHANGED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut limited = actor();
        limited.permissions.clear();
        let (owner, calls) = context_owner(vec![row("o1", "c1", "SO-1", "draft")], limited);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "SALES_PERMISSION_REQUIRED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn offset_returns_later_page_after_validating_skipped_rows() {
        let (owner, calls) = mk_owner(
            vec![
                row("o1", "c1", "SO-1", "draft"),
                row("o2", "c1", "SO-2", "confirmed"),
                row("o3", "c1", "SO-3", "draft"),
            ],
            actor(),
        );
        let mut page = admitted(vec![("id", false)]);
        page.offset = 1;
        page.limit = 1;
        let OwnerReply::Rows(rows) = block_on(owner.query(&page)).unwrap() else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("o2".to_owned()));
        let mut beyond = admitted(vec![("id", false)]);
        beyond.offset = 3;
        let OwnerReply::Rows(rows) = block_on(owner.query(&beyond)).unwrap() else {
            panic!("rows expected");
        };
        assert!(rows.is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let mut bad_skipped = row("o1", "c1", "SO-1", "draft");
        bad_skipped.total_minor = 1071;
        let (owner, _calls) = mk_owner(vec![bad_skipped, row("o2", "c1", "SO-2", "draft")], actor());
        let mut skipped = admitted(vec![("id", false)]);
        skipped.offset = 1;
        skipped.limit = 1;
        assert_eq!(
            code(block_on(owner.query(&skipped)).unwrap_err()),
            "SALES_DOCUMENTS_SOURCE_INVALID"
        );
        let (owner, _calls) =
            mk_owner(vec![row("o1", "c2", "SO-1", "draft"), row("o2", "c1", "SO-2", "draft")], actor());
        assert_eq!(
            code(block_on(owner.query(&skipped)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn paginated_requery_after_role_scope_change_fails_before_reader() {
        let (owner, calls) = context_owner(
            vec![row("o1", "c1", "SO-1", "draft"), row("o2", "c1", "SO-2", "draft")],
            actor(),
        );
        let mut first = admitted(vec![("id", false)]);
        first.limit = 1;
        let OwnerReply::Rows(rows) = block_on(owner.query(&first)).unwrap() else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let mut withdrawn = first.clone();
        withdrawn.offset = 1;
        withdrawn.assignment_version = 2;
        assert_eq!(
            code(block_on(owner.query(&withdrawn)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut identity = first.clone();
        identity.offset = 1;
        identity.identity_version = 2;
        assert_eq!(
            code(block_on(owner.query(&identity)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut role = first.clone();
        role.offset = 1;
        role.roles = vec!["r2".to_owned()];
        assert_eq!(
            code(block_on(owner.query(&role)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding = first.clone();
        holding.offset = 1;
        holding.holding_id = "h2".to_owned();
        assert_eq!(
            code(block_on(owner.query(&holding)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut session = first.clone();
        session.offset = 1;
        session.session_id = "s2".to_owned();
        assert_eq!(
            code(block_on(owner.query(&session)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
