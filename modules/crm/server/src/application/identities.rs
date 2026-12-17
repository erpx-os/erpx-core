use crate::domain::identities::{
    CrmIdentitiesActor, CrmIdentitiesSource, CrmIdentitiesView, IdentityAccountRow,
    IdentityContactRow, IdentityCustomerRow, IdentityGuestLinkRow, validate_identities,
};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use std::future::Future;
use std::pin::Pin;

pub type CrmIdentitiesFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait CrmIdentitiesRepository: Send {
    type Error: From<BusinessError> + Send;

    fn accounts<'a>(
        &'a mut self,
        actor: &'a CrmIdentitiesActor,
    ) -> CrmIdentitiesFuture<'a, Vec<IdentityAccountRow>, Self::Error>;
    fn contacts<'a>(
        &'a mut self,
        actor: &'a CrmIdentitiesActor,
    ) -> CrmIdentitiesFuture<'a, Vec<IdentityContactRow>, Self::Error>;
    fn customers<'a>(
        &'a mut self,
        actor: &'a CrmIdentitiesActor,
    ) -> CrmIdentitiesFuture<'a, Vec<IdentityCustomerRow>, Self::Error>;
    fn guest_links<'a>(
        &'a mut self,
        actor: &'a CrmIdentitiesActor,
    ) -> CrmIdentitiesFuture<'a, Vec<IdentityGuestLinkRow>, Self::Error>;
}

pub async fn crm_identities<R>(
    actor: &CrmIdentitiesActor,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<CrmIdentitiesView, R::Error>
where
    R: CrmIdentitiesRepository,
{
    actor.require_identities(now)?;
    let accounts = repository.accounts(actor).await?;
    let contacts = repository.contacts(actor).await?;
    let customers = repository.customers(actor).await?;
    let guest_links = if actor.guest_links_visible() {
        repository.guest_links(actor).await?
    } else {
        Vec::new()
    };
    validate_identities(
        actor,
        CrmIdentitiesSource {
            accounts,
            contacts,
            customers,
            guest_links,
        },
    )
    .map_err(R::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::identities::CrmIdentitiesActor;
    use erpx_platform_shared_server::public::CompanyId;

    struct Fake {
        source: CrmIdentitiesSource,
        calls: Vec<&'static str>,
    }

    impl CrmIdentitiesRepository for Fake {
        type Error = BusinessError;

        fn accounts<'a>(
            &'a mut self,
            _actor: &'a CrmIdentitiesActor,
        ) -> CrmIdentitiesFuture<'a, Vec<IdentityAccountRow>, Self::Error> {
            self.calls.push("accounts");
            let rows = self.source.accounts.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn contacts<'a>(
            &'a mut self,
            _actor: &'a CrmIdentitiesActor,
        ) -> CrmIdentitiesFuture<'a, Vec<IdentityContactRow>, Self::Error> {
            self.calls.push("contacts");
            let rows = self.source.contacts.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn customers<'a>(
            &'a mut self,
            _actor: &'a CrmIdentitiesActor,
        ) -> CrmIdentitiesFuture<'a, Vec<IdentityCustomerRow>, Self::Error> {
            self.calls.push("customers");
            let rows = self.source.customers.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn guest_links<'a>(
            &'a mut self,
            _actor: &'a CrmIdentitiesActor,
        ) -> CrmIdentitiesFuture<'a, Vec<IdentityGuestLinkRow>, Self::Error> {
            self.calls.push("guest_links");
            let rows = self.source.guest_links.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    fn actor() -> CrmIdentitiesActor {
        CrmIdentitiesActor {
            user_id: "user-1".to_owned(),
            company_id: CompanyId::new("company").expect("company"),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("dept-1".to_owned()),
            permissions: vec![
                "commerce.read".to_owned(),
                "commerce.sales".to_owned(),
                "commerce.approve".to_owned(),
                "pms.read".to_owned(),
            ],
            modules: vec!["crm".to_owned()],
            crm_purchased: true,
            hotel_history: true,
            filtered: true,
            expires_at: 500,
        }
    }

    fn source() -> CrmIdentitiesSource {
        CrmIdentitiesSource {
            accounts: vec![IdentityAccountRow {
                id: "account-1".to_owned(),
                kind: "business".to_owned(),
                name: "Acme".to_owned(),
                finance_party_id: None,
                review_evidence: None,
                version: 1,
                finance_customer_name: None,
            }],
            contacts: vec![IdentityContactRow {
                id: "contact-1".to_owned(),
                account_id: "account-1".to_owned(),
                name: "Ada".to_owned(),
                detail: None,
                version: 1,
            }],
            customers: vec![IdentityCustomerRow {
                id: "customer-1".to_owned(),
                name: "Acme Customer".to_owned(),
            }],
            guest_links: vec![IdentityGuestLinkRow {
                id: "link-1".to_owned(),
                contact_id: "contact-1".to_owned(),
                guest_id: "guest-1".to_owned(),
                property_id: "property-1".to_owned(),
                sharing_state: "granted".to_owned(),
                sharing_evidence: None,
                version: 1,
                property_name: Some("Hotel One".to_owned()),
            }],
        }
    }

    fn run<T, E>(future: impl Future<Output = Result<T, E>>) -> Result<T, E> {
        use std::task::{Context, Poll, Waker};
        let mut future = Box::pin(future);
        match future.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(result) => result,
            Poll::Pending => panic!("fixture future must be ready"),
        }
    }

    #[test]
    fn use_case_reads_all_families_once_in_order() {
        let mut repo = Fake {
            source: source(),
            calls: Vec::new(),
        };
        let view = run(crm_identities(&actor(), &mut repo, TimestampMillis::new(100)))
            .expect("use case");
        assert_eq!(repo.calls, ["accounts", "contacts", "customers", "guest_links"]);
        assert_eq!(view.accounts.len(), 1);
        assert_eq!(view.guest_links.len(), 1);
        assert!(view.can_guest_review);
    }

    #[test]
    fn use_case_skips_guest_links_without_hotel_history() {
        let mut actor = actor();
        actor.hotel_history = false;
        let mut repo = Fake {
            source: source(),
            calls: Vec::new(),
        };
        let view = run(crm_identities(&actor, &mut repo, TimestampMillis::new(100)))
            .expect("use case");
        assert_eq!(repo.calls, ["accounts", "contacts", "customers"]);
        assert!(view.guest_links.is_empty());
        assert!(!view.can_guest_review);
        assert!(view.can_review);
    }

    #[test]
    fn use_case_fails_closed_before_touching_the_repository() {
        let mut denied = actor();
        denied.permissions.clear();
        let mut repo = Fake {
            source: source(),
            calls: Vec::new(),
        };
        assert!(run(crm_identities(&denied, &mut repo, TimestampMillis::new(100))).is_err());
        assert!(repo.calls.is_empty());

        let mut unpurchased = actor();
        unpurchased.crm_purchased = false;
        let mut repo = Fake {
            source: source(),
            calls: Vec::new(),
        };
        assert_eq!(
            run(crm_identities(&unpurchased, &mut repo, TimestampMillis::new(100)))
                .unwrap_err()
                .code,
            "PACKAGE_REQUIRED"
        );
        assert!(repo.calls.is_empty());
    }
}
