//! Ports for the native R3 people-access reads. The assembled
//! `AccessData` needs the IAM overview, organization nodes, directory
//! identities and hierarchy snapshots (cross-owner), supplied by
//! composition; the People-owned people rows are read in `postgres`.
//! [`PgPeopleAccessDataPort`] is the production assembly over those five
//! ports, mirroring the retained `peopleAccessData` port wiring.

use super::domain::{AccessActor, AccessData, assemble_access_data, forbidden};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

pub type AccessFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Retained `iamOverview(actor)` (assignments carry `modules_json`).
pub trait PeopleAccessOverviewRead: Send + Sync {
    fn overview<'a>(&'a self, actor: &'a AccessActor) -> AccessFuture<'a, Value>;
}

/// Retained `peopleAccessNodes(companyId)` rows
/// (`id`, `parent_id`, `kind`, `display_name`, `status`).
pub trait PeopleAccessNodesRead: Send + Sync {
    fn nodes<'a>(&'a self, company_id: &'a str) -> AccessFuture<'a, Vec<Value>>;
}

/// Retained `peopleAccessIdentities(companyId)` rows (`groups_json` may be
/// a JSON array value or a JSON-encoded string).
pub trait PeopleAccessIdentitiesRead: Send + Sync {
    fn identities<'a>(&'a self, company_id: &'a str) -> AccessFuture<'a, Vec<Value>>;
}

/// Retained `peopleAccessHierarchies(companyId)` rows
/// (`connection_id`, `hierarchy_json`).
pub trait PeopleAccessHierarchiesRead: Send + Sync {
    fn hierarchies<'a>(&'a self, company_id: &'a str) -> AccessFuture<'a, Vec<Value>>;
}

/// Builds the retained `peopleAccessData` visibility boundary for one
/// actor. Composition supplies the IAM overview / org nodes / identities /
/// hierarchies ports (the People-owned people rows come from
/// [`super::application::PeopleAccessPeopleRead`]).
pub trait PeopleAccessDataPort: Send + Sync {
    fn data<'a>(&'a self, actor: &'a AccessActor) -> AccessFuture<'a, AccessData>;
}

/// People-owned `people` rows (`rd_people_access_people`) used while
/// assembling the access data.
pub trait PeopleAccessPeopleRead: Send + Sync {
    fn people<'a>(&'a self, company_id: &'a str) -> AccessFuture<'a, Vec<Value>>;
}

pub fn system_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or_default()
}

/// Production `peopleAccessData`: gates on `iam.read`, reads overview,
/// nodes, people and identities (hierarchies only for a full-directory
/// actor), then runs the retained visibility assembly.
pub struct PgPeopleAccessDataPort {
    overview: Arc<dyn PeopleAccessOverviewRead>,
    nodes: Arc<dyn PeopleAccessNodesRead>,
    people: Arc<dyn PeopleAccessPeopleRead>,
    identities: Arc<dyn PeopleAccessIdentitiesRead>,
    hierarchies: Arc<dyn PeopleAccessHierarchiesRead>,
    now_ms: fn() -> i64,
}

impl PgPeopleAccessDataPort {
    pub fn new(
        overview: Arc<dyn PeopleAccessOverviewRead>,
        nodes: Arc<dyn PeopleAccessNodesRead>,
        people: Arc<dyn PeopleAccessPeopleRead>,
        identities: Arc<dyn PeopleAccessIdentitiesRead>,
        hierarchies: Arc<dyn PeopleAccessHierarchiesRead>,
    ) -> Self {
        Self::with_clock(
            overview,
            nodes,
            people,
            identities,
            hierarchies,
            system_now_ms,
        )
    }

    pub fn with_clock(
        overview: Arc<dyn PeopleAccessOverviewRead>,
        nodes: Arc<dyn PeopleAccessNodesRead>,
        people: Arc<dyn PeopleAccessPeopleRead>,
        identities: Arc<dyn PeopleAccessIdentitiesRead>,
        hierarchies: Arc<dyn PeopleAccessHierarchiesRead>,
        now_ms: fn() -> i64,
    ) -> Self {
        Self {
            overview,
            nodes,
            people,
            identities,
            hierarchies,
            now_ms,
        }
    }
}

impl PeopleAccessDataPort for PgPeopleAccessDataPort {
    fn data<'a>(&'a self, actor: &'a AccessActor) -> AccessFuture<'a, AccessData> {
        Box::pin(async move {
            if !actor.has("iam.read") {
                return Err(forbidden());
            }
            let overview = self.overview.overview(actor).await?;
            let nodes = self.nodes.nodes(&actor.company_id).await?;
            let people = self.people.people(&actor.company_id).await?;
            let identities = self.identities.identities(&actor.company_id).await?;
            let full_directory = actor.scope_kind == "holding" && actor.has("iam.directory.manage");
            let snapshots = if full_directory {
                self.hierarchies.hierarchies(&actor.company_id).await?
            } else {
                Vec::new()
            };
            assemble_access_data(
                actor,
                overview,
                nodes,
                people,
                identities,
                snapshots,
                (self.now_ms)(),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const NOW: i64 = 1_700_000_000_000;

    fn now() -> i64 {
        NOW
    }

    struct StubOverview(Arc<AtomicUsize>);
    impl PeopleAccessOverviewRead for StubOverview {
        fn overview<'a>(&'a self, _actor: &'a AccessActor) -> AccessFuture<'a, Value> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                Ok(json!({
                    "users": [{"id":"u-1","name":"Ada","email":"ada@x.test"}],
                    "groups": [], "connections": [],
                    "assignments": [
                        {"id":"as-1","user_id":"u-1","scope_node_id":"co-1","identity_status":"active","active":true,"modules_json":[]}
                    ],
                    "decisions": [], "catalog": [], "roles": [],
                    "grantablePermissions": [], "mappings": []
                }))
            })
        }
    }

    struct StubNodes;
    impl PeopleAccessNodesRead for StubNodes {
        fn nodes<'a>(&'a self, _company_id: &'a str) -> AccessFuture<'a, Vec<Value>> {
            Box::pin(async move {
                Ok(vec![
                    json!({"id":"co-1","parent_id":null,"kind":"company","display_name":"Acme","status":"active"}),
                ])
            })
        }
    }

    struct StubPeople;
    impl PeopleAccessPeopleRead for StubPeople {
        fn people<'a>(&'a self, _company_id: &'a str) -> AccessFuture<'a, Vec<Value>> {
            Box::pin(async move {
                Ok(vec![
                    json!({"id":"p-1","user_id":"u-1","legal_name":"Ada","email":null,"status":"active","branch_id":null,"department_id":null}),
                ])
            })
        }
    }

    struct StubIdentities;
    impl PeopleAccessIdentitiesRead for StubIdentities {
        fn identities<'a>(&'a self, _company_id: &'a str) -> AccessFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    struct StubHierarchies(Arc<AtomicUsize>);
    impl PeopleAccessHierarchiesRead for StubHierarchies {
        fn hierarchies<'a>(&'a self, _company_id: &'a str) -> AccessFuture<'a, Vec<Value>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    fn port() -> (PgPeopleAccessDataPort, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let overview_calls = Arc::new(AtomicUsize::new(0));
        let hierarchy_calls = Arc::new(AtomicUsize::new(0));
        let port = PgPeopleAccessDataPort::with_clock(
            Arc::new(StubOverview(overview_calls.clone())),
            Arc::new(StubNodes),
            Arc::new(StubPeople),
            Arc::new(StubIdentities),
            Arc::new(StubHierarchies(hierarchy_calls.clone())),
            now,
        );
        (port, overview_calls, hierarchy_calls)
    }

    fn actor(permissions: &[&str]) -> AccessActor {
        AccessActor {
            company_id: "co-1".into(),
            user_id: "u-9".into(),
            assignment_id: "as-9".into(),
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
            scope_kind: "holding".into(),
            scope_node_id: None,
        }
    }

    #[tokio::test]
    async fn production_port_gates_before_any_read() {
        let (port, overview_calls, hierarchy_calls) = port();
        let denied = actor(&["people.read"]);
        let err = port.data(&denied).await.unwrap_err();
        assert_eq!(err.code, "PERMISSION_REQUIRED");
        assert_eq!(overview_calls.load(Ordering::SeqCst), 0);
        assert_eq!(hierarchy_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn production_port_skips_hierarchy_reads_without_full_directory() {
        let (port, _, hierarchy_calls) = port();
        let who = actor(&["iam.read"]);
        let data = port.data(&who).await.unwrap();
        assert_eq!(data.root, "co-1");
        assert!(!data.full_directory);
        assert_eq!(data.entries.len(), 1);
        assert_eq!(data.entries[0]["id"], json!("person:p-1"));
        assert_eq!(data.entries[0]["nodes"], json!(["co-1"]));
        assert_eq!(hierarchy_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn production_port_reads_hierarchies_for_full_directory() {
        let (port, _, hierarchy_calls) = port();
        let who = actor(&["iam.read", "iam.directory.manage"]);
        let data = port.data(&who).await.unwrap();
        assert!(data.full_directory);
        assert_eq!(hierarchy_calls.load(Ordering::SeqCst), 1);
    }
}
