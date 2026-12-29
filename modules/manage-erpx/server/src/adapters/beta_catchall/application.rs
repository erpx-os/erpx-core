//! Application ports for the retained beta catch-all paths.
//!
//! No SQL lives here. The Postgres adapter owns the manage_erpx facts;
//! files/reports/billing stay behind composition-supplied ports because
//! those rows are owned by the files, collaboration and billing crates.
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type BetaCatchallFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;
pub type BetaFilesPortFuture<'a> = BetaCatchallFuture<'a, Value>;
pub type BetaReportsPortFuture<'a> = BetaCatchallFuture<'a, Value>;
pub type BetaBillingPortFuture<'a> = BetaCatchallFuture<'a, Value>;

/// Files-owner storage fact (`{bytes}` row or null), Company-scoped.
pub trait BetaFilesPort: Send + Sync {
    fn storage<'a>(&'a self, company: &'a str) -> BetaFilesPortFuture<'a>;
}

/// Collaboration-owner moderation reports fact, Company-scoped.
pub trait BetaReportsPort: Send + Sync {
    fn reports<'a>(&'a self, company: &'a str) -> BetaReportsPortFuture<'a>;
}

/// Billing-owner status fact, Holding-scoped (`null` when no row exists).
pub trait BetaBillingPort: Send + Sync {
    fn billing_status<'a>(&'a self, holding_id: &'a str) -> BetaBillingPortFuture<'a>;
}

/// Billing-owner Stripe link port (TS `billingLink` in
/// `application/beta-billing.ts`). Composition binds it from the billing
/// crate: the Stripe secret, customer retention and transport never
/// enter this crate, and composition resolves the actor email (TS
/// `actor.email`, which the owner router does not carry) from the
/// Company/user pair. Only `portal` reaches this port; `checkout` is
/// refused owner-locally with `LEGACY_CHECKOUT_DISABLED` before any
/// port call, mirroring the billing owner's first statement.
pub trait BetaBillingLinkPort: Send + Sync {
    fn billing_link<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        holding_id: &'a str,
        slug: &'a str,
        action: &'a str,
    ) -> BetaCatchallFuture<'a, Value>;
}

/// Token material for one invitation. The raw token derives from the
/// `BETTER_AUTH_SECRET` (TS `invitationToken` in `beta-api.ts`), so
/// composition owns both values: the stored `sha256` hex of the token
/// (TS `ports.hash(token)`) and the browser join URL carrying the raw
/// token (TS `invitationUrl`). The secret never enters this crate.
#[derive(Clone, Debug)]
pub struct BetaInvitationMaterial {
    pub token_hash: String,
    pub url: String,
}

/// Identity IAM port for the invitation transaction (TS `iamCommand` +
/// `validateIamGrant` + `proposeIamReview` in `beta-team.ts`). `validate`
/// runs before the invitation insert and `review` after it, mirroring
/// the TS order inside the IAM transaction; the returned review value
/// becomes the response body with `invitationId` merged over it.
pub trait BetaInvitationIamPort: Send + Sync {
    fn validate<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        invitation_id: &'a str,
        email: &'a str,
        branch_id: &'a str,
        role: &'a str,
    ) -> BetaCatchallFuture<'a, ()>;
    fn review<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        invitation_id: &'a str,
        email: &'a str,
        branch_id: &'a str,
        role: &'a str,
    ) -> BetaCatchallFuture<'a, Value>;
}

/// Invitation mail port. `join_material` mints the token hash and join
/// URL for one idempotency key; `send_invitation` delivers the join
/// email (TS `sendBetaEmail` with subject `Join {holdingName} on ERPX`
/// and delivery key `beta-invite-{holdingId}-{key}`, both built by
/// composition from its Holding registry and environment).
pub trait BetaInvitationMailPort: Send + Sync {
    fn join_material<'a>(
        &'a self,
        holding_id: &'a str,
        slug: &'a str,
        key: &'a str,
    ) -> BetaCatchallFuture<'a, BetaInvitationMaterial>;
    fn send_invitation<'a>(
        &'a self,
        to: &'a str,
        url: &'a str,
        key: &'a str,
        holding_id: &'a str,
        slug: &'a str,
    ) -> BetaCatchallFuture<'a, ()>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BetaInvitationRequest<'a> {
    pub company: &'a str,
    pub user: &'a str,
    pub holding_id: &'a str,
    pub holding_slug: &'a str,
    pub key: &'a str,
    pub email: &'a str,
    pub branch_id: &'a str,
    pub role: &'a str,
    pub now_ms: i64,
}

/// Owner backend for the browser paths. `settings` returns the fully
/// assembled TS `data` object; `insert_feedback` stores one feedback row
/// under the idempotency key and returns the key (`{id}` on the wire);
/// `create_branch` / `create_invitation` / `revoke_member` return the
/// TS command results verbatim (`{id}`, review + `invitationId`, `{id}`).
pub trait BetaCatchallBackend: Send + Sync {
    fn ensure_holding_owner<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        now_ms: i64,
    ) -> BetaCatchallFuture<'a, ()>;
    fn settings<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        holding_id: &'a str,
        month: &'a str,
    ) -> BetaCatchallFuture<'a, Value>;
    fn insert_feedback<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        key: &'a str,
        body: &'a str,
        now_ms: i64,
    ) -> BetaCatchallFuture<'a, String>;
    /// TS `addBetaBranch` result `{id}` with `id = branch-{key}`.
    fn create_branch<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        key: &'a str,
        name: &'a str,
    ) -> BetaCatchallFuture<'a, Value>;
    /// TS `inviteMember` result: the IAM review value with
    /// `invitationId` (`invite-{key}`) merged over it.
    fn create_invitation<'a>(
        &'a self,
        invitation: BetaInvitationRequest<'a>,
    ) -> BetaCatchallFuture<'a, Value>;
    /// TS commit `beta.member.revoke` result `{id: user}`.
    fn revoke_member<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        key: &'a str,
        target: &'a str,
        now_ms: i64,
    ) -> BetaCatchallFuture<'a, Value>;
    /// TS `billingLink` result `{url, testMode}` for `portal`;
    /// `checkout` fails with `LEGACY_CHECKOUT_DISABLED`.
    fn create_billing_link<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        holding_id: &'a str,
        slug: &'a str,
        action: &'a str,
    ) -> BetaCatchallFuture<'a, Value>;
}
