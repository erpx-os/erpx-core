//! Same-transaction authority for reading Files attached to Support Incidents.

use erpx_commercial_server::public::{
    capability_decision::PgCapabilityDecisionReader,
    purchases::{CommercialCatalogue, PackageEnforcementMode, bind_purchase_read_sources},
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use erpx_support_server::public::support_ticket_read::{SupportReadScope, read_incident_detail};
use sqlx::PgConnection;
use std::io::Write;

type Error = PgTransactionError<BusinessError>;
const INCIDENTS: &str = "support.incidents";

#[derive(Debug, PartialEq, Eq)]
pub struct IncidentAttachmentScope {
    pub company_id: CompanyId,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// The Support package rollout defaults to disabled and may only run locally.
#[cfg(feature = "private-field-api")]
pub fn incident_attachment_package_mode(
    environment: &str,
) -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match std::env::var("ERPX_SUPPORT_PACKAGE_ENFORCEMENT").as_deref() {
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
    if mode != PackageEnforcementMode::Disabled && environment != "local" {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

/// Run on the prepared Holding transaction, after selecting the current actor
/// and locking the Company's grants, both before bytes and after access audit.
pub async fn require_incident_attachment_read(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    incident: &RecordId,
    now: TimestampMillis,
) -> Result<IncidentAttachmentScope, Error> {
    let selection = current.selection();
    let workspace = selection.workspace();
    let company = &workspace.company_id;
    if mode != PackageEnforcementMode::Disabled {
        bind_purchase_read_sources(connection).await?;
        let purchase = PgCapabilityDecisionReader::new(company.clone(), connection, catalogue)
            .access(INCIDENTS, mode, now)
            .await?;
        if mode == PackageEnforcementMode::Shadow {
            let mut output = std::io::stdout().lock();
            for (purpose, code) in [
                ("new-work", purchase.codes.new_work),
                ("settle-existing", purchase.codes.settle_existing),
                ("history", purchase.codes.history),
            ] {
                let event = serde_json::json!({
                    "event": "commercial.purchase.shadow",
                    "phase": "read",
                    "companyId": company.as_str(),
                    "capability": INCIDENTS,
                    "purpose": purpose,
                    "code": code.as_code(),
                    "purchaseRevision": purchase.revision,
                });
                if serde_json::to_writer(&mut output, &event).is_ok() {
                    let _ = output.write_all(b"\n");
                }
            }
        }
        if !purchase.history {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                purchase.codes.history.as_code(),
                "This package does not permit the requested work.",
            )
            .into());
        }
    }

    if !current.has_permission("support.read") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        )
        .into());
    }
    let assignment = selection.assignment();
    let scope = SupportReadScope {
        company_id: company.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        support_read: true,
        records_read: current.has_permission("records.read"),
        support_create: current.has_permission("support.create"),
        support_work: current.has_permission("support.work"),
        support_manage: current.has_permission("support.manage"),
        commerce_read: current.has_permission("commerce.read"),
    };
    let row = read_incident_detail(connection, &scope, incident.as_str())
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "SUPPORT_INCIDENT_NOT_FOUND",
                "Incident is not available in this scope.",
            )
        })?;

    let manager = scope.support_manage && row["reviewer_eligible"].as_i64().unwrap_or(0) > 0;
    let assigned = scope.support_work
        && row["owner_id"].as_str() == Some(current.user_id().as_str())
        && row["owner_eligible"].as_i64().unwrap_or(0) > 0;
    if !manager && !assigned {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "INCIDENT_ATTACHMENT_FORBIDDEN",
            "Incident files are limited to the current owner and eligible Support managers.",
        )
        .into());
    }

    Ok(IncidentAttachmentScope {
        company_id: company.clone(),
        branch_id: row["branch_id"].as_str().map(str::to_owned),
        department_id: row["department_id"].as_str().map(str::to_owned),
        version: row["version"]
            .as_i64()
            .ok_or_else(|| PersistenceError::new("SUPPORT_INCIDENT_FILE_READ_INVALID_VERSION"))?,
    })
}
