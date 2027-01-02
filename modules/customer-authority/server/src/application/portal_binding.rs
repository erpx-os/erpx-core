//! Portal binding scope/facts/withdraw-proof use cases.
//!
//! The caller supplies a source port; this layer owns validation, the
//! purchase/release gate order of the retained TypeScript handlers and the
//! withdraw owner checks. It opens no connection and executes no SQL. The
//! concrete PostgreSQL source lives in `adapters`.
use crate::domain::portal_binding::{
    BindingFactsQuery, BindingScopeQuery, PortalAttachmentWithdrawProof, PortalBindingFacts,
    PortalBindingScope, PortalPurchaseMode, PortalPurchasePurpose, WithdrawActor, WithdrawLink,
    changed, invalid, link_not_found, require_owner, validate_company,
};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;

pub type PortalBindingFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner port for the fixed caller-unit reads. Every method executes on the
/// same caller-owned connection so a scope read and its purchase gate observe
/// one snapshot.
pub trait PortalBindingSource {
    fn binding_scope<'a>(
        &'a mut self,
        query: &'a BindingScopeQuery,
    ) -> PortalBindingFuture<'a, Option<PortalBindingScope>>;

    fn binding_facts<'a>(
        &'a mut self,
        query: &'a BindingFactsQuery,
    ) -> PortalBindingFuture<'a, Option<PortalBindingFacts>>;

    fn withdraw_link<'a>(
        &'a mut self,
        company_id: &'a str,
        link_id: &'a str,
    ) -> PortalBindingFuture<'a, Option<WithdrawLink>>;

    fn identity_current<'a>(
        &'a mut self,
        binding_id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
        email: &'a str,
    ) -> PortalBindingFuture<'a, bool>;

    fn purchase_allowed_read<'a>(
        &'a mut self,
        kind: &'a str,
        company_id: &'a str,
    ) -> PortalBindingFuture<'a, bool>;

    fn release_allowed<'a>(&'a mut self, company_id: &'a str) -> PortalBindingFuture<'a, bool>;

    fn binding_version_current<'a>(
        &'a mut self,
        binding_id: &'a str,
        company_id: &'a str,
        version: i64,
    ) -> PortalBindingFuture<'a, bool>;
}

/// Retained `portalReleaseAllowed`: the owner release read for one Company.
pub async fn portal_release_allowed<S: PortalBindingSource + ?Sized>(
    source: &mut S,
    company_id: &str,
) -> Result<bool, BusinessError> {
    validate_company(company_id)?;
    source.release_allowed(company_id).await
}

/// Retained `customerPortalPurchaseAllowed`, in its exact order: `disabled`
/// allows without a query, a closed release gate refuses, `shadow` keeps the
/// release gate only, and `enforced` additionally reads the fixed capability
/// statement for the purpose.
pub async fn customer_portal_purchase_allowed<S: PortalBindingSource + ?Sized>(
    source: &mut S,
    mode: PortalPurchaseMode,
    company_id: &str,
    purpose: PortalPurchasePurpose,
) -> Result<bool, BusinessError> {
    validate_company(company_id)?;
    if mode == PortalPurchaseMode::Disabled {
        return Ok(true);
    }
    if !portal_release_allowed(source, company_id).await? {
        return Ok(false);
    }
    if mode == PortalPurchaseMode::Shadow {
        return Ok(true);
    }
    source
        .purchase_allowed_read(purpose.kind(), company_id)
        .await
}

/// Retained `readCustomerPortalBindingScope`: the scoped row only when the
/// `history` purchase gate allows it for the row's own Company.
pub async fn read_portal_binding_scope<S: PortalBindingSource + ?Sized>(
    source: &mut S,
    mode: PortalPurchaseMode,
    query: BindingScopeQuery,
) -> Result<Option<PortalBindingScope>, BusinessError> {
    let query = query.validate()?;
    let Some(row) = source.binding_scope(&query).await? else {
        return Ok(None);
    };
    if customer_portal_purchase_allowed(
        source,
        mode,
        &row.company_id,
        PortalPurchasePurpose::History,
    )
    .await?
    {
        Ok(Some(row))
    } else {
        Ok(None)
    }
}

/// Retained `attachments-portal-facts.ts:readPortalBinding`: staff or external
/// facts only when the `history` purchase gate allows the row's Company.
pub async fn read_portal_binding_facts<S: PortalBindingSource + ?Sized>(
    source: &mut S,
    mode: PortalPurchaseMode,
    query: BindingFactsQuery,
) -> Result<Option<PortalBindingFacts>, BusinessError> {
    let query = query.validate()?;
    let Some(row) = source.binding_facts(&query).await? else {
        return Ok(None);
    };
    if customer_portal_purchase_allowed(
        source,
        mode,
        &row.company_id,
        PortalPurchasePurpose::History,
    )
    .await?
    {
        Ok(Some(row))
    } else {
        Ok(None)
    }
}

/// Retained `attachments-portal-facts.ts:versionGuard` as an executable
/// question: the approved, unexpired binding still carries this version.
pub async fn portal_binding_version_current<S: PortalBindingSource + ?Sized>(
    source: &mut S,
    binding_id: &str,
    company_id: &str,
    version: i64,
) -> Result<bool, BusinessError> {
    validate_company(company_id)?;
    if binding_id.is_empty() || binding_id.chars().count() > 200 || version < 0 {
        return Err(invalid());
    }
    source
        .binding_version_current(binding_id, company_id, version)
        .await
}

/// Retained `portalAttachmentWithdrawProof`: resolve the Files link to its
/// customer binding, prove the verified external owner, then re-prove the
/// binding is still current. A missing link and a foreign link are one 404.
pub async fn portal_attachment_withdraw_proof<S: PortalBindingSource + ?Sized>(
    source: &mut S,
    actor: WithdrawActor,
    link_id: &str,
) -> Result<PortalAttachmentWithdrawProof, BusinessError> {
    actor.validate()?;
    if link_id.is_empty() || link_id.chars().count() > 200 {
        return Err(invalid());
    }
    let row = source
        .withdraw_link(&actor.company_id, link_id)
        .await?
        .ok_or_else(link_not_found)?;
    let assignment_id = require_owner(&actor, &row)?;
    let email = actor.email.trim().to_ascii_lowercase();
    if !source
        .identity_current(&row.binding_id, &actor.company_id, &actor.user_id, &email)
        .await?
    {
        return Err(changed());
    }
    Ok(PortalAttachmentWithdrawProof {
        user_id: actor.user_id,
        email: actor.email,
        holding_id: actor.holding_id,
        company_id: actor.company_id,
        assignment_id,
        binding_id: row.binding_id.clone(),
        link_id: link_id.to_owned(),
        set_id: row.set_id,
        target_type: crate::domain::portal_binding::TARGET_TYPE.to_owned(),
        target_id: row.binding_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[derive(Default, Clone)]
    struct Fake {
        scope: Option<PortalBindingScope>,
        facts: Option<PortalBindingFacts>,
        link: Option<WithdrawLink>,
        identity: bool,
        purchase: bool,
        release: bool,
        version_current: bool,
        calls: Vec<&'static str>,
        kinds: VecDeque<bool>,
    }

    impl Fake {
        fn scope_row() -> PortalBindingScope {
            PortalBindingScope {
                id: "binding-1".into(),
                company_id: "company-1".into(),
                branch_id: None,
                department_id: None,
                version: 3,
            }
        }
        fn actor() -> WithdrawActor {
            WithdrawActor {
                user_id: "customer-1".into(),
                email: "Customer@Example.Invalid".into(),
                holding_id: "holding-1".into(),
                company_id: "company-1".into(),
                assignment_id: "customer-portal:binding-1".into(),
                role: "external_customer".into(),
            }
        }
        fn scope_query() -> BindingScopeQuery {
            BindingScopeQuery {
                user_id: "customer-1".into(),
                email: "customer@example.invalid".into(),
                binding_id: "binding-1".into(),
                now: 1000,
            }
        }
    }

    impl PortalBindingSource for Fake {
        fn binding_scope<'a>(
            &'a mut self,
            _: &'a BindingScopeQuery,
        ) -> PortalBindingFuture<'a, Option<PortalBindingScope>> {
            self.calls.push("scope");
            let row = self.scope.clone();
            Box::pin(async move { Ok(row) })
        }
        fn binding_facts<'a>(
            &'a mut self,
            _: &'a BindingFactsQuery,
        ) -> PortalBindingFuture<'a, Option<PortalBindingFacts>> {
            self.calls.push("facts");
            let row = self.facts.clone();
            Box::pin(async move { Ok(row) })
        }
        fn withdraw_link<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
        ) -> PortalBindingFuture<'a, Option<WithdrawLink>> {
            self.calls.push("link");
            let row = self.link.clone();
            Box::pin(async move { Ok(row) })
        }
        fn identity_current<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PortalBindingFuture<'a, bool> {
            self.calls.push("identity");
            let value = self.identity;
            Box::pin(async move { Ok(value) })
        }
        fn purchase_allowed_read<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
        ) -> PortalBindingFuture<'a, bool> {
            self.calls.push("purchase");
            let value = self.kinds.pop_front().unwrap_or(self.purchase);
            Box::pin(async move { Ok(value) })
        }
        fn release_allowed<'a>(&'a mut self, _: &'a str) -> PortalBindingFuture<'a, bool> {
            self.calls.push("release");
            let value = self.release;
            Box::pin(async move { Ok(value) })
        }
        fn binding_version_current<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
            _: i64,
        ) -> PortalBindingFuture<'a, bool> {
            self.calls.push("version");
            let value = self.version_current;
            Box::pin(async move { Ok(value) })
        }
    }

    #[tokio::test]
    async fn scope_requires_purchase_history_in_enforced_mode() {
        let mut fake = Fake {
            scope: Some(Fake::scope_row()),
            release: true,
            purchase: true,
            ..Fake::default()
        };
        let row =
            read_portal_binding_scope(&mut fake, PortalPurchaseMode::Enforced, Fake::scope_query())
                .await
                .unwrap();
        assert_eq!(row.unwrap().company_id, "company-1");
        assert_eq!(fake.calls, ["scope", "release", "purchase"]);

        let mut denied = Fake {
            scope: Some(Fake::scope_row()),
            release: true,
            purchase: false,
            ..Fake::default()
        };
        assert!(
            read_portal_binding_scope(
                &mut denied,
                PortalPurchaseMode::Enforced,
                Fake::scope_query(),
            )
            .await
            .unwrap()
            .is_none()
        );
    }

    #[tokio::test]
    async fn disabled_mode_skips_gate_reads_and_shadow_keeps_release_only() {
        let mut disabled = Fake {
            scope: Some(Fake::scope_row()),
            ..Fake::default()
        };
        assert!(
            read_portal_binding_scope(
                &mut disabled,
                PortalPurchaseMode::Disabled,
                Fake::scope_query(),
            )
            .await
            .unwrap()
            .is_some()
        );
        assert_eq!(disabled.calls, ["scope"]);

        let mut shadow = Fake {
            scope: Some(Fake::scope_row()),
            release: false,
            ..Fake::default()
        };
        assert!(
            read_portal_binding_scope(
                &mut shadow,
                PortalPurchaseMode::Shadow,
                Fake::scope_query(),
            )
            .await
            .unwrap()
            .is_none()
        );
        assert_eq!(shadow.calls, ["scope", "release"]);
    }

    #[tokio::test]
    async fn facts_and_version_use_the_same_gate() {
        let mut fake = Fake {
            facts: Some(PortalBindingFacts {
                company_id: "company-1".into(),
                branch_id: Some("branch-1".into()),
                department_id: None,
                version: 2,
            }),
            version_current: true,
            ..Fake::default()
        };
        let facts = read_portal_binding_facts(
            &mut fake,
            PortalPurchaseMode::Disabled,
            BindingFactsQuery::Staff {
                binding_id: "binding-1".into(),
                company_id: "company-1".into(),
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(facts.version, 2);
        assert!(
            portal_binding_version_current(&mut fake, "binding-1", "company-1", 2)
                .await
                .unwrap()
        );
        assert_eq!(
            portal_binding_version_current(&mut fake, "binding-1", "company-1", -1)
                .await
                .unwrap_err()
                .code,
            "CUSTOMER_PORTAL_BINDING_INVALID"
        );
    }

    #[tokio::test]
    async fn withdraw_proof_pins_not_found_forbidden_and_changed() {
        let mut missing = Fake::default();
        assert_eq!(
            portal_attachment_withdraw_proof(&mut missing, Fake::actor(), "link-1")
                .await
                .unwrap_err()
                .code,
            "ATTACHMENT_LINK_NOT_FOUND"
        );

        let mut stale = Fake {
            link: Some(WithdrawLink {
                set_id: "set-1".into(),
                company_id: "company-1".into(),
                binding_id: "binding-1".into(),
            }),
            identity: false,
            ..Fake::default()
        };
        assert_eq!(
            portal_attachment_withdraw_proof(&mut stale, Fake::actor(), "link-1")
                .await
                .unwrap_err()
                .code,
            "CUSTOMER_PORTAL_ATTACHMENT_CHANGED"
        );

        let mut ok = Fake {
            identity: true,
            ..stale.clone()
        };
        ok.identity = true;
        let proof = portal_attachment_withdraw_proof(&mut ok, Fake::actor(), "link-1")
            .await
            .unwrap();
        assert_eq!(proof.target_type, "customer_access_binding");
        assert_eq!(proof.target_id, "binding-1");
        assert_eq!(proof.wire()["kind"], "customer-portal");
        assert_eq!(proof.wire()["holdingId"], "holding-1");
    }
}
