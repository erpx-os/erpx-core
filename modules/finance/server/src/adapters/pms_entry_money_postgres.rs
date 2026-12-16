//! PostgreSQL adapter for the Finance PMS entry money port.
//!
//! The plain leg reuses the generic producer exactly as
//! `pms_money_capture` does (`prepare_money_snapshot` +
//! `PreparedMoneySnapshot::persist`). Carry and reversal legs read the
//! original evidence on the caller's connection (the retained
//! `finance_rd_money_carry_source` / `finance_rd_money_reversal_source`
//! predicates), plan it through the application port, refuse to overwrite
//! an existing immutable target key, and insert through the canonical
//! owner-write statements (`money_snapshot_insert2` /
//! `money_snapshot_insert3` SQL from `finance_owner_write`), letting the
//! database triggers allocate the carried/reversed USD cumulatively. The
//! caller owns the connection and unit and takes the Finance money fences
//! (`lock_money_snapshot_sources`) on that serializable unit before the
//! first leg; this adapter never opens a transaction or locks a table.
use super::finance_owner_write::statement_sql;
use super::money_snapshot::{MoneySnapshotEvidence, MoneySnapshotInput, prepare_money_snapshot};
use crate::application::pms_entry_money::{
    FinancePmsEntryMoneyFuture, FinancePmsEntryMoneyRepository, MoneyCarryInput, MoneyCarrySource,
    MoneyReversalInput, MoneyReversalSource, MoneySourceIdentity, PmsEntryMoneyInput,
    PmsEntryMoneyOperation, plan_money_carry, plan_money_reversal, plan_pms_entry_money,
    validate_pms_entry_money,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "MONEY_SNAPSHOT_CHANGED",
        "The Money source changed.",
    )
    .into()
}

/// Finance PMS entry phase bound to the caller's connection (the PMS
/// serializable unit when wired there) and the caller's clock.
pub struct PgFinancePmsEntryMoney<'c, C> {
    connection: &'c mut PgConnection,
    clock: C,
}

impl<'c, C: Clock> PgFinancePmsEntryMoney<'c, C> {
    pub fn new(connection: &'c mut PgConnection, clock: C) -> Self {
        Self { connection, clock }
    }

    /// The producer plans only hold their unit witness inside the
    /// caller's transaction; outside one they would quote and release at
    /// once.
    fn require_transaction(&self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(
                PersistenceError::new("FINANCE_PMS_ENTRY_MONEY_TRANSACTION_REQUIRED").into(),
            );
        }
        Ok(())
    }

    /// The retained producer runs on a serializable unit; the plain leg's
    /// full lock witness lives in `prepare_money_snapshot`, and this
    /// adapter applies the same isolation precondition to carry/reversal
    /// legs, whose triggers serialize on the original source.
    async fn require_serializable(&mut self) -> Result<(), Error> {
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    fn captured_at(&self) -> Result<i64, Error> {
        let captured_at = self.clock.now().get();
        if !(0..=MAX_SAFE).contains(&captured_at) {
            return Err(changed());
        }
        Ok(captured_at)
    }

    async fn execute_plain(
        &mut self,
        company: &CompanyId,
        input: &MoneySnapshotInput,
    ) -> Result<MoneySnapshotEvidence, Error> {
        let prepared =
            prepare_money_snapshot(self.connection, company, input.clone(), &self.clock).await?;
        let retained = prepared.persist(self.connection).await?;
        Ok(retained.evidence().clone())
    }

    async fn execute_carry(
        &mut self,
        company: &CompanyId,
        input: &MoneyCarryInput,
    ) -> Result<MoneySnapshotEvidence, Error> {
        let source = carry_source(self.connection, company, &input.original).await?;
        let plan = plan_money_carry(
            source.as_ref(),
            input.amount_units,
            input.allocation_offset_units,
        )?;
        require_absent(
            self.connection,
            company,
            &input.source_type,
            &input.source_id,
            &input.amount_kind,
        )
        .await?;
        let sql = bind_sql("money_snapshot_insert2", 16)?;
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(company.as_str())
            .bind(&input.source_type)
            .bind(&input.source_id)
            .bind(&input.amount_kind)
            .bind(&input.transaction_date)
            .bind(&plan.currency)
            .bind(plan.currency_scale)
            .bind(&plan.amount_units)
            .bind(&plan.usd_units)
            .bind(plan.rate_id.as_deref())
            .bind(plan.used_latest_fallback)
            .bind(self.captured_at()?)
            .bind(&input.original.source_type)
            .bind(&input.original.source_id)
            .bind(&input.original.amount_kind)
            .bind(plan.allocation_offset_units.as_deref())
            .execute(&mut *self.connection)
            .await?;
        evidence(
            self.connection,
            company,
            &input.source_type,
            &input.source_id,
            &input.amount_kind,
        )
        .await
    }

    async fn execute_reversal(
        &mut self,
        company: &CompanyId,
        input: &MoneyReversalInput,
    ) -> Result<MoneySnapshotEvidence, Error> {
        let source = reversal_source(self.connection, company, &input.original).await?;
        let plan = plan_money_reversal(source.as_ref(), input.amount_units)?;
        require_absent(
            self.connection,
            company,
            &input.source_type,
            &input.source_id,
            &input.amount_kind,
        )
        .await?;
        let sql = bind_sql("money_snapshot_insert3", 15)?;
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(company.as_str())
            .bind(&input.source_type)
            .bind(&input.source_id)
            .bind(&input.amount_kind)
            .bind(&input.transaction_date)
            .bind(&plan.currency)
            .bind(plan.currency_scale)
            .bind(&plan.amount_units)
            .bind(&plan.usd_units)
            .bind(plan.rate_id.as_deref())
            .bind(plan.used_latest_fallback)
            .bind(self.captured_at()?)
            .bind(&input.original.source_type)
            .bind(&input.original.source_id)
            .bind(&input.original.amount_kind)
            .execute(&mut *self.connection)
            .await?;
        evidence(
            self.connection,
            company,
            &input.source_type,
            &input.source_id,
            &input.amount_kind,
        )
        .await
    }
}

impl<C: Clock + Send + Sync + 'static> FinancePmsEntryMoneyRepository
    for PgFinancePmsEntryMoney<'_, C>
{
    type Error = Error;

    fn capture_entry_money<'a>(
        &'a mut self,
        company: &'a CompanyId,
        inputs: &'a [PmsEntryMoneyInput],
    ) -> FinancePmsEntryMoneyFuture<'a, Vec<MoneySnapshotEvidence>, Self::Error> {
        Box::pin(async move {
            // The retained entry phase emits no statements for no new
            // entries; the caller guards the same way.
            if inputs.is_empty() {
                return Ok(Vec::new());
            }
            self.require_transaction()?;
            self.require_serializable().await?;
            let mut evidence = Vec::new();
            // Classify and validate one entry, execute its legs in order,
            // then move on — the retained interleaving, so a funding or
            // source failure surfaces at the same entry it would in PMS.
            for input in inputs {
                let operations = plan_pms_entry_money(input)?;
                validate_pms_entry_money(&operations)?;
                for operation in &operations {
                    let retained = match operation {
                        PmsEntryMoneyOperation::Plain(plain) => {
                            self.execute_plain(company, plain).await?
                        }
                        PmsEntryMoneyOperation::Carry(carry) => {
                            self.execute_carry(company, carry).await?
                        }
                        PmsEntryMoneyOperation::Reversal(reversal) => {
                            self.execute_reversal(company, reversal).await?
                        }
                    };
                    evidence.push(retained);
                }
            }
            Ok(evidence)
        })
    }
}

/// The canonical owner-write insert with its `?` placeholders rebound as
/// `$1..$n` for sqlx; the column list itself stays owned by
/// `finance_owner_write::statement_sql`. The date/scale/numeric positions
/// carry the same casts every literal Rust insert writes, because sqlx
/// otherwise binds the text facts as typed `text` parameters.
fn bind_sql(kind: &str, value_count: usize) -> Result<String, Error> {
    let sql = statement_sql(kind, value_count).ok_or_else(changed)?;
    let mut rendered = String::with_capacity(sql.len() + value_count * 3);
    let mut position = 0;
    for character in sql.chars() {
        if character == '?' {
            position += 1;
            rendered.push('$');
            rendered.push_str(&position.to_string());
            rendered.push_str(match position {
                5 => "::date",
                7 => "::smallint",
                8 | 9 | 16 => "::numeric",
                _ => "",
            });
        } else {
            rendered.push(character);
        }
    }
    Ok(rendered)
}

async fn carry_source(
    connection: &mut PgConnection,
    company: &CompanyId,
    original: &MoneySourceIdentity,
) -> Result<Option<MoneyCarrySource>, Error> {
    let row = sqlx::query(
        "SELECT currency,currency_scale::int currency_scale,amount_units::text amount_units,\
         usd_units::text usd_units,fx_rate_id,used_latest_fallback,original_source_type \
         FROM public.money_transaction_snapshots \
         WHERE company_id=$1 AND source_type=$2 AND source_id=$3 AND amount_kind=$4 FOR SHARE",
    )
    .bind(company.as_str())
    .bind(&original.source_type)
    .bind(&original.source_id)
    .bind(&original.amount_kind)
    .fetch_optional(connection)
    .await?;
    match row {
        None => Ok(None),
        Some(row) => Ok(Some(MoneyCarrySource {
            currency: row.try_get("currency")?,
            currency_scale: row.try_get("currency_scale")?,
            amount_units: row.try_get("amount_units")?,
            usd_units: row.try_get("usd_units")?,
            rate_id: row.try_get("fx_rate_id")?,
            used_latest_fallback: row.try_get("used_latest_fallback")?,
            original_source_type: row.try_get("original_source_type")?,
        })),
    }
}

async fn reversal_source(
    connection: &mut PgConnection,
    company: &CompanyId,
    original: &MoneySourceIdentity,
) -> Result<Option<MoneyReversalSource>, Error> {
    let row = sqlx::query(
        "SELECT currency,currency_scale::int currency_scale,amount_units::text amount_units,\
         usd_units::text usd_units,fx_rate_id,used_latest_fallback \
         FROM public.money_transaction_snapshots \
         WHERE company_id=$1 AND source_type=$2 AND source_id=$3 AND amount_kind=$4 FOR SHARE",
    )
    .bind(company.as_str())
    .bind(&original.source_type)
    .bind(&original.source_id)
    .bind(&original.amount_kind)
    .fetch_optional(connection)
    .await?;
    match row {
        None => Ok(None),
        Some(row) => Ok(Some(MoneyReversalSource {
            currency: row.try_get("currency")?,
            currency_scale: row.try_get("currency_scale")?,
            amount_units: row.try_get("amount_units")?,
            usd_units: row.try_get("usd_units")?,
            rate_id: row.try_get("fx_rate_id")?,
            used_latest_fallback: row.try_get("used_latest_fallback")?,
        })),
    }
}

async fn require_absent(
    connection: &mut PgConnection,
    company: &CompanyId,
    source_type: &str,
    source_id: &str,
    amount_kind: &str,
) -> Result<(), Error> {
    let existing: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM public.money_transaction_snapshots \
         WHERE company_id=$1 AND source_type=$2 AND source_id=$3 AND amount_kind=$4 LIMIT 1",
    )
    .bind(company.as_str())
    .bind(source_type)
    .bind(source_id)
    .bind(amount_kind)
    .fetch_optional(connection)
    .await?;
    if existing.is_some() {
        return Err(changed());
    }
    Ok(())
}

async fn evidence(
    connection: &mut PgConnection,
    company: &CompanyId,
    source_type: &str,
    source_id: &str,
    amount_kind: &str,
) -> Result<MoneySnapshotEvidence, Error> {
    let row = sqlx::query(
        "SELECT transaction_date::text transaction_date,currency,currency_scale::int currency_scale,\
         amount_units::text amount_units,usd_units::text usd_units,fx_rate_id,\
         used_latest_fallback,captured_at FROM public.money_transaction_snapshots \
         WHERE company_id=$1 AND source_type=$2 AND source_id=$3 AND amount_kind=$4",
    )
    .bind(company.as_str())
    .bind(source_type)
    .bind(source_id)
    .bind(amount_kind)
    .fetch_optional(connection)
    .await?
    .ok_or_else(changed)?;
    Ok(MoneySnapshotEvidence {
        source_type: source_type.into(),
        source_id: source_id.into(),
        amount_kind: amount_kind.into(),
        transaction_date: row.try_get("transaction_date")?,
        currency: row.try_get("currency")?,
        currency_scale: row.try_get("currency_scale")?,
        amount_units: row.try_get("amount_units")?,
        usd_units: row.try_get("usd_units")?,
        rate_id: row.try_get("fx_rate_id")?,
        used_latest_fallback: row.try_get("used_latest_fallback")?,
        captured_at: row.try_get("captured_at")?,
    })
}
