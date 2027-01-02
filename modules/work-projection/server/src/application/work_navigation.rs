//! Work navigation query and read-home command use cases.
//!
//! No SQL, HTTP or authority resolution lives here. The owner port executes
//! the retained SQL on one caller-owned Holding transaction; this layer only
//! validates command facts and composes the exact browser wire value.
use crate::domain::navigation_wire::canonical_envelope;
use crate::domain::work_navigation_wire::navigation_snapshot_json;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use serde_json::Value;
use std::future::Future;

/// Mirrors `workspaceBase(publicScope(actor))` for a Holding scope. All three
/// slugs are already validated by the composition gate.
pub fn navigation_workspace_base(
    holding_slug: &str,
    branch_slug: Option<&str>,
    department_slug: Option<&str>,
) -> String {
    let mut base = format!("/holdings/{holding_slug}");
    if let Some(branch) = branch_slug {
        base.push_str(&format!("/branches/{branch}"));
    }
    if let Some(department) = department_slug {
        base.push_str(&format!("/departments/{department}"));
    }
    base
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "NAVIGATION_COMMAND_INVALID",
        "Use one bounded Work navigation command.",
    )
}

/// The exact `/navigation?include=attention` read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NavigationQuery {
    pub include_attention: bool,
    pub now: TimestampMillis,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NavigationInventory {
    pub can_prepare_counts: bool,
    pub can_prepare_transfers: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NavigationRequest {
    pub beta: bool,
    pub inventory: NavigationInventory,
    pub expense_available: bool,
    pub unavailable_owner_facts: &'static [&'static str],
    pub home_unread: i64,
    pub include_attention: bool,
    pub routing_attention: bool,
}

/// Owner facts the composition gate must supply; they are never invented here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NavigationFacts<'a> {
    pub workspace_base: &'a str,
    pub beta: bool,
    pub inventory: NavigationInventory,
    pub expense_available: bool,
    /// Owner facts without a wired native port; never filled with placeholders.
    pub unavailable_owner_facts: &'static [&'static str],
    pub routing_attention: bool,
}

/// The exact `POST /navigation` `{action: "read-home"}` command.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MarkHomeReadCommand {
    pub idempotency_key: String,
    pub read_through: i64,
    pub workspace_base: String,
}

impl MarkHomeReadCommand {
    /// Validate the key used to admit one cursor update per workspace and user.
    pub fn validate(&self) -> Result<(), BusinessError> {
        let key = &self.idempotency_key;
        if !(8..=180).contains(&key.chars().count())
            || !key.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-')
            })
            || self.read_through <= 0
            || self.workspace_base.is_empty()
            || self.workspace_base.chars().count() > 120
        {
            return Err(invalid());
        }
        Ok(())
    }
}

/// Owner SQL port. Both methods run on the same caller-held transaction.
pub trait WorkNavigationPort {
    type Context;
    type Error: From<BusinessError> + Send;

    fn unread_home<'a>(
        &'a mut self,
        current: &'a Self::Context,
        workspace_base: &'a str,
        now: i64,
    ) -> impl Future<Output = Result<i64, Self::Error>> + Send + 'a;

    fn snapshot<'a>(
        &'a mut self,
        current: &'a Self::Context,
        request: NavigationRequest,
        now: TimestampMillis,
    ) -> impl Future<
        Output = Result<crate::domain::work_navigation::WorkNavigationFact, Self::Error>,
    > + Send
    + 'a;

    fn mark_home_read<'a>(
        &'a mut self,
        current: &'a Self::Context,
        command: &'a MarkHomeReadCommand,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'a;
}

/// Composes the exact `{data: NavigationSnapshot}` response from native facts.
pub async fn read_navigation<P: WorkNavigationPort>(
    port: &mut P,
    query: NavigationQuery,
    current: &P::Context,
    facts: NavigationFacts<'_>,
) -> Result<Value, P::Error> {
    let home_unread = port
        .unread_home(current, facts.workspace_base, query.now.get())
        .await?;
    let snapshot = port
        .snapshot(
            current,
            NavigationRequest {
                beta: facts.beta,
                inventory: facts.inventory,
                expense_available: facts.expense_available,
                unavailable_owner_facts: facts.unavailable_owner_facts,
                home_unread,
                include_attention: query.include_attention,
                routing_attention: facts.routing_attention,
            },
            query.now,
        )
        .await?;
    Ok(canonical_envelope(navigation_snapshot_json(
        &snapshot,
        query.now.get(),
    )))
}

/// Marks the Home cursor once and returns the same `{data: {home}}` envelope as
/// the retained route's read-after-write count.
pub async fn mark_home_read<P: WorkNavigationPort>(
    port: &mut P,
    command: &MarkHomeReadCommand,
    current: &P::Context,
    now: TimestampMillis,
) -> Result<Value, P::Error> {
    command.validate().map_err(P::Error::from)?;
    port.mark_home_read(current, command).await?;
    let home = port
        .unread_home(current, &command.workspace_base, now.get())
        .await?;
    Ok(canonical_envelope(serde_json::json!({"home": home})))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command() -> MarkHomeReadCommand {
        MarkHomeReadCommand {
            idempotency_key: "work:home:read:1".into(),
            read_through: 1_700_000_000_000,
            workspace_base: "/holdings/acme".into(),
        }
    }

    #[test]
    fn command_key_and_cursor_are_bounded() {
        assert!(command().validate().is_ok());
        let mut bad = command();
        bad.idempotency_key.clear();
        assert!(bad.validate().is_err());
        let mut bad = command();
        bad.read_through = 0;
        assert!(bad.validate().is_err());
    }

    #[test]
    fn workspace_base_matches_the_retained_scope_path() {
        assert_eq!(
            navigation_workspace_base("acme", None, None),
            "/holdings/acme"
        );
        assert_eq!(
            navigation_workspace_base("acme", Some("bangkok"), Some("sales")),
            "/holdings/acme/branches/bangkok/departments/sales"
        );
    }
}
