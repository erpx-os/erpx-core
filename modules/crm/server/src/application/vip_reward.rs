use crate::domain::vip_reward::{RewardError, RewardGrant};
use std::future::Future;
use std::pin::Pin;

pub type RewardFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, RewardError>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RewardEvidence {
    pub grant: RewardGrant,
    pub settled_source: bool,
    pub rule_qualifies: bool,
    pub recipient_authorized: bool,
    pub manager_approved: bool,
    pub menu_granted: bool,
    pub record_granted: bool,
    pub field_granted: bool,
}

impl RewardEvidence {
    pub fn require(&self, reward: &RewardGrant) -> Result<(), RewardError> {
        if self.grant != *reward
            || !self.settled_source
            || !self.rule_qualifies
            || !self.recipient_authorized
            || !self.manager_approved
            || !self.menu_granted
            || !self.record_granted
            || !self.field_granted
        {
            return Err(RewardError::Denied);
        }
        Ok(())
    }
}

pub trait RewardAuthorizer: Send {
    fn authorize<'a>(&'a mut self, reward: &'a RewardGrant) -> RewardFuture<'a, RewardEvidence>;
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DenyingRewardAuthorizer;

impl RewardAuthorizer for DenyingRewardAuthorizer {
    fn authorize<'a>(&'a mut self, _reward: &'a RewardGrant) -> RewardFuture<'a, RewardEvidence> {
        Box::pin(async move { Err(RewardError::Denied) })
    }
}

async fn authorize_reward(
    authorizer: &mut dyn RewardAuthorizer,
    reward: &RewardGrant,
) -> Result<(), RewardError> {
    reward.validate()?;
    let evidence = authorizer.authorize(reward).await?;
    evidence.require(reward)
}

pub trait RewardStore: Send {
    fn persist<'a>(&'a mut self, reward: &'a RewardGrant) -> RewardFuture<'a, bool>;
}

pub async fn grant_reward_with_store<S: RewardStore>(
    store: &mut S,
    authorizer: &mut dyn RewardAuthorizer,
    reward: &RewardGrant,
) -> Result<bool, RewardError> {
    authorize_reward(authorizer, reward).await?;
    match store.persist(reward).await {
        Ok(inserted) => Ok(inserted),
        Err(RewardError::Conflict) => {
            authorize_reward(authorizer, reward).await?;
            Err(RewardError::Conflict)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reward() -> RewardGrant {
        RewardGrant {
            company_id: "company-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            sale_id: "sale-1".to_owned(),
            party_id: "party-1".to_owned(),
            rule_id: "rule-1".to_owned(),
            graph_run_id: "graph-run-1".to_owned(),
            approval_id: "approval-1".to_owned(),
            manager_id: "manager-1".to_owned(),
            currency: "THB".to_owned(),
            sale_version: 1,
            rule_revision: 1,
            total_minor: 100,
        }
    }

    fn evidence(reward: &RewardGrant) -> RewardEvidence {
        RewardEvidence {
            grant: reward.clone(),
            settled_source: true,
            rule_qualifies: true,
            recipient_authorized: true,
            manager_approved: true,
            menu_granted: true,
            record_granted: true,
            field_granted: true,
        }
    }

    struct Fake {
        result: Result<RewardEvidence, RewardError>,
        calls: usize,
    }

    impl Fake {
        fn new(result: Result<RewardEvidence, RewardError>) -> Self {
            Self { result, calls: 0 }
        }
    }

    impl RewardAuthorizer for Fake {
        fn authorize<'a>(
            &'a mut self,
            _reward: &'a RewardGrant,
        ) -> RewardFuture<'a, RewardEvidence> {
            self.calls += 1;
            let result = self.result.clone();
            Box::pin(async move { result })
        }
    }

    fn authorize(
        authorizer: &mut dyn RewardAuthorizer,
        reward: &RewardGrant,
    ) -> Result<(), RewardError> {
        use std::task::{Context, Poll, Waker};
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        let mut future = Box::pin(authorize_reward(authorizer, reward));
        match future.as_mut().poll(&mut context) {
            Poll::Ready(result) => result,
            Poll::Pending => panic!("fixture future must be ready"),
        }
    }

    #[test]
    fn complete_evidence_for_the_grant_is_accepted_once() {
        let reward = reward();
        let mut fake = Fake::new(Ok(evidence(&reward)));
        let port: &mut dyn RewardAuthorizer = &mut fake;
        assert_eq!(authorize(port, &reward), Ok(()));
        assert_eq!(fake.calls, 1);
    }

    #[test]
    fn invalid_grant_is_rejected_before_authorization() {
        for mutate in [
            (|g: &mut RewardGrant| g.company_id = String::new()) as fn(&mut RewardGrant),
            (|g: &mut RewardGrant| g.sale_version = 0) as fn(&mut RewardGrant),
            (|g: &mut RewardGrant| g.rule_revision = -1) as fn(&mut RewardGrant),
            (|g: &mut RewardGrant| g.total_minor = 0) as fn(&mut RewardGrant),
        ] {
            let mut reward = reward();
            mutate(&mut reward);
            let mut fake = Fake::new(Ok(evidence(&reward)));
            assert_eq!(authorize(&mut fake, &reward), Err(RewardError::Invalid));
            assert_eq!(fake.calls, 0);
        }
    }

    #[test]
    fn every_missing_check_is_denied() {
        let reward = reward();
        let setters: [fn(&mut RewardEvidence, bool); 7] = [
            |e, v| e.settled_source = v,
            |e, v| e.rule_qualifies = v,
            |e, v| e.recipient_authorized = v,
            |e, v| e.manager_approved = v,
            |e, v| e.menu_granted = v,
            |e, v| e.record_granted = v,
            |e, v| e.field_granted = v,
        ];
        for set in setters {
            let mut found = evidence(&reward);
            set(&mut found, false);
            let mut fake = Fake::new(Ok(found));
            assert_eq!(authorize(&mut fake, &reward), Err(RewardError::Denied));
            assert_eq!(fake.calls, 1);
        }
    }

    #[test]
    fn evidence_for_another_grant_is_denied() {
        let reward = reward();
        let mut found = evidence(&reward);
        found.grant.branch_id = "branch-2".to_owned();
        let mut fake = Fake::new(Ok(found));
        assert_eq!(authorize(&mut fake, &reward), Err(RewardError::Denied));

        let mut found = evidence(&reward);
        found.grant.sale_version = 2;
        let mut fake = Fake::new(Ok(found));
        assert_eq!(authorize(&mut fake, &reward), Err(RewardError::Denied));

        let mut found = evidence(&reward);
        found.grant.total_minor = 250;
        let mut fake = Fake::new(Ok(found));
        assert_eq!(authorize(&mut fake, &reward), Err(RewardError::Denied));
    }

    #[test]
    fn authorizer_rejection_and_failure_propagate() {
        let reward = reward();
        let mut fake = Fake::new(Err(RewardError::Denied));
        assert_eq!(authorize(&mut fake, &reward), Err(RewardError::Denied));
        let mut fake = Fake::new(Err(RewardError::Unavailable));
        assert_eq!(authorize(&mut fake, &reward), Err(RewardError::Unavailable));
    }

    #[test]
    fn denying_authorizer_never_authorizes_a_valid_grant() {
        let mut port = DenyingRewardAuthorizer;
        let authorizer: &mut dyn RewardAuthorizer = &mut port;
        assert_eq!(authorize(authorizer, &reward()), Err(RewardError::Denied));
    }
}
