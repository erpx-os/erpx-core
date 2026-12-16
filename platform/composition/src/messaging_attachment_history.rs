//! Same-unit account, release and purchased history admission for Messaging files.

use erpx_commercial_server::public::{
    capability_decision::PgCapabilityDecisionReader,
    purchases::{
        CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, bind_purchase_read_sources,
    },
};
use erpx_identity_access_server::public::{
    effective_authority::AuthorizedWorkContext,
    selected_command_authority::require_selected_actor_current,
};
use erpx_platform_administration_server::public::production_release::{
    PgProductionReleaseReader, ProductionReleaseReadPort, current_production_release_catalogue,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use sqlx::PgConnection;
use std::io::Write;

type Error = PgTransactionError<BusinessError>;
const MESSAGES: &str = "work.messages";

/// Apps package enforcement is an explicit local runtime setting.
pub fn messaging_attachment_package_mode(
    environment: &str,
) -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match std::env::var("ERPX_APPS_PACKAGE_ENFORCEMENT").as_deref() {
        Ok("disabled") | Err(std::env::VarError::NotPresent) => PackageEnforcementMode::Disabled,
        Ok("shadow") => PackageEnforcementMode::Shadow,
        Ok("enforced") => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled && !matches!(environment, "development" | "local") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

/// Run after all Messaging source leases and the selected Company grant lock.
/// The caller separately enforces the room's audience and re-runs this gate
/// after deferred access-audit effects, before releasing any bytes.
pub async fn require_messaging_attachment_history(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    scheduled_release: bool,
    now: TimestampMillis,
) -> Result<(), Error> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    require_selected_actor_current(connection, current, now.get()).await?;
    let company = &current.selection().workspace().company_id;
    if scheduled_release
        && !scheduled_pilot_module_released(connection, company, "collaboration", now).await?
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FEATURE_COMING_SOON",
            "Messages is not released for this Company.",
        )
        .into());
    }

    // Verify both Commercial table leases and the current serializable unit
    // before the bounded owner reader reads the selected Company's grants.
    bind_purchase_read_sources(connection).await?;
    let purchase = PgCapabilityDecisionReader::new(company.clone(), connection, catalogue)
        .require(MESSAGES, CapabilityPurpose::History, mode, now)
        .await?;
    if mode == PackageEnforcementMode::Shadow
        && let (Some(decision), Some(revision)) = (purchase.decision, purchase.revision)
    {
        let event = serde_json::json!({
            "event": "commercial.purchase.shadow",
            "phase": "read",
            "companyId": company.as_str(),
            "capability": MESSAGES,
            "purpose": "history",
            "code": decision.code.as_code(),
            "purchaseRevision": revision,
        });
        let mut output = std::io::stdout().lock();
        if serde_json::to_writer(&mut output, &event).is_ok() {
            let _ = output.write_all(b"\n");
        }
    }
    Ok(())
}

/// The scheduled predicate for ordinary pilot modules (including Collaboration
/// and Operations). Special release scopes have their own admission policy.
pub(crate) async fn scheduled_pilot_module_released(
    connection: &mut PgConnection,
    company: &CompanyId,
    module: &str,
    now: TimestampMillis,
) -> Result<bool, Error> {
    let rollout: Option<String> = sqlx::query_scalar(
        "SELECT rollout_state FROM company_feature_rollouts WHERE company_id=$1 AND module_id=$2",
    )
    .bind(company.as_str())
    .bind(module)
    .fetch_optional(&mut *connection)
    .await?;
    if rollout.as_deref() == Some("pilot")
        || (rollout.as_deref() == Some("available")
            && accepted_current_release(connection, company, now).await?)
    {
        return Ok(true);
    }
    engineering_release(connection, company).await
}

async fn accepted_current_release(
    connection: &mut PgConnection,
    company: &CompanyId,
    now: TimestampMillis,
) -> Result<bool, Error> {
    let artifact = crate::finance_production_release::current_software_version();
    if artifact == "unbuilt" || artifact.is_empty() {
        return Ok(false);
    }
    // The scheduled predicate additionally checks these live scope constraints.
    // Revision equality in the ProductionReleaseReader does not replace them.
    let eligible: bool = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM organization_nodes \
         WHERE company_id=$1 AND kind='branch' AND status='active')=1 \
         AND NOT EXISTS(SELECT 1 FROM finance_charts WHERE company_id=$1 AND base_currency<>'THB') \
         AND NOT EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=$1 AND currency<>'THB') \
         AND NOT EXISTS(SELECT 1 FROM pos_settings WHERE company_id=$1 AND currency<>'THB') \
         AND NOT EXISTS(SELECT 1 FROM pms_properties WHERE company_id=$1 \
             AND config_json::jsonb->>'currency' IS DISTINCT FROM 'THB') \
         AND NOT EXISTS(SELECT 1 FROM hr_pay_groups WHERE company_id=$1 AND status='active' \
             AND (country_code<>'TH' OR currency<>'THB'))",
    )
    .bind(company.as_str())
    .fetch_one(&mut *connection)
    .await?;
    if !eligible {
        return Ok(false);
    }
    let catalogue = current_production_release_catalogue()?;
    let acceptance = PgProductionReleaseReader::new(connection, &artifact, &catalogue)?
        .inspect(company, now)
        .await?;
    Ok(acceptance.accepted)
}

#[cfg(unix)]
async fn engineering_release(
    connection: &mut PgConnection,
    company: &CompanyId,
) -> Result<bool, Error> {
    use erpx_platform_administration_server::public::{
        legal_release::EngineeringReadConfiguration,
        native_engineering_database_identity::inspect_native_engineering_identity,
        native_engineering_verification_read::{
            ActiveVerificationQuery, PgEngineeringVerificationRead, read_active,
        },
        native_roster_snapshot::capture_attested_native_roster_snapshot,
    };

    const MAX_ATTESTATION_BYTES: usize = 16 * 1024 * 1024;
    let Ok(run) = std::env::var("ERPX_ENGINEERING_VERIFICATION_RUN") else {
        return Ok(false);
    };
    let configuration = EngineeringReadConfiguration {
        run,
        environment: std::env::var("ERPX_ENVIRONMENT").unwrap_or_default(),
        port: std::env::var("PORT").unwrap_or_default(),
        browser_simulation_port: std::env::var("ERPX_BROWSER_SIMULATION_PORT").unwrap_or_default(),
        data_directory: std::env::var_os("ERPX_DATA_DIR").unwrap_or_default().into(),
    };
    let artifact = crate::finance_production_release::current_software_version();
    let capture = || {
        capture_attested_native_roster_snapshot(&configuration, &artifact, MAX_ATTESTATION_BYTES)
    };
    let Some((attestation, roster)) = capture() else {
        return Ok(false);
    };
    let identity = inspect_native_engineering_identity(
        connection,
        attestation.run(),
        roster.as_ref().map(|snapshot| snapshot.roster()),
    )
    .await?;
    if !identity.matches() {
        return Ok(false);
    }
    let active = read_active(
        &mut PgEngineeringVerificationRead::new(connection),
        &ActiveVerificationQuery {
            company_id: company.as_str(),
            run: attestation.run(),
            source_fingerprint: attestation.source_fingerprint(),
            software_version: attestation.software_version(),
            file_manifest_sha256: attestation.file_manifest_sha256(),
        },
    )
    .await?;
    if !active {
        return Ok(false);
    }
    identity.require_current(connection).await?;
    Ok(capture().as_ref() == Some(&(attestation, roster)))
}

#[cfg(not(unix))]
async fn engineering_release(
    _connection: &mut PgConnection,
    _company: &CompanyId,
) -> Result<bool, Error> {
    Ok(false)
}
