//! Commands/queries and owner ports for the native Asset register read.
//!
//! The router depends only on these traits. A query is read-only: it opens one
//! Holding unit, runs the existing owner read handlers against the physical
//! Asset repository and returns the complete application DTO. There is no
//! command, no fallback reader and no command ledger on this path.
use super::domain;
use crate::public::asset_register::{AssetActor, AssetDetail, AssetRegisterFilter, AssetWorkspace};
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin};

pub type AssetReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// A read-only owner port. `actor` is supplied by composition's Account proof,
/// never by the inbound request body or by an untrusted header.
pub trait AssetRead: Send + Sync {
    fn workspace<'a>(
        &'a self,
        actor: AssetActor,
        filter: AssetRegisterFilter,
    ) -> AssetReadFuture<'a, AssetWorkspace>;
    fn detail<'a>(&'a self, actor: AssetActor, id: &'a str) -> AssetReadFuture<'a, AssetDetail>;
}

/// The current Account/IAM authority for one exact Holding target. Composition
/// resolves session, scope and permissions; the owner router only consumes the
/// resulting actor. Missing proof fails closed before any SQL is executed.
pub struct AssetReadActorRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
}

pub type AssetReadActorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<AssetActor, BusinessError>> + Send + 'a>>;

pub trait AssetReadActorSource: Send + Sync {
    fn actor<'a>(&'a self, request: AssetReadActorRequest<'a>) -> AssetReadActorFuture<'a>;
}

/// Workspace query: the exact payload the retained `/assets` handler returned
/// without an `id`, minus the optional presentation-only purchase controls.
pub fn load_workspace<R: AssetRead + ?Sized>(
    reader: &R,
    actor: AssetActor,
    filter: AssetRegisterFilter,
) -> AssetReadFuture<'_, AssetWorkspace> {
    Box::pin(async move {
        actor.require("records.read")?;
        actor.require_module()?;
        let mut workspace = reader.workspace(actor.clone(), filter.clone()).await?;
        let items = std::mem::take(&mut workspace.items);
        workspace.items = filter.apply_scoped(items, &workspace.nodes, &actor);
        Ok(workspace)
    })
}

/// Detail query: the exact payload the retained `/assets?id=` handler returned,
/// including history, maintenance references and the scoped Finance snapshot.
pub fn load_detail<'a, R: AssetRead + ?Sized>(
    reader: &'a R,
    actor: AssetActor,
    id: &'a str,
) -> AssetReadFuture<'a, AssetDetail> {
    Box::pin(async move {
        domain::validate_id(id)?;
        actor.require("records.read")?;
        actor.require_module()?;
        reader.detail(actor, id).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::asset_register::{AssetDetail, AssetWorkspace, NodeOption};
    use erpx_platform_shared_server::public::{CompanyId, RecordId, UserId};

    fn actor() -> AssetActor {
        AssetActor {
            user_id: UserId::new("user-1").unwrap(),
            company_id: CompanyId::new("acme:co").unwrap(),
            branch_id: Some(RecordId::new("branch-1").unwrap()),
            department_id: None,
            permissions: vec!["records.read".into()],
            modules: vec!["assets".into()],
        }
    }

    struct Stub;
    impl AssetRead for Stub {
        fn workspace<'a>(
            &'a self,
            actor: AssetActor,
            _filter: AssetRegisterFilter,
        ) -> AssetReadFuture<'a, AssetWorkspace> {
            Box::pin(async move {
                Ok(AssetWorkspace {
                    items: Vec::new(),
                    people: Vec::new(),
                    nodes: Vec::new(),
                    finance_assets: Vec::new(),
                    can_link_finance: false,
                    can_create: actor.has("records.write"),
                    actor_id: actor.user_id.as_str().to_owned(),
                })
            })
        }
        fn detail<'a>(&'a self, actor: AssetActor, _: &'a str) -> AssetReadFuture<'a, AssetDetail> {
            Box::pin(async move {
                Err(erpx_platform_shared_server::public::BusinessError::invalid(
                    "STUB", "stub",
                ))
            })
        }
    }

    #[tokio::test]
    async fn workspace_query_returns_the_complete_owner_dto() {
        let value = load_workspace(&Stub, actor(), AssetRegisterFilter::default())
            .await
            .unwrap();
        assert_eq!(value.actor_id, "user-1");
        assert_eq!(
            serde_json::to_value(&value).unwrap(),
            serde_json::json!({
                "items": [], "people": [], "nodes": [], "financeAssets": [],
                "canLinkFinance": false, "canCreate": false, "actorId": "user-1",
            })
        );
    }

    #[tokio::test]
    async fn detail_query_fails_closed_for_an_unbounded_id_before_the_reader() {
        let error = load_detail(&Stub, actor(), &"a".repeat(201))
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSETS_NATIVE_READ_INVALID");
    }

    #[tokio::test]
    async fn absent_permission_or_module_fails_closed() {
        let mut limited = actor();
        limited.permissions.clear();
        assert_eq!(
            load_workspace(&Stub, limited, AssetRegisterFilter::default())
                .await
                .unwrap_err()
                .code,
            "ASSETS_ACCESS_CHANGED"
        );
        let mut limited = actor();
        limited.modules.clear();
        assert_eq!(
            load_workspace(&Stub, limited, AssetRegisterFilter::default())
                .await
                .unwrap_err()
                .code,
            "MODULE_FORBIDDEN"
        );
    }

    fn asset(id: &str, category: &str) -> crate::public::asset_register::Asset {
        crate::public::asset_register::Asset {
            id: id.to_owned(),
            company_id: "acme:co".to_owned(),
            branch_id: "branch-1".to_owned(),
            department_id: None,
            code: "A-1".to_owned(),
            name: "Asset One".to_owned(),
            category: category.to_owned(),
            currency: "THB".to_owned(),
            cost_minor: 100,
            acquired_date: None,
            warranty_end: None,
            finance_asset_id: None,
            finance_asset_version: None,
            condition: "good".to_owned(),
            lifecycle_status: "in_service".to_owned(),
            placement: None,
            custodian_id: None,
            custodian_name: None,
            retirement_reason: None,
            version: 1,
            created_by: "user-1".to_owned(),
            created_at: 1,
            updated_at: 2,
            can_review: false,
        }
    }

    struct ItemStub {
        items: Vec<crate::public::asset_register::Asset>,
        nodes: Vec<NodeOption>,
        calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    impl AssetRead for ItemStub {
        fn workspace<'a>(
            &'a self,
            actor: AssetActor,
            _filter: AssetRegisterFilter,
        ) -> AssetReadFuture<'a, AssetWorkspace> {
            self.calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let items = self.items.clone();
            let nodes = self.nodes.clone();
            Box::pin(async move {
                Ok(AssetWorkspace {
                    items,
                    people: Vec::new(),
                    nodes,
                    finance_assets: Vec::new(),
                    can_link_finance: false,
                    can_create: actor.has("records.write"),
                    actor_id: actor.user_id.as_str().to_owned(),
                })
            })
        }
        fn detail<'a>(
            &'a self,
            _: AssetActor,
            _: &'a str,
        ) -> AssetReadFuture<'a, AssetDetail> {
            Box::pin(async move {
                Err(erpx_platform_shared_server::public::BusinessError::invalid(
                    "STUB", "stub",
                ))
            })
        }
    }

    #[tokio::test]
    async fn workspace_query_applies_filter_after_permission_checks() {
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let stub = ItemStub {
            items: vec![asset("asset-1", "tool"), asset("asset-2", "motor")],
            nodes: Vec::new(),
            calls: calls.clone(),
        };
        let filter = AssetRegisterFilter::new("", "tool", "", "").unwrap();
        let value = load_workspace(&stub, actor(), filter.clone())
            .await
            .unwrap();
        assert_eq!(value.items.len(), 1);
        assert_eq!(value.items[0].id, "asset-1");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);

        let mut limited = actor();
        limited.permissions.clear();
        let error = load_workspace(&stub, limited, filter).await.unwrap_err();
        assert_eq!(error.code, "ASSETS_ACCESS_CHANGED");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn workspace_query_expands_unit_over_actor_scoped_descendants() {
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut descendant = asset("asset-desc", "tool");
        descendant.branch_id = "branch-2".to_owned();
        descendant.department_id = Some("dept-9".to_owned());
        let mut foreign = asset("asset-foreign", "tool");
        foreign.branch_id = "branch-2".to_owned();
        foreign.department_id = Some("dept-other".to_owned());
        let stub = ItemStub {
            items: vec![asset("asset-direct", "tool"), descendant, foreign],
            nodes: vec![
                NodeOption {
                    id: "branch-1".into(),
                    kind: "branch".into(),
                    display_name: "Branch".into(),
                    branch_id: None,
                },
                NodeOption {
                    id: "dept-9".into(),
                    kind: "department".into(),
                    display_name: "Dept".into(),
                    branch_id: Some("branch-1".into()),
                },
                NodeOption {
                    id: "dept-other".into(),
                    kind: "department".into(),
                    display_name: "Other".into(),
                    branch_id: Some("branch-2".into()),
                },
            ],
            calls: calls.clone(),
        };
        let filter = AssetRegisterFilter::new("", "", "", "branch-1").unwrap();
        let value = load_workspace(&stub, actor(), filter).await.unwrap();
        assert_eq!(
            value
                .items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["asset-direct", "asset-desc"]
        );
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}
