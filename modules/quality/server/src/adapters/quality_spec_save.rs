use super::quality_commands::{
    MAX_SPEC_METRICS, QualitySpecRecord, conflict, invalid, read_spec_record,
    require_quality_command_locks, spec_changed, spec_metrics, spec_not_found, version_required,
};
use super::quality_read::{Unit, unit};
use crate::application::quality_commands::{
    QualitySpecCommand, QualitySpecMetricInput, QualitySpecReceipt,
};
use crate::domain::quality::{QualityMetric, SpecStatus};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, RecordId, UserId};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

fn expected_metrics(command: &QualitySpecCommand, record: &RecordId) -> Vec<QualityMetric> {
    command
        .input
        .metrics
        .iter()
        .enumerate()
        .map(
            |(index, metric): (usize, &QualitySpecMetricInput)| QualityMetric {
                id: format!("{}-metric-{}", record.as_str(), index),
                spec_id: Some(record.as_str().to_owned()),
                code: metric.code.clone(),
                label: metric.label.clone(),
                unit: metric.unit.clone(),
                minimum: metric.minimum.clone(),
                maximum: metric.maximum.clone(),
                ordinal: index as i64,
            },
        )
        .collect()
}

/// Prepare a draft insert/update against the current scoped row.
pub struct PreparedQualitySpecSave {
    unit: Unit,
    company: CompanyId,
    source: Option<QualitySpecRecord>,
    pre_metrics: Vec<QualityMetric>,
    expected: QualitySpecRecord,
    expected_metrics: Vec<QualityMetric>,
    receipt: QualitySpecReceipt,
}

impl PreparedQualitySpecSave {
    pub fn receipt(&self) -> &QualitySpecReceipt {
        &self.receipt
    }

    pub async fn require_before(&self, c: &mut PgConnection) -> Result<(), Error> {
        require_quality_command_locks(c).await?;
        if unit(c).await? != self.unit {
            return Err(spec_changed().into());
        }
        if read_spec_record(c, &self.company, &self.expected.id).await? != self.source
            || match &self.source {
                Some(source) => spec_metrics(c, &self.company, &source.id).await?,
                None => Vec::new(),
            } != self.pre_metrics
        {
            return Err(spec_changed().into());
        }
        Ok(())
    }

    pub async fn apply(&self, c: &mut PgConnection) -> Result<(), Error> {
        self.require_before(c).await?;
        if let Some(source) = &self.source {
            sqlx::query("DELETE FROM inventory_quality_spec_metrics WHERE spec_id=$1")
                .bind(&source.id)
                .execute(&mut *c)
                .await?;
            let updated = sqlx::query("UPDATE inventory_quality_specs SET name=$2,version=$3,updated_at=$4 WHERE id=$1 AND company_id=$5 AND version=$6 AND status='draft'")
                .bind(&source.id)
                .bind(&self.expected.name)
                .bind(self.expected.version)
                .bind(self.expected.updated_at)
                .bind(self.company.as_str())
                .bind(source.version)
                .execute(&mut *c)
                .await?;
            if updated.rows_affected() != 1 {
                return Err(spec_changed().into());
            }
        } else {
            sqlx::query("INSERT INTO inventory_quality_specs(id,company_id,product_id,name,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7)")
                .bind(&self.expected.id)
                .bind(&self.expected.company_id)
                .bind(&self.expected.product_id)
                .bind(&self.expected.name)
                .bind(&self.expected.created_by)
                .bind(self.expected.created_at)
                .bind(self.expected.updated_at)
                .execute(&mut *c)
                .await?;
        }
        for metric in &self.expected_metrics {
            sqlx::query("INSERT INTO inventory_quality_spec_metrics(id,spec_id,code,label,unit,minimum_value,maximum_value,ordinal) VALUES($1,$2,$3,$4,$5,$6::numeric,$7::numeric,$8)")
                .bind(&metric.id)
                .bind(&self.expected.id)
                .bind(&metric.code)
                .bind(&metric.label)
                .bind(&metric.unit)
                .bind(&metric.minimum)
                .bind(&metric.maximum)
                .bind(metric.ordinal)
                .execute(&mut *c)
                .await?;
        }
        self.require_after(c).await
    }

    pub async fn require_after(&self, c: &mut PgConnection) -> Result<(), Error> {
        require_quality_command_locks(c).await?;
        if unit(c).await? != self.unit
            || read_spec_record(c, &self.company, &self.expected.id)
                .await?
                .as_ref()
                != Some(&self.expected)
            || spec_metrics(c, &self.company, &self.expected.id).await? != self.expected_metrics
        {
            return Err(spec_changed().into());
        }
        Ok(())
    }
}

pub async fn prepare_quality_spec_save(
    c: &mut PgConnection,
    command: &QualitySpecCommand,
    company: &CompanyId,
    actor: &UserId,
    now: i64,
) -> Result<PreparedQualitySpecSave, Error> {
    require_quality_command_locks(c).await?;
    let command =
        crate::application::quality_commands::normalize_quality_spec_save(command.clone())?;
    if command.input.metrics.len() > MAX_SPEC_METRICS {
        return Err(invalid(
            "QUALITY_METRICS_REQUIRED",
            "Add at most fifty measurements.",
        )
        .into());
    }
    let record = command.record_id()?;
    let source = read_spec_record(c, company, record.as_str()).await?;
    if command.id.is_some() && source.is_none() {
        return Err(spec_not_found().into());
    }
    if let Some(source) = &source {
        if source.status != SpecStatus::Draft {
            return Err(conflict(
                "QUALITY_SPEC_LOCKED",
                "Create a new specification after activation.",
            )
            .into());
        }
        if source.product_id != command.input.product_id.as_str() {
            return Err(invalid(
                "QUALITY_SPEC_PRODUCT_LOCKED",
                "Create a separate specification for another product.",
            )
            .into());
        }
        let expected = command
            .input
            .expected_version
            .ok_or_else(version_required)?;
        if expected != source.version {
            return Err(spec_changed().into());
        }
    } else if command.id.is_none() && source.is_some() {
        return Err(spec_changed().into());
    }
    let pre_metrics = match &source {
        Some(source) => spec_metrics(c, company, &source.id).await?,
        None => Vec::new(),
    };
    let expected_metrics = expected_metrics(&command, &record);
    let next = source.as_ref().map_or(1, |source| source.version + 1);
    let expected = QualitySpecRecord {
        id: record.as_str().to_owned(),
        company_id: company.as_str().to_owned(),
        product_id: command.input.product_id.as_str().to_owned(),
        name: command.input.name.clone(),
        status: SpecStatus::Draft,
        version: next,
        created_by: source
            .as_ref()
            .map(|source| source.created_by.clone())
            .unwrap_or_else(|| actor.as_str().to_owned()),
        approved_by: None,
        approval_reason: None,
        created_at: source.as_ref().map_or(now, |source| source.created_at),
        updated_at: now,
        activated_at: None,
    };
    Ok(PreparedQualitySpecSave {
        unit: unit(c).await?,
        company: company.clone(),
        source,
        pre_metrics,
        receipt: QualitySpecReceipt {
            id: expected.id.clone(),
            status: expected.status,
            version: expected.version,
        },
        expected,
        expected_metrics,
    })
}
