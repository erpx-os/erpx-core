//! Owner command application for the three exact media-publication command
//! routes. Validation and authority decisions are pure; every statement is
//! executed by the SQLx store behind `PublicationCommandStore`.

use std::{future::Future, pin::Pin};

use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

use crate::domain::attachment_policy::ATTACHMENT_POLICY_REGISTRY;

use super::domain::OrderInput;

pub type CommandFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct CommandContext {
    pub company: String,
    pub user: String,
    pub holding_id: String,
    pub assignment_id: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub modules: Vec<String>,
    pub permissions: Vec<String>,
    pub key: String,
    pub now: i64,
}

#[derive(Clone, Debug)]
pub struct CommandTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

/// TS `authorizeTarget` operations the publication commands use.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandOperation {
    Publish,
    Revoke,
    RevokeHistory,
}

/// Owner target-authorization port (`authorizeTarget`). `Err` carries the
/// retained dispatcher error unchanged; composition adapts the dispatcher
/// here. The Pg store holds the wired port; unwired stores default to
/// allowing, preserving the pre-existing mount behavior until the lead
/// wires the dispatcher-backed port.
pub trait PublicationCommandAuthorize: Send + Sync {
    fn authorize<'a>(
        &'a self,
        ctx: &'a CommandContext,
        target_type: &'a str,
        target_id: &'a str,
        operation: CommandOperation,
    ) -> CommandFuture<'a, ()>;
}

/// No-op authorizer for stores mounted without a dispatcher port.
#[derive(Clone, Copy, Debug, Default)]
pub struct AllowPublicationCommands;

impl PublicationCommandAuthorize for AllowPublicationCommands {
    fn authorize<'a>(
        &'a self,
        _: &'a CommandContext,
        _: &'a str,
        _: &'a str,
        _: CommandOperation,
    ) -> CommandFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}

pub trait PublicationCommandStore: Send + Sync {
    fn reorder(&self, ctx: &CommandContext, input: &OrderInput) -> CommandFuture<'_, Value>;
    fn approve(&self, ctx: &CommandContext, id: &str) -> CommandFuture<'_, Value>;
    fn revoke(&self, ctx: &CommandContext, id: &str, reason: &str) -> CommandFuture<'_, Value>;

    /// Target authorization at the retained TS positions. Approve/revoke
    /// authorize against the source row inside the Pg store; reorder
    /// authorizes its input target here. Default allows (see port docs).
    fn authorize<'a>(
        &'a self,
        _: &'a CommandContext,
        _: &'a str,
        _: &'a str,
        _: CommandOperation,
    ) -> CommandFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}

fn target_unsupported() -> BusinessError {
    BusinessError::invalid(
        "PUBLICATION_TARGET_UNSUPPORTED",
        "This target does not publish media.",
    )
}

/// POST /media-publications/order. The registry publication gate and the
/// publish authorization run here in retained TS order
/// (`publicationTargetPolicy(..., "publish")`); the store owns the lock,
/// replay witness, version/set guards, ordinal writes and audit event in
/// one Holding unit.
pub fn reorder<'a, S: PublicationCommandStore + ?Sized>(
    store: &'a S,
    ctx: &'a CommandContext,
    input: &'a OrderInput,
) -> CommandFuture<'a, Value> {
    Box::pin(async move {
        if !ATTACHMENT_POLICY_REGISTRY
            .iter()
            .any(|policy| policy.publication && policy.target_type == input.target_type)
        {
            return Err(target_unsupported());
        }
        store
            .authorize(
                ctx,
                &input.target_type,
                &input.target_id,
                CommandOperation::Publish,
            )
            .await?;
        store.reorder(ctx, input).await
    })
}

/// POST /media-publications/{id}/approve. Row read, independent review,
/// reviewer permission, source policy and publish authorization run in
/// retained TS order inside the owner store.
pub fn approve<'a, S: PublicationCommandStore + ?Sized>(
    store: &'a S,
    ctx: &'a CommandContext,
    id: &'a str,
) -> CommandFuture<'a, Value> {
    store.approve(ctx, id)
}

/// POST /media-publications/{id}/revoke. Source policy, revoke /
/// revoke-history / publish authorization by target family, then reviewer
/// permission run in retained TS order inside the owner store.
pub fn revoke<'a, S: PublicationCommandStore + ?Sized>(
    store: &'a S,
    ctx: &'a CommandContext,
    id: &'a str,
    reason: &'a str,
) -> CommandFuture<'a, Value> {
    store.revoke(ctx, id, reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(permissions: &[&str]) -> CommandContext {
        CommandContext {
            company: "c".into(),
            user: "u".into(),
            holding_id: "h".into(),
            assignment_id: "a".into(),
            branch_slug: None,
            department_slug: None,
            modules: Vec::new(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            key: "key-12345".into(),
            now: 1,
        }
    }

    #[derive(Default)]
    struct Recording {
        calls: std::sync::Mutex<Vec<String>>,
    }

    impl PublicationCommandStore for Recording {
        fn reorder(&self, _: &CommandContext, _: &OrderInput) -> CommandFuture<'_, Value> {
            self.calls.lock().unwrap().push("reorder".into());
            Box::pin(async { Ok(Value::Null) })
        }
        fn approve(&self, _: &CommandContext, _: &str) -> CommandFuture<'_, Value> {
            self.calls.lock().unwrap().push("approve".into());
            Box::pin(async { Ok(Value::Null) })
        }
        fn revoke(&self, _: &CommandContext, _: &str, _: &str) -> CommandFuture<'_, Value> {
            self.calls.lock().unwrap().push("revoke".into());
            Box::pin(async { Ok(Value::Null) })
        }
        fn authorize<'a>(
            &'a self,
            _: &'a CommandContext,
            target_type: &'a str,
            target_id: &'a str,
            operation: CommandOperation,
        ) -> CommandFuture<'a, ()> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("authorize:{operation:?}:{target_type}:{target_id}"));
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn review_commands_delegate_permission_order_to_the_store() {
        // Retained TS order reads the row and checks independent review
        // before reviewer permission, so the application layer must not
        // pre-empt either outcome with its own permission gate.
        let store = Recording::default();
        assert!(approve(&store, &ctx(&[]), "p").await.is_ok());
        assert!(
            revoke(&store, &ctx(&["work.read"]), "p", "because")
                .await
                .is_ok()
        );
        assert_eq!(
            store.calls.lock().unwrap().as_slice(),
            ["approve", "revoke"]
        );
    }

    #[tokio::test]
    async fn reorder_gates_unpublishable_targets_before_the_store() {
        let store = Recording::default();
        let input = OrderInput {
            target_type: "leave_request".into(),
            target_id: "t-1".into(),
            expected_version: 1,
            items: vec![super::super::domain::OrderItem {
                id: "a".into(),
                ordinal: 0,
            }],
        };
        let denied = reorder(&store, &ctx(&[]), &input).await.unwrap_err();
        assert_eq!(denied.code, "PUBLICATION_TARGET_UNSUPPORTED");
        assert!(store.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn reorder_authorizes_publish_before_delegating() {
        let store = Recording::default();
        let input = OrderInput {
            target_type: "holding_brand".into(),
            target_id: "acme".into(),
            expected_version: 1,
            items: vec![super::super::domain::OrderItem {
                id: "a".into(),
                ordinal: 0,
            }],
        };
        assert!(reorder(&store, &ctx(&[]), &input).await.is_ok());
        assert_eq!(
            store.calls.lock().unwrap().as_slice(),
            ["authorize:Publish:holding_brand:acme", "reorder"]
        );
    }
}
