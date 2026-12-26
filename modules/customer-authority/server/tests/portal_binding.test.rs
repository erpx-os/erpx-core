//! Pinned public-contract tests for the native portal binding scope/facts,
//! withdraw-proof and purchase-gate port.
use erpx_customer_authority_server::public::owner_read::{
    GD_PORTAL_BINDING_VERSION, RD_PORTAL_BINDING_FACTS_EXTERNAL, RD_PORTAL_BINDING_FACTS_STAFF,
    RD_PORTAL_BINDING_SCOPE, RD_PORTAL_IDENTITY_CURRENT, RD_PORTAL_PURCHASE_HISTORY,
    RD_PORTAL_PURCHASE_NEW_WORK, RD_PORTAL_PURCHASE_SETTLE_EXISTING, RD_PORTAL_RELEASE_ALLOWED,
    RD_PORTAL_WITHDRAW_LINK, guard_statement, read_statement,
};
use erpx_customer_authority_server::public::portal_binding::{
    BindingFactsQuery, BindingScopeQuery, PortalAttachmentWithdrawProof, PortalBindingBackend,
    PortalBindingFacts, PortalBindingFuture, PortalBindingReply, PortalBindingRequest,
    PortalBindingScope, PortalBindingSource, PortalBindingTarget, PortalPurchaseMode,
    PortalPurchasePurpose, WithdrawActor, WithdrawLink, customer_portal_purchase_allowed,
    portal_attachment_withdraw_proof, portal_binding_router, portal_binding_version_current,
    portal_release_allowed, read_portal_binding_facts, read_portal_binding_scope,
};
use std::sync::Arc;

#[derive(Clone)]
struct Fake {
    scope: Option<PortalBindingScope>,
    facts: Option<PortalBindingFacts>,
    link: Option<WithdrawLink>,
    identity: bool,
    purchase: bool,
    release: bool,
    version_current: bool,
    calls: Vec<&'static str>,
    user: String,
    email: String,
    binding: String,
    company: String,
    link_id: String,
}

impl Default for Fake {
    fn default() -> Self {
        Self {
            scope: None,
            facts: None,
            link: None,
            identity: false,
            purchase: false,
            release: false,
            version_current: false,
            calls: Vec::new(),
            user: "customer-1".into(),
            email: "customer@example.invalid".into(),
            binding: "binding-1".into(),
            company: "company-1".into(),
            link_id: "link-1".into(),
        }
    }
}

impl PortalBindingSource for Fake {
    fn binding_scope<'a>(
        &'a mut self,
        query: &'a BindingScopeQuery,
    ) -> PortalBindingFuture<'a, Option<PortalBindingScope>> {
        self.calls.push("scope");
        let row = self.scope.clone().filter(|row| {
            query.binding_id == self.binding
                && query.user_id == self.user
                && query.email == self.email
                && row.id == self.binding
        });
        Box::pin(async move { Ok(row) })
    }
    fn binding_facts<'a>(
        &'a mut self,
        query: &'a BindingFactsQuery,
    ) -> PortalBindingFuture<'a, Option<PortalBindingFacts>> {
        self.calls.push("facts");
        let row = self.facts.clone().filter(|row| match query {
            BindingFactsQuery::Staff {
                binding_id,
                company_id,
            } => binding_id == &self.binding && row.company_id == *company_id,
            BindingFactsQuery::External {
                user_id,
                email,
                binding_id,
                company_id,
                ..
            } => {
                user_id == &self.user
                    && email == &self.email
                    && binding_id == &self.binding
                    && row.company_id == *company_id
            }
        });
        Box::pin(async move { Ok(row) })
    }
    fn withdraw_link<'a>(
        &'a mut self,
        company_id: &'a str,
        link_id: &'a str,
    ) -> PortalBindingFuture<'a, Option<WithdrawLink>> {
        self.calls.push("link");
        let row = self
            .link
            .clone()
            .filter(|row| row.company_id == company_id && link_id == self.link_id.as_str());
        Box::pin(async move { Ok(row) })
    }
    fn identity_current<'a>(
        &'a mut self,
        binding_id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
        email: &'a str,
    ) -> PortalBindingFuture<'a, bool> {
        self.calls.push("identity");
        let value = self.identity
            && binding_id == self.binding.as_str()
            && company_id == self.company.as_str()
            && user_id == self.user.as_str()
            && email == self.email.as_str();
        Box::pin(async move { Ok(value) })
    }
    fn purchase_allowed_read<'a>(
        &'a mut self,
        _: &'a str,
        company_id: &'a str,
    ) -> PortalBindingFuture<'a, bool> {
        self.calls.push("purchase");
        let value = self.purchase && company_id == self.company.as_str();
        Box::pin(async move { Ok(value) })
    }
    fn release_allowed<'a>(&'a mut self, company_id: &'a str) -> PortalBindingFuture<'a, bool> {
        self.calls.push("release");
        let value = self.release && company_id == self.company.as_str();
        Box::pin(async move { Ok(value) })
    }
    fn binding_version_current<'a>(
        &'a mut self,
        binding_id: &'a str,
        company_id: &'a str,
        _: i64,
    ) -> PortalBindingFuture<'a, bool> {
        self.calls.push("version");
        let value = self.version_current
            && binding_id == self.binding.as_str()
            && company_id == self.company.as_str();
        Box::pin(async move { Ok(value) })
    }
}

fn scope_row() -> PortalBindingScope {
    PortalBindingScope {
        id: "binding-1".into(),
        company_id: "company-1".into(),
        branch_id: None,
        department_id: Some("department-1".into()),
        version: 3,
    }
}

fn scope_query() -> BindingScopeQuery {
    BindingScopeQuery {
        user_id: "customer-1".into(),
        email: "Customer@Example.Invalid".into(),
        binding_id: "binding-1".into(),
        now: 1000,
    }
}

fn actor() -> WithdrawActor {
    WithdrawActor {
        user_id: "customer-1".into(),
        email: "customer@example.invalid".into(),
        holding_id: "holding-1".into(),
        company_id: "company-1".into(),
        assignment_id: "customer-portal:binding-1".into(),
        role: "external_customer".into(),
    }
}

fn facts_row() -> PortalBindingFacts {
    PortalBindingFacts {
        company_id: "company-1".into(),
        branch_id: None,
        department_id: Some("department-1".into()),
        version: 3,
    }
}

fn bound() -> Fake {
    Fake {
        scope: Some(scope_row()),
        facts: Some(facts_row()),
        link: Some(WithdrawLink {
            set_id: "set-1".into(),
            company_id: "company-1".into(),
            binding_id: "binding-1".into(),
        }),
        identity: true,
        purchase: true,
        release: true,
        version_current: true,
        ..Fake::default()
    }
}

#[test]
fn owner_read_registry_pins_executed_kinds_and_binds() {
    for (kind, binds) in [
        (RD_PORTAL_BINDING_SCOPE, 5),
        (RD_PORTAL_BINDING_FACTS_STAFF, 2),
        (RD_PORTAL_BINDING_FACTS_EXTERNAL, 5),
        (RD_PORTAL_WITHDRAW_LINK, 3),
        (RD_PORTAL_IDENTITY_CURRENT, 5),
        (RD_PORTAL_PURCHASE_HISTORY, 1),
        (RD_PORTAL_PURCHASE_SETTLE_EXISTING, 1),
        (RD_PORTAL_PURCHASE_NEW_WORK, 1),
        (RD_PORTAL_RELEASE_ALLOWED, 1),
    ] {
        let statement = read_statement(kind).unwrap_or_else(|| panic!("{kind}"));
        assert_eq!(statement.bind_count, binds, "{kind}");
        assert!(statement.sql.starts_with("SELECT "), "{kind}");
        assert!(!statement.sql.contains('?'), "{kind} is $n form");
    }
    assert_eq!(
        PortalPurchasePurpose::History.kind(),
        RD_PORTAL_PURCHASE_HISTORY
    );
    assert_eq!(
        PortalPurchasePurpose::SettleExisting.kind(),
        RD_PORTAL_PURCHASE_SETTLE_EXISTING
    );
    assert_eq!(
        PortalPurchasePurpose::NewWork.kind(),
        RD_PORTAL_PURCHASE_NEW_WORK
    );
    let guard = guard_statement(GD_PORTAL_BINDING_VERSION).unwrap();
    assert_eq!(guard.bind_count, 3);
    assert!(guard
        .condition
        .contains("status='approved' AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint"));
}

#[test]
fn wire_shapes_match_retained_ts_projections() {
    let scope = scope_row().wire();
    assert_eq!(scope.as_object().unwrap().len(), 5);
    assert_eq!(scope["company_id"], "company-1");
    assert!(scope["branch_id"].is_null());
    let facts = PortalBindingFacts {
        company_id: "company-1".into(),
        branch_id: Some("branch-1".into()),
        department_id: None,
        version: 3,
    }
    .wire();
    assert_eq!(facts.as_object().unwrap().len(), 4);
    let proof = PortalAttachmentWithdrawProof {
        user_id: "customer-1".into(),
        email: "customer@example.invalid".into(),
        holding_id: "holding-1".into(),
        company_id: "company-1".into(),
        assignment_id: "customer-portal:binding-1".into(),
        binding_id: "binding-1".into(),
        link_id: "link-1".into(),
        set_id: "set-1".into(),
        target_type: "customer_access_binding".into(),
        target_id: "binding-1".into(),
    }
    .wire();
    assert_eq!(proof.as_object().unwrap().len(), 11);
    assert_eq!(proof["kind"], "customer-portal");
    assert_eq!(proof["targetId"], proof["bindingId"]);
}

#[tokio::test]
async fn purchase_gate_order_is_disabled_release_shadow_enforced() {
    let mut fake = Fake::default();
    assert!(
        customer_portal_purchase_allowed(
            &mut fake,
            PortalPurchaseMode::Disabled,
            "company-1",
            PortalPurchasePurpose::History,
        )
        .await
        .unwrap()
    );
    assert!(fake.calls.is_empty(), "disabled touches no source");

    let mut fake = Fake {
        release: false,
        ..Fake::default()
    };
    assert!(
        !customer_portal_purchase_allowed(
            &mut fake,
            PortalPurchaseMode::Shadow,
            "company-1",
            PortalPurchasePurpose::NewWork,
        )
        .await
        .unwrap()
    );
    assert_eq!(fake.calls, ["release"]);

    let mut fake = Fake {
        release: true,
        purchase: true,
        ..Fake::default()
    };
    assert!(
        customer_portal_purchase_allowed(
            &mut fake,
            PortalPurchaseMode::Enforced,
            "company-1",
            PortalPurchasePurpose::SettleExisting,
        )
        .await
        .unwrap()
    );
    assert_eq!(fake.calls, ["release", "purchase"]);
    assert!(portal_release_allowed(&mut fake, "company-1").await.unwrap());
    assert_eq!(
        portal_release_allowed(&mut fake, "").await.unwrap_err().code,
        "CUSTOMER_PORTAL_BINDING_INVALID"
    );
}

#[tokio::test]
async fn scope_and_facts_return_none_without_purchase() {
    let mut fake = Fake {
        scope: Some(scope_row()),
        release: true,
        purchase: false,
        ..Fake::default()
    };
    assert!(
        read_portal_binding_scope(&mut fake, PortalPurchaseMode::Enforced, scope_query())
            .await
            .unwrap()
            .is_none()
    );

    let mut fake = Fake {
        facts: Some(PortalBindingFacts {
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            version: 1,
        }),
        ..Fake::default()
    };
    let facts = read_portal_binding_facts(
        &mut fake,
        PortalPurchaseMode::Disabled,
        BindingFactsQuery::External {
            user_id: "customer-1".into(),
            email: "customer@example.invalid".into(),
            binding_id: "binding-1".into(),
            company_id: "company-1".into(),
            now: 1,
        },
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(facts.company_id, "company-1");
    assert_eq!(fake.calls, ["facts"], "disabled mode skips the gate reads");

    let mut fake = Fake {
        version_current: true,
        ..Fake::default()
    };
    assert!(
        portal_binding_version_current(&mut fake, "binding-1", "company-1", 3)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn bound_customer_authorized_scope_facts_and_withdraw() {
    let mut fake = bound();
    let row = read_portal_binding_scope(&mut fake, PortalPurchaseMode::Enforced, scope_query())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row, scope_row());
    assert_eq!(fake.calls, ["scope", "release", "purchase"]);

    let mut fake = bound();
    let facts = read_portal_binding_facts(
        &mut fake,
        PortalPurchaseMode::Enforced,
        BindingFactsQuery::External {
            user_id: "customer-1".into(),
            email: "customer@example.invalid".into(),
            binding_id: "binding-1".into(),
            company_id: "company-1".into(),
            now: 1000,
        },
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(facts, facts_row());
    assert_eq!(fake.calls, ["facts", "release", "purchase"]);

    let mut fake = bound();
    assert_eq!(
        read_portal_binding_facts(
            &mut fake,
            PortalPurchaseMode::Enforced,
            BindingFactsQuery::Staff {
                binding_id: "binding-1".into(),
                company_id: "company-1".into(),
            },
        )
        .await
        .unwrap(),
        Some(facts_row())
    );

    let mut fake = bound();
    let proof = portal_attachment_withdraw_proof(&mut fake, actor(), "link-1")
        .await
        .unwrap();
    assert_eq!(proof.company_id, "company-1");
    assert_eq!(proof.binding_id, "binding-1");
    assert_eq!(proof.assignment_id, "customer-portal:binding-1");
    assert_eq!(fake.calls, ["link", "identity"]);
}

#[tokio::test]
async fn bound_customer_cross_org_denied() {
    let mut fake = bound();
    let foreign = BindingScopeQuery {
        user_id: "customer-9".into(),
        email: "customer-9@example.invalid".into(),
        binding_id: "binding-1".into(),
        now: 1000,
    };
    assert!(
        read_portal_binding_scope(&mut fake, PortalPurchaseMode::Enforced, foreign)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(fake.calls, ["scope"]);

    let mut fake = bound();
    let mut foreign = scope_query();
    foreign.binding_id = "binding-9".into();
    assert!(
        read_portal_binding_scope(&mut fake, PortalPurchaseMode::Enforced, foreign)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(fake.calls, ["scope"]);

    let mut fake = bound();
    assert!(
        read_portal_binding_facts(
            &mut fake,
            PortalPurchaseMode::Enforced,
            BindingFactsQuery::External {
                user_id: "customer-1".into(),
                email: "customer@example.invalid".into(),
                binding_id: "binding-1".into(),
                company_id: "company-2".into(),
                now: 1000,
            },
        )
        .await
        .unwrap()
        .is_none()
    );
    assert_eq!(fake.calls, ["facts"]);

    let mut fake = bound();
    assert!(
        read_portal_binding_facts(
            &mut fake,
            PortalPurchaseMode::Enforced,
            BindingFactsQuery::Staff {
                binding_id: "binding-1".into(),
                company_id: "company-2".into(),
            },
        )
        .await
        .unwrap()
        .is_none()
    );
    assert_eq!(fake.calls, ["facts"]);

    let mut fake = bound();
    assert!(
        !customer_portal_purchase_allowed(
            &mut fake,
            PortalPurchaseMode::Enforced,
            "company-2",
            PortalPurchasePurpose::History,
        )
        .await
        .unwrap()
    );
    assert_eq!(fake.calls, ["release"]);

    let mut fake = bound();
    let mut foreign = actor();
    foreign.company_id = "company-2".into();
    assert_eq!(
        portal_attachment_withdraw_proof(&mut fake, foreign, "link-1")
            .await
            .unwrap_err()
            .code,
        "ATTACHMENT_LINK_NOT_FOUND"
    );
    assert_eq!(fake.calls, ["link"]);
}

#[tokio::test]
async fn withdraw_proof_never_trusts_the_submitted_link_alone() {
    let link = WithdrawLink {
        set_id: "set-1".into(),
        company_id: "company-1".into(),
        binding_id: "binding-1".into(),
    };
    let mut fake = Fake {
        link: Some(link),
        identity: true,
        ..Fake::default()
    };
    let proof = portal_attachment_withdraw_proof(&mut fake, actor(), "link-1")
        .await
        .unwrap();
    assert_eq!(proof.assignment_id, "customer-portal:binding-1");
    assert_eq!(fake.calls, ["link", "identity"]);

    let mut foreign_actor = actor();
    foreign_actor.assignment_id = "customer-portal:binding-9".into();
    let mut fake = Fake {
        link: Some(WithdrawLink {
            set_id: "set-1".into(),
            company_id: "company-1".into(),
            binding_id: "binding-1".into(),
        }),
        identity: true,
        ..Fake::default()
    };
    assert_eq!(
        portal_attachment_withdraw_proof(&mut fake, foreign_actor, "link-1")
            .await
            .unwrap_err()
            .code,
        "CUSTOMER_PORTAL_ATTACHMENT_FORBIDDEN"
    );
    assert_eq!(fake.calls, ["link"], "identity is not probed after forbidden");
}

struct NullBackend;
impl PortalBindingBackend for NullBackend {
    fn execute<'a>(
        &'a self,
        _: PortalBindingRequest<'a>,
    ) -> PortalBindingFuture<'a, PortalBindingReply> {
        Box::pin(async move { Ok(PortalBindingReply::Scope(None)) })
    }
}

#[test]
fn router_configuration_fails_closed() {
    let make = |origin: &str| PortalBindingTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: origin.into(),
        backend: Arc::new(NullBackend),
    };
    assert!(portal_binding_router(vec![make("https://acme.example.test")]).is_ok());
    assert!(portal_binding_router(vec![
        make("https://acme.example.test"),
        make("https://acme.example.test"),
    ])
    .is_err());
    assert!(portal_binding_router(vec![make("http://acme.example.test")]).is_err());
    assert!(portal_binding_router(vec![make("https://acme.example.test:8443")]).is_err());
}
