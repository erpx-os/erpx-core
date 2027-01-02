use crate::application::vip_reward::{RewardAuthorizer, RewardFuture, RewardStore};
use crate::domain::vip_reward::{RewardError, RewardGrant};
use sqlx::{PgConnection, Row};

const INSERT_SQL: &str = "INSERT INTO crm_vip_reward_grants(company_id,branch_id,sale_id,party_id,rule_id,graph_run_id,approval_id,manager_id,currency,sale_version,rule_revision,total_minor)VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) ON CONFLICT DO NOTHING RETURNING company_id";
const BY_SALE_SQL: &str = "SELECT company_id,branch_id,sale_id,party_id,rule_id,graph_run_id,approval_id,manager_id,currency,sale_version,rule_revision,total_minor FROM crm_vip_reward_grants WHERE company_id=$1 AND sale_id=$2";
const BY_APPROVAL_SQL: &str = "SELECT company_id,branch_id,sale_id,party_id,rule_id,graph_run_id,approval_id,manager_id,currency,sale_version,rule_revision,total_minor FROM crm_vip_reward_grants WHERE company_id=$1 AND approval_id=$2";

fn grant_row(row: &sqlx::postgres::PgRow) -> Result<RewardGrant, RewardError> {
    Ok(RewardGrant {
        company_id: row
            .try_get("company_id")
            .map_err(|_| RewardError::Unavailable)?,
        branch_id: row
            .try_get("branch_id")
            .map_err(|_| RewardError::Unavailable)?,
        sale_id: row
            .try_get("sale_id")
            .map_err(|_| RewardError::Unavailable)?,
        party_id: row
            .try_get("party_id")
            .map_err(|_| RewardError::Unavailable)?,
        rule_id: row
            .try_get("rule_id")
            .map_err(|_| RewardError::Unavailable)?,
        graph_run_id: row
            .try_get("graph_run_id")
            .map_err(|_| RewardError::Unavailable)?,
        approval_id: row
            .try_get("approval_id")
            .map_err(|_| RewardError::Unavailable)?,
        manager_id: row
            .try_get("manager_id")
            .map_err(|_| RewardError::Unavailable)?,
        currency: row
            .try_get("currency")
            .map_err(|_| RewardError::Unavailable)?,
        sale_version: row
            .try_get("sale_version")
            .map_err(|_| RewardError::Unavailable)?,
        rule_revision: row
            .try_get("rule_revision")
            .map_err(|_| RewardError::Unavailable)?,
        total_minor: row
            .try_get("total_minor")
            .map_err(|_| RewardError::Unavailable)?,
    })
}

fn outcome(
    grant: &RewardGrant,
    sale: Option<RewardGrant>,
    approval: Option<RewardGrant>,
) -> Result<bool, RewardError> {
    match sale {
        Some(existing) if existing == *grant => Ok(false),
        Some(_) => Err(RewardError::Conflict),
        None => match approval {
            Some(existing) if existing == *grant => Ok(false),
            Some(_) => Err(RewardError::Conflict),
            None => Err(RewardError::Unavailable),
        },
    }
}

fn statement_error(code: Option<&str>) -> RewardError {
    if code == Some("40001") {
        return RewardError::Unavailable;
    }
    RewardError::Unavailable
}

async fn fetch(
    connection: &mut sqlx::PgConnection,
    sql: &'static str,
    company_id: &str,
    key: &str,
) -> Result<Option<RewardGrant>, RewardError> {
    let row = sqlx::query(sql)
        .bind(company_id)
        .bind(key)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|error| {
            statement_error(error.as_database_error().and_then(|error| error.code()).as_deref())
        })?;
    row.as_ref().map(grant_row).transpose()
}

pub(crate) async fn persist(
    connection: &mut sqlx::PgConnection,
    grant: &RewardGrant,
) -> Result<bool, RewardError> {
    grant.validate()?;
    let inserted = sqlx::query(INSERT_SQL)
        .bind(&grant.company_id)
        .bind(&grant.branch_id)
        .bind(&grant.sale_id)
        .bind(&grant.party_id)
        .bind(&grant.rule_id)
        .bind(&grant.graph_run_id)
        .bind(&grant.approval_id)
        .bind(&grant.manager_id)
        .bind(&grant.currency)
        .bind(grant.sale_version)
        .bind(grant.rule_revision)
        .bind(grant.total_minor)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|error| {
            statement_error(error.as_database_error().and_then(|error| error.code()).as_deref())
        })?;
    if inserted.is_some() {
        return Ok(true);
    }
    let sale = fetch(connection, BY_SALE_SQL, &grant.company_id, &grant.sale_id).await?;
    let approval = if sale.is_some() {
        None
    } else {
        fetch(connection, BY_APPROVAL_SQL, &grant.company_id, &grant.approval_id).await?
    };
    outcome(grant, sale, approval)
}

pub struct PgRewardStore<'a>(&'a mut PgConnection);

impl RewardStore for PgRewardStore<'_> {
    fn persist<'a>(&'a mut self, reward: &'a RewardGrant) -> RewardFuture<'a, bool> {
        Box::pin(async move { persist(&mut *self.0, reward).await })
    }
}

pub async fn grant_reward(
    connection: &mut PgConnection,
    authorizer: &mut dyn RewardAuthorizer,
    reward: &RewardGrant,
) -> Result<bool, RewardError> {
    crate::application::vip_reward::grant_reward_with_store(
        &mut PgRewardStore(connection),
        authorizer,
        reward,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> RewardGrant {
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

    #[test]
    fn replay_of_exact_grant_is_idempotent() {
        let grant = sample();
        assert_eq!(
            outcome(&grant, Some(grant.clone()), Some(grant.clone())),
            Ok(false)
        );
        let mut drifted = grant.clone();
        drifted.rule_revision = 2;
        assert_eq!(
            outcome(&grant, Some(drifted), None),
            Err(RewardError::Conflict)
        );
    }

    #[test]
    fn outcome_accepts_only_an_exact_durable_match() {
        let grant = sample();
        assert_eq!(outcome(&grant, Some(grant.clone()), None), Ok(false));
    }

    #[test]
    fn outcome_rejects_changed_payload_and_reused_approval() {
        let grant = sample();
        let mut changed = grant.clone();
        changed.total_minor = 250;
        assert_eq!(
            outcome(&grant, Some(changed), None),
            Err(RewardError::Conflict)
        );
        let mut reused = grant.clone();
        reused.sale_id = "sale-2".to_owned();
        assert_eq!(
            outcome(&grant, None, Some(reused)),
            Err(RewardError::Conflict)
        );
    }

    #[test]
    fn outcome_without_a_durable_row_is_unavailable() {
        assert_eq!(outcome(&sample(), None, None), Err(RewardError::Unavailable));
    }

    #[test]
    fn exact_approval_match_is_idempotent_despite_missing_sale() {
        let grant = sample();
        assert_eq!(outcome(&grant, None, Some(grant.clone())), Ok(false));
    }

    #[test]
    fn drifted_approval_match_is_conflict_not_success() {
        let grant = sample();
        let mut drifted = grant.clone();
        drifted.total_minor = 250;
        assert_eq!(
            outcome(&grant, None, Some(drifted)),
            Err(RewardError::Conflict)
        );
    }

    #[test]
    fn serialization_failure_is_unavailable_not_conflict() {
        assert_eq!(statement_error(Some("40001")), RewardError::Unavailable);
        assert_eq!(statement_error(Some("23505")), RewardError::Unavailable);
        assert_eq!(statement_error(None), RewardError::Unavailable);
    }
}
