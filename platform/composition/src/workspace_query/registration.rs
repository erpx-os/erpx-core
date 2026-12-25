use super::crm::CrmOwnerQuery;
use super::finance::FinanceOwnerQuery;
use super::people::PeopleOwnerQuery;
use super::pms::PmsOwnerQuery;
use super::pos::{
    PosActorPort, PosAuthority, PosEntitlementsPort, PosOwnerQuery, pos_actor_from_context,
};
use super::procurement::ProcurementOwnerQuery;
use super::projects::ProjectsOwnerQuery;
use super::sales::SalesOwnerQuery;
use super::support::SupportOwnerQuery;
use super::*;
use crate::pos::PgPosEntitlementsPort;
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{CompanyId, HoldingId, TimestampMillis};
use erpx_pos_server::public::read::{PERMISSION_POS_READ, PosReadActor};
use erpx_sales_server::public::sales_documents::SalesDocumentKind;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
                .try_into()
                .unwrap_or(i64::MAX),
        )
    }
}

fn supported_targets() -> Vec<Target> {
    vec![
        PmsOwnerQuery::target(),
        PeopleOwnerQuery::target(),
        ProjectsOwnerQuery::target(),
        CrmOwnerQuery::target(),
        ProcurementOwnerQuery::target(),
        SalesOwnerQuery::target(SalesDocumentKind::Quote),
        SalesOwnerQuery::target(SalesDocumentKind::Sales),
        SupportOwnerQuery::target(),
        FinanceOwnerQuery::target(),
        PosOwnerQuery::target(),
    ]
}

struct PosWorkContextAuthority {
    pool: DatabasePool,
    holding: HoldingId,
    actor: PosReadActor,
}

impl PosWorkContextAuthority {
    fn scoped(
        pool: DatabasePool,
        holding: &HoldingId,
        company: &CompanyId,
        current: &AuthorizedWorkContext,
    ) -> Result<Self, BusinessError> {
        if current.holding_id() != holding {
            return Err(record_denied());
        }
        let actor = pos_actor_from_context(current)?;
        if &actor.company_id != company {
            return Err(record_denied());
        }
        Ok(Self {
            pool,
            holding: holding.clone(),
            actor,
        })
    }
}

impl PosActorPort for PosWorkContextAuthority {
    fn authority<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, PosAuthority> {
        let pool = self.pool.clone();
        let holding = self.holding.clone();
        let actor = self.actor.clone();
        let authority_actor = self.actor.clone();
        let company = self.actor.company_id.clone();
        let user_id = admitted.user_id.clone();
        let admitted_company = admitted.company_id.clone();
        let admitted_holding = admitted.holding_id.clone();
        let branch = admitted.branch_id.clone();
        let department = admitted.department_id.clone();
        let prepared_at = admitted.prepared_at;
        Box::pin(async move {
            if user_id != actor.user_id
                || admitted_company != actor.company_id.as_str()
                || admitted_holding != holding.as_str()
                || actor.branch_id.as_ref().map(|value| value.as_str().to_owned()) != branch
                || actor
                    .department_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned())
                    != department
            {
                return Err(record_denied());
            }
            let now = TimestampMillis::new(prepared_at);
            actor.require_read(now)?;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let holding = holding.clone();
                        let company = company.clone();
                        Box::pin(async move {
                            PgPosEntitlementsPort::new()
                                .entitlements(&mut *connection, &holding, &company, now)
                                .await
                                .map_err(PgTransactionError::Business)
                        })
                    },
                )
                .await
                .map(|entitlements| PosAuthority {
                    actor: authority_actor,
                    entitlements,
                })
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => owner_down(),
                })
        })
    }
}

struct DenyPosPermissionPort(BusinessError);

impl PosActorPort for DenyPosPermissionPort {
    fn authority<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, PosAuthority> {
        let error = self.0.clone();
        Box::pin(async move { Err(error) })
    }
}

fn supported(target: &Target) -> bool {
    supported_targets().iter().any(|known| known == target)
}

fn validate_bindings(
    bindings: &BTreeMap<Target, WorkspaceBindingKey>,
) -> Result<(), BusinessError> {
    let targets = supported_targets();
    let distinct: BTreeSet<&Target> = targets.iter().collect();
    if bindings.is_empty() || distinct.len() != targets.len() {
        return Err(invalid());
    }
    let mut keys: Vec<&WorkspaceBindingKey> = Vec::with_capacity(bindings.len());
    let mut workspace_id: Option<&str> = None;
    for (target, key) in bindings {
        if !target.valid() || !key.valid() || !supported(target) || keys.contains(&key) {
            return Err(invalid());
        }
        match workspace_id {
            None => workspace_id = Some(key.workspace_id.as_str()),
            Some(expected) if expected != key.workspace_id => return Err(invalid()),
            _ => {}
        }
        keys.push(key);
    }
    Ok(())
}

fn build_owner(
    pool: DatabasePool,
    current: &AuthorizedWorkContext,
    holding: &HoldingId,
    company: &CompanyId,
    target: &Target,
) -> Result<(Target, Arc<dyn OwnerQuery>), BusinessError> {
    if *target == PmsOwnerQuery::target() {
        return PmsOwnerQuery::registered(pool, holding.clone(), company.clone(), current);
    }
    if *target == PeopleOwnerQuery::target() {
        return PeopleOwnerQuery::registered(pool, current);
    }
    if *target == ProjectsOwnerQuery::target() {
        return ProjectsOwnerQuery::scoped_registration(pool, current).map(|(target, owner)| {
            let owner: Arc<dyn OwnerQuery> = Arc::new(owner);
            (target, owner)
        });
    }
    if *target == CrmOwnerQuery::target() {
        return CrmOwnerQuery::registered(pool, current);
    }
    if *target == ProcurementOwnerQuery::target() {
        return ProcurementOwnerQuery::registered(pool, holding, current);
    }
    for kind in [SalesDocumentKind::Quote, SalesDocumentKind::Sales] {
        if *target == SalesOwnerQuery::target(kind) {
            return SalesOwnerQuery::registered(pool, current, kind);
        }
    }
    if *target == FinanceOwnerQuery::target() {
        let owner = FinanceOwnerQuery::scoped(
            pool,
            Arc::new(current_package_catalogue()?),
            Arc::new(SystemClock),
            PackageEnforcementMode::Enforced,
            holding,
            current,
        )?;
        let owner: Arc<dyn OwnerQuery> = Arc::new(owner);
        return Ok((FinanceOwnerQuery::target(), owner));
    }
    if *target == SupportOwnerQuery::target() {
        return SupportOwnerQuery::registered(
            pool,
            holding.clone(),
            Arc::new(current_package_catalogue()?),
            Arc::new(SystemClock),
            current,
        );
    }
    if *target == PosOwnerQuery::target() {
        match PosWorkContextAuthority::scoped(pool.clone(), holding, company, current) {
            Ok(authority) => return PosOwnerQuery::registration(pool, Arc::new(authority)),
            Err(error) if !current.has_permission(PERMISSION_POS_READ) => {
                return PosOwnerQuery::registration(pool, Arc::new(DenyPosPermissionPort(error)));
            }
            Err(error) => return Err(error),
        }
    }
    Err(invalid())
}

pub fn owners_for_request(
    pool: DatabasePool,
    current: &AuthorizedWorkContext,
    bindings: &BTreeMap<Target, WorkspaceBindingKey>,
) -> Result<Vec<(Target, Arc<dyn OwnerQuery>)>, BusinessError> {
    validate_bindings(bindings)?;
    current
        .require_permission(super::authority::QUERY_READ)
        .map_err(|_| record_denied())?;
    Actor::from_work_context(current)?;
    let holding = current.holding_id().clone();
    let company = current.selection().workspace().company_id.clone();
    let mut seen: BTreeSet<Target> = BTreeSet::new();
    let mut owners: Vec<(Target, Arc<dyn OwnerQuery>)> = Vec::with_capacity(bindings.len());
    for target in bindings.keys() {
        let (built, owner) = build_owner(
            pool.clone(),
            current,
            &holding,
            &company,
            target,
        )?;
        if built != *target || !seen.insert(built.clone()) {
            return Err(invalid());
        }
        owners.push((built, owner));
    }
    Ok(owners)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> WorkspaceBindingKey {
        WorkspaceBindingKey {
            workspace_id: "ws1".to_owned(),
            menu_id: "menu1".to_owned(),
        }
    }

    fn bindings(targets: Vec<Target>) -> BTreeMap<Target, WorkspaceBindingKey> {
        targets
            .into_iter()
            .enumerate()
            .map(|(index, target)| {
                (
                    target,
                    WorkspaceBindingKey {
                        workspace_id: "ws1".to_owned(),
                        menu_id: format!("menu{}", index + 1),
                    },
                )
            })
            .collect()
    }

    #[test]
    fn supported_targets_are_exact_and_distinct() {
        let targets = supported_targets();
        let distinct: BTreeSet<Target> = targets.iter().cloned().collect();
        assert_eq!(targets.len(), 10);
        assert_eq!(distinct.len(), targets.len());
        assert!(distinct.contains(&PmsOwnerQuery::target()));
        assert!(distinct.contains(&PeopleOwnerQuery::target()));
        assert!(distinct.contains(&ProjectsOwnerQuery::target()));
        assert!(distinct.contains(&CrmOwnerQuery::target()));
        assert!(distinct.contains(&ProcurementOwnerQuery::target()));
        assert!(distinct.contains(&SalesOwnerQuery::target(SalesDocumentKind::Quote)));
        assert!(distinct.contains(&SalesOwnerQuery::target(SalesDocumentKind::Sales)));
        assert!(distinct.contains(&SupportOwnerQuery::target()));
        assert!(distinct.contains(&FinanceOwnerQuery::target()));
        assert!(distinct.contains(&PosOwnerQuery::target()));
    }

    #[test]
    fn support_ticket_target_is_registered_exactly_once() {
        let ticket = SupportOwnerQuery::target();
        assert_eq!(
            super::super::service::ServiceOwnerQuery::<SystemClock>::target(),
            ticket
        );
        assert_eq!(
            supported_targets()
                .iter()
                .filter(|known| **known == ticket)
                .count(),
            1
        );
    }

    #[test]
    fn validate_denies_same_key_for_two_targets() {
        let mut shared: BTreeMap<Target, WorkspaceBindingKey> = BTreeMap::new();
        shared.insert(PeopleOwnerQuery::target(), key());
        shared.insert(CrmOwnerQuery::target(), key());
        assert_eq!(
            validate_bindings(&shared).err().unwrap().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut distinct: BTreeMap<Target, WorkspaceBindingKey> = BTreeMap::new();
        distinct.insert(PeopleOwnerQuery::target(), key());
        distinct.insert(
            CrmOwnerQuery::target(),
            WorkspaceBindingKey {
                workspace_id: "ws1".to_owned(),
                menu_id: "menu2".to_owned(),
            },
        );
        assert!(validate_bindings(&distinct).is_ok());
    }

    #[test]
    fn unsupported_real_owner_targets_are_denied_individually() {
        for (app, module, record_type) in [
            ("assets", "assets", "asset"),
            ("ops", "inventory", "availability"),
        ] {
            let target = Target {
                app: app.to_owned(),
                module: module.to_owned(),
                record_type: record_type.to_owned(),
            };
            assert_eq!(
                validate_bindings(&bindings(vec![target]))
                    .err()
                    .unwrap()
                    .code,
                "WORKSPACE_QUERY_INVALID"
            );
        }
    }

    #[test]
    fn validate_denies_mixed_workspaces_and_allows_single_workspace() {
        let mut mixed: BTreeMap<Target, WorkspaceBindingKey> = BTreeMap::new();
        mixed.insert(PeopleOwnerQuery::target(), key());
        mixed.insert(
            CrmOwnerQuery::target(),
            WorkspaceBindingKey {
                workspace_id: "ws2".to_owned(),
                menu_id: "menu2".to_owned(),
            },
        );
        assert_eq!(
            validate_bindings(&mixed).err().unwrap().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut single: BTreeMap<Target, WorkspaceBindingKey> = BTreeMap::new();
        single.insert(PeopleOwnerQuery::target(), key());
        single.insert(
            CrmOwnerQuery::target(),
            WorkspaceBindingKey {
                workspace_id: "ws1".to_owned(),
                menu_id: "menu2".to_owned(),
            },
        );
        assert!(validate_bindings(&single).is_ok());
    }

    #[test]
    fn validate_accepts_exact_supported_bindings() {
        assert!(validate_bindings(&bindings(supported_targets())).is_ok());
        assert!(validate_bindings(&bindings(vec![PeopleOwnerQuery::target()])).is_ok());
    }

    #[test]
    fn pos_sale_target_is_supported_with_distinct_key() {
        assert!(validate_bindings(&bindings(vec![PosOwnerQuery::target()])).is_ok());
        let mut shared: BTreeMap<Target, WorkspaceBindingKey> = BTreeMap::new();
        shared.insert(PosOwnerQuery::target(), key());
        shared.insert(PeopleOwnerQuery::target(), key());
        assert_eq!(
            validate_bindings(&shared).err().unwrap().code,
            "WORKSPACE_QUERY_INVALID"
        );
    }

    #[test]
    fn finance_invoice_target_is_supported_with_distinct_key() {
        assert!(validate_bindings(&bindings(vec![FinanceOwnerQuery::target()])).is_ok());
        let mut shared: BTreeMap<Target, WorkspaceBindingKey> = BTreeMap::new();
        shared.insert(FinanceOwnerQuery::target(), key());
        shared.insert(PeopleOwnerQuery::target(), key());
        assert_eq!(
            validate_bindings(&shared).err().unwrap().code,
            "WORKSPACE_QUERY_INVALID"
        );
    }

    #[test]
    fn denied_pos_permission_port_returns_permission_required() {
        use std::future::Future as _;
        let port = DenyPosPermissionPort(BusinessError::new(
            super::super::FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        ));
        let admitted = Admitted {
            target: PosOwnerQuery::target(),
            user_id: "u1".to_owned(),
            holding_id: "h1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            record_version: 1,
            session_id: "s1".to_owned(),
            roles: vec!["clerk".to_owned()],
            identity_version: 1,
            assignment_id: "a1".to_owned(),
            assignment_version: 1,
            assignment_scope: super::super::WorkScopeKind::Holding,
            assignment_scope_node_id: None,
            prepared_at: 100,
            fields: Vec::new(),
            filters: Vec::new(),
            sorts: Vec::new(),
            limit: 10,
            offset: 0,
            agg: None,
        };
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        let mut future = port.authority(&admitted);
        let error = match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(Err(error)) => error,
            std::task::Poll::Ready(Ok(_)) => panic!("denied port must fail"),
            std::task::Poll::Pending => panic!("denied port must complete immediately"),
        };
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(error.kind, super::super::FailureKind::Forbidden);
    }

    #[test]
    fn validate_denies_unknown_and_invalid_bindings() {
        let unknown = Target {
            app: "assets".to_owned(),
            module: "assets".to_owned(),
            record_type: "asset".to_owned(),
        };
        assert_eq!(
            validate_bindings(&bindings(vec![unknown]))
                .err()
                .unwrap()
                .code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut bad_key = bindings(vec![PeopleOwnerQuery::target()]);
        bad_key.get_mut(&PeopleOwnerQuery::target()).unwrap().menu_id =
            "menu 1".to_owned();
        assert!(validate_bindings(&bad_key).is_err());
        let bad_target = Target {
            app: "bad app".to_owned(),
            module: "people".to_owned(),
            record_type: "person".to_owned(),
        };
        assert!(validate_bindings(&bindings(vec![bad_target])).is_err());
        assert!(validate_bindings(&BTreeMap::new()).is_err());
    }
}
