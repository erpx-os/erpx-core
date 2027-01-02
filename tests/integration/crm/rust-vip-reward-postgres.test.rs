#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_crm_server::public::vip_reward::{
    RewardAuthorizer, RewardError, RewardEvidence, RewardFuture, RewardGrant, grant_reward,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use sqlx::{PgConnection, Row};

const COMPANY: &str = "company-vip";
const OTHER_COMPANY: &str = "company-vip-other";

fn grant() -> RewardGrant {
    RewardGrant {
        company_id: COMPANY.to_owned(),
        branch_id: "branch-vip".to_owned(),
        sale_id: "sale-vip-1".to_owned(),
        party_id: "party-vip-1".to_owned(),
        rule_id: "rule-vip-1".to_owned(),
        graph_run_id: "graph-run-vip-1".to_owned(),
        approval_id: "approval-vip-1".to_owned(),
        manager_id: "manager-vip-1".to_owned(),
        currency: "THB".to_owned(),
        sale_version: 1,
        rule_revision: 1,
        total_minor: 12_500,
    }
}

struct Fake {
    calls: usize,
    foreign: bool,
    revoked: bool,
    revoke_on_second: bool,
}

impl Fake {
    fn authorized() -> Self {
        Self {
            calls: 0,
            foreign: false,
            revoked: false,
            revoke_on_second: false,
        }
    }

    fn foreign() -> Self {
        Self {
            calls: 0,
            foreign: true,
            revoked: false,
            revoke_on_second: false,
        }
    }

    fn revoked() -> Self {
        Self {
            calls: 0,
            foreign: false,
            revoked: true,
            revoke_on_second: false,
        }
    }

    fn pass_then_revoke() -> Self {
        Self {
            calls: 0,
            foreign: false,
            revoked: false,
            revoke_on_second: true,
        }
    }
}

impl RewardAuthorizer for Fake {
    fn authorize<'a>(
        &'a mut self,
        reward: &'a RewardGrant,
    ) -> RewardFuture<'a, RewardEvidence> {
        self.calls += 1;
        let mut evidence_grant = reward.clone();
        if self.foreign {
            evidence_grant.approval_id = "approval-foreign".to_owned();
        }
        let manager_approved = !self.revoked && !(self.revoke_on_second && self.calls > 1);
        Box::pin(async move {
            Ok(RewardEvidence {
                grant: evidence_grant,
                settled_source: true,
                rule_qualifies: true,
                recipient_authorized: true,
                manager_approved,
                menu_granted: true,
                record_granted: true,
                field_granted: true,
            })
        })
    }
}

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn stored(connection: &mut PgConnection, grant: &RewardGrant) -> Option<RewardGrant> {
    let row = sqlx::query(
        "SELECT company_id,branch_id,sale_id,party_id,rule_id,graph_run_id,approval_id,manager_id,currency,sale_version,rule_revision,total_minor FROM crm_vip_reward_grants WHERE company_id=$1 AND sale_id=$2",
    )
    .bind(&grant.company_id)
    .bind(&grant.sale_id)
    .fetch_optional(&mut *connection)
    .await
    .unwrap()?;
    Some(RewardGrant {
        company_id: row.try_get("company_id").unwrap(),
        branch_id: row.try_get("branch_id").unwrap(),
        sale_id: row.try_get("sale_id").unwrap(),
        party_id: row.try_get("party_id").unwrap(),
        rule_id: row.try_get("rule_id").unwrap(),
        graph_run_id: row.try_get("graph_run_id").unwrap(),
        approval_id: row.try_get("approval_id").unwrap(),
        manager_id: row.try_get("manager_id").unwrap(),
        currency: row.try_get("currency").unwrap(),
        sale_version: row.try_get("sale_version").unwrap(),
        rule_revision: row.try_get("rule_revision").unwrap(),
        total_minor: row.try_get("total_minor").unwrap(),
    })
}

async fn count_company(connection: &mut PgConnection, company_id: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM crm_vip_reward_grants WHERE company_id=$1")
        .bind(company_id)
        .fetch_one(&mut *connection)
        .await
        .unwrap()
}

async fn count(connection: &mut PgConnection) -> i64 {
    count_company(connection, COMPANY).await
}

#[tokio::test]
async fn vip_reward_grant_is_authorized_once_and_idempotent_under_denials() {
    fixture::with_database_scoped(2, "vip_reward", |pool| async move {
        setup(&pool).await;
        let grant = grant();

        let mut fake = Fake::authorized();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            assert_eq!(
                grant_reward(&mut connection, &mut fake, &grant).await,
                Ok(true)
            );
            assert_eq!(fake.calls, 1);
            assert_eq!(stored(&mut connection, &grant).await, Some(grant.clone()));
            assert_eq!(count(&mut connection).await, 1);
            assert_eq!(
                grant_reward(&mut connection, &mut fake, &grant).await,
                Ok(false)
            );
            assert_eq!(fake.calls, 2);
            assert_eq!(stored(&mut connection, &grant).await, Some(grant.clone()));
            assert_eq!(count(&mut connection).await, 1);
        }

        let mut altered = grant.clone();
        altered.party_id = "party-vip-2".to_owned();
        let mut fake = Fake::authorized();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            assert_eq!(
                grant_reward(&mut connection, &mut fake, &altered).await,
                Err(RewardError::Conflict)
            );
            assert_eq!(fake.calls, 2);
            assert_eq!(stored(&mut connection, &grant).await, Some(grant.clone()));
            assert_eq!(count(&mut connection).await, 1);
        }

        let mut reused = grant.clone();
        reused.sale_id = "sale-vip-2".to_owned();
        let mut fake = Fake::authorized();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            assert_eq!(
                grant_reward(&mut connection, &mut fake, &reused).await,
                Err(RewardError::Conflict)
            );
            assert_eq!(fake.calls, 2);
            assert_eq!(stored(&mut connection, &reused).await, None);
            assert_eq!(stored(&mut connection, &grant).await, Some(grant.clone()));
            assert_eq!(count(&mut connection).await, 1);
        }

        let mut foreign_grant = grant.clone();
        foreign_grant.sale_id = "sale-vip-foreign".to_owned();
        foreign_grant.approval_id = "approval-vip-foreign".to_owned();
        let mut fake = Fake::foreign();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            assert_eq!(
                grant_reward(&mut connection, &mut fake, &foreign_grant).await,
                Err(RewardError::Denied)
            );
            assert_eq!(fake.calls, 1);
            assert_eq!(stored(&mut connection, &foreign_grant).await, None);
            assert_eq!(stored(&mut connection, &grant).await, Some(grant.clone()));
            assert_eq!(count(&mut connection).await, 1);
        }

        let mut revoked_grant = grant.clone();
        revoked_grant.sale_id = "sale-vip-revoked".to_owned();
        revoked_grant.approval_id = "approval-vip-revoked".to_owned();
        let mut fake = Fake::revoked();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            assert_eq!(
                grant_reward(&mut connection, &mut fake, &grant).await,
                Err(RewardError::Denied)
            );
            assert_eq!(fake.calls, 1);
            assert_eq!(
                grant_reward(&mut connection, &mut fake, &revoked_grant).await,
                Err(RewardError::Denied)
            );
            assert_eq!(fake.calls, 2);
            assert_eq!(stored(&mut connection, &revoked_grant).await, None);
            assert_eq!(stored(&mut connection, &grant).await, Some(grant.clone()));
            assert_eq!(count(&mut connection).await, 1);
        }

        let mut rollback_grant = grant.clone();
        rollback_grant.sale_id = "sale-vip-rollback".to_owned();
        rollback_grant.approval_id = "approval-vip-rollback".to_owned();
        let mut fake = Fake::authorized();
        let mut tx = pool.raw().begin().await.unwrap();
        assert_eq!(
            grant_reward(&mut tx, &mut fake, &rollback_grant).await,
            Ok(true)
        );
        assert_eq!(fake.calls, 1);
        assert_eq!(
            stored(&mut tx, &rollback_grant).await,
            Some(rollback_grant.clone())
        );
        tx.rollback().await.unwrap();
        let mut connection = pool.raw().acquire().await.unwrap();
        assert_eq!(stored(&mut connection, &rollback_grant).await, None);
        assert_eq!(stored(&mut connection, &grant).await, Some(grant.clone()));
        assert_eq!(count(&mut connection).await, 1);
    })
    .await;
}

#[tokio::test]
async fn vip_reward_concurrent_duplicate_and_approval_reuse_grant_exactly_once() {
    fixture::with_database_scoped(2, "vip_reward_b", |pool| async move {
        setup(&pool).await;
        let grant = grant();
        {
            let mut first_connection = pool.raw().acquire().await.unwrap();
            let mut second_connection = pool.raw().acquire().await.unwrap();
            let mut first = Fake::authorized();
            let mut second = Fake::authorized();
            let (first_result, second_result) = tokio::join!(
                grant_reward(&mut first_connection, &mut first, &grant),
                grant_reward(&mut second_connection, &mut second, &grant)
            );
            assert_eq!(first.calls, 1);
            assert_eq!(second.calls, 1);
            assert_eq!(
                [first_result, second_result]
                    .iter()
                    .filter(|result| **result == Ok(true))
                    .count(),
                1
            );
            assert_eq!(
                [first_result, second_result]
                    .iter()
                    .filter(|result| **result == Ok(false))
                    .count(),
                1
            );
        }
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            assert_eq!(stored(&mut connection, &grant).await, Some(grant.clone()));
            assert_eq!(count(&mut connection).await, 1);
        }

        let mut first_grant = grant.clone();
        first_grant.sale_id = "sale-vip-concurrent-1".to_owned();
        first_grant.approval_id = "approval-vip-concurrent".to_owned();
        let mut second_grant = grant.clone();
        second_grant.sale_id = "sale-vip-concurrent-2".to_owned();
        second_grant.approval_id = "approval-vip-concurrent".to_owned();
        let (winner, loser) = {
            let mut first_connection = pool.raw().acquire().await.unwrap();
            let mut second_connection = pool.raw().acquire().await.unwrap();
            let mut first = Fake::authorized();
            let mut second = Fake::authorized();
            let (first_result, second_result) = tokio::join!(
                grant_reward(&mut first_connection, &mut first, &first_grant),
                grant_reward(&mut second_connection, &mut second, &second_grant)
            );
            assert_eq!(
                [first_result, second_result]
                    .iter()
                    .filter(|result| **result == Ok(true))
                    .count(),
                1
            );
            assert_eq!(
                [first_result, second_result]
                    .iter()
                    .filter(|result| **result == Err(RewardError::Conflict))
                    .count(),
                1
            );
            assert!(
                (first_result == Ok(true) && first.calls == 1 && second.calls == 2)
                    || (first_result == Err(RewardError::Conflict)
                        && first.calls == 2
                        && second.calls == 1)
            );
            if first_result == Ok(true) {
                (first_grant.clone(), second_grant.clone())
            } else {
                (second_grant.clone(), first_grant.clone())
            }
        };
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            assert_eq!(
                stored(&mut connection, &winner).await,
                Some(winner.clone())
            );
            assert_eq!(stored(&mut connection, &loser).await, None);
            assert_eq!(stored(&mut connection, &grant).await, Some(grant.clone()));
            assert_eq!(count(&mut connection).await, 2);
            let mut replay = Fake::authorized();
            assert_eq!(
                grant_reward(&mut connection, &mut replay, &winner).await,
                Ok(false)
            );
            assert_eq!(replay.calls, 1);
            let mut reuse = Fake::authorized();
            assert_eq!(
                grant_reward(&mut connection, &mut reuse, &loser).await,
                Err(RewardError::Conflict)
            );
            assert_eq!(reuse.calls, 2);
            assert_eq!(
                stored(&mut connection, &winner).await,
                Some(winner.clone())
            );
            assert_eq!(stored(&mut connection, &loser).await, None);
            assert_eq!(count(&mut connection).await, 2);
        }
    })
    .await;
}

#[tokio::test]
async fn vip_reward_companies_isolate_ids_and_retry_after_loss_or_revocation() {
    fixture::with_database_scoped(2, "vip_reward_c", |pool| async move {
        setup(&pool).await;
        let grant = grant();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut fake = Fake::authorized();
            assert_eq!(
                grant_reward(&mut connection, &mut fake, &grant).await,
                Ok(true)
            );
            assert_eq!(fake.calls, 1);
        }

        let mut other = grant.clone();
        other.company_id = OTHER_COMPANY.to_owned();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut fake = Fake::authorized();
            assert_eq!(
                grant_reward(&mut connection, &mut fake, &other).await,
                Ok(true)
            );
            assert_eq!(fake.calls, 1);
            assert_eq!(stored(&mut connection, &grant).await, Some(grant.clone()));
            assert_eq!(stored(&mut connection, &other).await, Some(other.clone()));
            assert_eq!(count(&mut connection).await, 1);
            assert_eq!(count_company(&mut connection, OTHER_COMPANY).await, 1);
        }

        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut fake = Fake::authorized();
            assert_eq!(
                grant_reward(&mut connection, &mut fake, &grant).await,
                Ok(false)
            );
            assert_eq!(fake.calls, 1);
            assert_eq!(stored(&mut connection, &grant).await, Some(grant.clone()));
            assert_eq!(stored(&mut connection, &other).await, Some(other.clone()));
            assert_eq!(count(&mut connection).await, 1);
            assert_eq!(count_company(&mut connection, OTHER_COMPANY).await, 1);
        }

        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut fake = Fake::revoked();
            assert_eq!(
                grant_reward(&mut connection, &mut fake, &grant).await,
                Err(RewardError::Denied)
            );
            assert_eq!(fake.calls, 1);
            assert_eq!(stored(&mut connection, &grant).await, Some(grant.clone()));
            assert_eq!(count(&mut connection).await, 1);
            assert_eq!(count_company(&mut connection, OTHER_COMPANY).await, 1);
        }

        let mut altered = grant.clone();
        altered.party_id = "party-vip-2".to_owned();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut fake = Fake::pass_then_revoke();
            assert_eq!(
                grant_reward(&mut connection, &mut fake, &altered).await,
                Err(RewardError::Denied)
            );
            assert_eq!(fake.calls, 2);
            assert_eq!(
                stored(&mut connection, &altered).await,
                Some(grant.clone())
            );
            assert_eq!(stored(&mut connection, &other).await, Some(other.clone()));
            assert_eq!(count(&mut connection).await, 1);
            assert_eq!(count_company(&mut connection, OTHER_COMPANY).await, 1);
        }
    })
    .await;
}

#[tokio::test]
async fn vip_reward_padded_sale_and_approval_aliases_are_invalid() {
    fixture::with_database_scoped(2, "vip_reward_d", |pool| async move {
        setup(&pool).await;
        let grant = grant();
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut fake = Fake::authorized();
            assert_eq!(
                grant_reward(&mut connection, &mut fake, &grant).await,
                Ok(true)
            );
            assert_eq!(fake.calls, 1);
            assert_eq!(count(&mut connection).await, 1);
        }

        let mut padded_sale = grant.clone();
        padded_sale.sale_id = format!(" {} ", grant.sale_id);
        padded_sale.approval_id = "approval-vip-padded-sale".to_owned();
        let mut padded_approval = grant.clone();
        padded_approval.sale_id = "sale-vip-padded-approval".to_owned();
        padded_approval.approval_id = format!(" {} ", grant.approval_id);

        let mut tx = pool.raw().begin().await.unwrap();
        let mut fake = Fake::authorized();
        assert_eq!(
            grant_reward(&mut tx, &mut fake, &padded_sale).await,
            Err(RewardError::Invalid)
        );
        assert_eq!(fake.calls, 0);
        assert_eq!(stored(&mut tx, &padded_sale).await, None);
        assert_eq!(stored(&mut tx, &grant).await, Some(grant.clone()));
        assert_eq!(count(&mut tx).await, 1);

        let mut fake = Fake::authorized();
        assert_eq!(
            grant_reward(&mut tx, &mut fake, &padded_approval).await,
            Err(RewardError::Invalid)
        );
        assert_eq!(fake.calls, 0);
        assert_eq!(stored(&mut tx, &padded_approval).await, None);
        assert_eq!(stored(&mut tx, &grant).await, Some(grant.clone()));
        assert_eq!(count(&mut tx).await, 1);
        tx.rollback().await.unwrap();

        let mut connection = pool.raw().acquire().await.unwrap();
        assert_eq!(stored(&mut connection, &padded_sale).await, None);
        assert_eq!(stored(&mut connection, &padded_approval).await, None);
        assert_eq!(stored(&mut connection, &grant).await, Some(grant.clone()));
        assert_eq!(count(&mut connection).await, 1);
    })
    .await;
}
