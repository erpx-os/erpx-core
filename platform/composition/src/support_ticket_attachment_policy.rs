//! Same-unit Support Ticket attachment authorization, including Records origins.

use erpx_commercial_server::public::{
    capability_decision::PgCapabilityDecisionReader,
    purchases::{CommercialCatalogue, PackageEnforcementMode, bind_purchase_read_sources},
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, FailureKind, RecordId, SourceRecordKind, TimestampMillis,
};
use erpx_pos_server::public::record_source::{PosSaleReadScope, pos_sale_visible_for_assignment};
use erpx_support_server::public::support_ticket_read::{SupportReadScope, read_ticket_detail};
use serde_json::Value;
use sqlx::PgConnection;
use std::io::Write;

type Error = PgTransactionError<BusinessError>;

#[derive(Clone)]
pub struct TicketAttachmentPackageModes {
    support: Result<PackageEnforcementMode, BusinessError>,
    pos: Result<PackageEnforcementMode, BusinessError>,
    pms: Result<PackageEnforcementMode, BusinessError>,
}

impl TicketAttachmentPackageModes {
    pub fn from_environment(environment: &str) -> Self {
        Self {
            support: package_mode("ERPX_SUPPORT_PACKAGE_ENFORCEMENT", environment),
            pos: package_mode("ERPX_POS_PACKAGE_ENFORCEMENT", environment),
            pms: package_mode("ERPX_PMS_PACKAGE_ENFORCEMENT", environment),
        }
    }
}

fn package_mode(key: &str, environment: &str) -> Result<PackageEnforcementMode, BusinessError> {
    use PackageEnforcementMode::{Disabled, Enforced, Shadow};
    let mode = match std::env::var(key).as_deref() {
        Ok("disabled") | Err(std::env::VarError::NotPresent) => Disabled,
        Ok("shadow") => Shadow,
        Ok("enforced") => Enforced,
        _ => {
            return Err(package_error(
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != Disabled && !matches!(environment, "local" | "development") {
        return Err(package_error(
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

fn package_error(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

async fn purchase_history(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    capability: &str,
    now: TimestampMillis,
) -> Result<Option<&'static str>, Error> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(None);
    }
    bind_purchase_read_sources(connection).await?;
    let company = &current.selection().workspace().company_id;
    let access = PgCapabilityDecisionReader::new(company.clone(), connection, catalogue)
        .access(capability, mode, now)
        .await?;
    if mode == PackageEnforcementMode::Shadow {
        let mut output = std::io::stdout().lock();
        for (purpose, code) in [
            ("new-work", access.codes.new_work),
            ("settle-existing", access.codes.settle_existing),
            ("history", access.codes.history),
        ] {
            let event = serde_json::json!({
                "event": "commercial.purchase.shadow",
                "phase": "read",
                "companyId": company.as_str(),
                "capability": capability,
                "purpose": purpose,
                "code": code.as_code(),
                "purchaseRevision": access.revision,
            });
            if serde_json::to_writer(&mut output, &event).is_ok() {
                let _ = output.write_all(b"\n");
            }
        }
    }
    Ok((!access.history).then(|| access.codes.history.as_code()))
}

fn support_scope(current: &AuthorizedWorkContext) -> SupportReadScope {
    let workspace = current.selection().workspace();
    let assignment = current.selection().assignment();
    SupportReadScope {
        company_id: workspace.company_id.clone(),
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
        support_read: current.has_permission("support.read"),
        records_read: current.has_permission("records.read"),
        support_create: current.has_permission("support.create"),
        support_work: current.has_permission("support.work"),
        support_manage: current.has_permission("support.manage"),
        commerce_read: current.has_permission("commerce.read"),
    }
}

fn hidden_origin() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "SUPPORT_TICKET_NOT_FOUND",
        "Ticket source is unavailable in this scope.",
    )
}

fn invalid_origin() -> BusinessError {
    BusinessError::invalid("SOURCE_RECORD_INVALID", "Unsupported source record.")
}

fn parsed_origin(row: &Value) -> Result<Option<(SourceRecordKind, RecordId)>, BusinessError> {
    let Some(raw) = row["source_record_json"]
        .as_str()
        .filter(|raw| !raw.is_empty())
    else {
        return Ok(None);
    };
    let value: Value = serde_json::from_str(raw).map_err(|_| invalid_origin())?;
    let kind = value["kind"].as_str().ok_or_else(invalid_origin)?;
    let id = value["id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.encode_utf16().count() <= 180)
        .ok_or_else(invalid_origin)?;
    Ok(Some((
        SourceRecordKind::parse(kind).map_err(|_| invalid_origin())?,
        RecordId::new(id).map_err(|_| invalid_origin())?,
    )))
}

async fn origin_visible(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    modes: &TicketAttachmentPackageModes,
    kind: SourceRecordKind,
    id: &RecordId,
    now: TimestampMillis,
) -> Result<bool, Error> {
    let workspace = current.selection().workspace();
    let assignment = current.selection().assignment();
    match kind {
        SourceRecordKind::PosSale | SourceRecordKind::PmsRecord => {
            let pos = kind == SourceRecordKind::PosSale;
            if workspace.department_id.is_some()
                || !current.has_permission(if pos { "pos.read" } else { "pms.read" })
            {
                return Ok(false);
            }
            let (mode, capability) = if pos {
                (&modes.pos, "pos.sales")
            } else {
                (&modes.pms, "pms.front-desk")
            };
            if purchase_history(
                connection,
                current,
                catalogue,
                mode.clone()?,
                capability,
                now,
            )
            .await?
            .is_some()
            {
                return Ok(false);
            }
            if pos {
                pos_sale_visible_for_assignment(
                    connection,
                    id,
                    PosSaleReadScope {
                        company_id: &workspace.company_id,
                        branch_id: workspace.branch_id.as_ref(),
                        department_id: workspace.department_id.as_ref(),
                        assignment_id: &assignment.id,
                        user_id: current.user_id(),
                        role: &assignment.role,
                    },
                )
                .await
            } else {
                erpx_pms_server::public::record_source::pms_record_source_visible(
                    connection,
                    erpx_pms_server::public::record_source::PmsRecordVisible {
                        company: &workspace.company_id,
                        id,
                        branch: workspace.branch_id.as_ref().map(|id| id.as_str()),
                        department: None,
                        user: current.user_id(),
                        assignment: Some(&assignment.id),
                        can: |permission: &str| current.has_permission(permission),
                    },
                )
                .await
            }
        }
        SourceRecordKind::Asset => {
            if !current.has_permission("records.read")
                || !current.modules().iter().any(|module| module == "assets")
            {
                return Ok(false);
            }
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "ASSET_RECORD_SOURCE_NATIVE_UNIT_REQUIRED",
                "This Asset-linked operation requires the native Records transaction.",
            )
            .into())
        }
        // Migration 1048 admits only typed POS, PMS and Asset Ticket
        // origins. A Staff Task origin belongs to the separate Staff
        // Task Files owner (`staff_task_record_origin`) and must never
        // be admitted as a persisted Ticket source here.
        SourceRecordKind::StaffTask => Err(invalid_origin().into()),
        _ => Err(invalid_origin().into()),
    }
}

/// Visibility seam entry for the Files Support facts bind
/// (`support_ticket_files_bind`): replays [`origin_visible`] for the
/// persisted Ticket kinds (POS, PMS, Asset). The `staff_task` kind
/// never reaches this helper — the bind routes it to
/// `support_ticket_staff_task_origin` helpers, and a persisted
/// `staff_task` Ticket origin stays `invalid_origin` above
/// (migration 1048).
pub(crate) async fn support_ticket_source_visible(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    modes: &TicketAttachmentPackageModes,
    kind: SourceRecordKind,
    id: &RecordId,
    now: TimestampMillis,
) -> Result<bool, Error> {
    origin_visible(connection, current, catalogue, modes, kind, id, now).await
}

/// Require Ticket visibility (including any linked Records source) before
/// applying the requested private evidence purpose.
pub async fn require_support_ticket_attachment_read(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    modes: &TicketAttachmentPackageModes,
    ticket: &RecordId,
    purpose: &str,
    now: TimestampMillis,
) -> Result<(), Error> {
    if let Some(code) = purchase_history(
        connection,
        current,
        catalogue,
        modes.support.clone()?,
        "support.tickets",
        now,
    )
    .await?
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            code,
            "This package does not permit the requested work.",
        )
        .into());
    }
    let scope = support_scope(current);
    if !scope.support_read && !scope.records_read {
        current.require_permission("records.read")?;
    }
    let row = read_ticket_detail(connection, &scope, ticket.as_str())
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                if scope.support_read {
                    FailureKind::NotFound
                } else {
                    FailureKind::Forbidden
                },
                "SUPPORT_TICKET_NOT_FOUND",
                "Ticket not found in this scope.",
            )
        })?;

    // The Holding source constraint requires typed Tickets to be POS, PMS,
    // or Asset. General, sales order and Field intake have no typed source.
    // Staff Task is not a Ticket source (migration 1048); its Records
    // origin is composed separately for the Staff Task Files owner.
    if let Some((kind, id)) = parsed_origin(&row)?
        && !origin_visible(connection, current, catalogue, modes, kind, &id, now).await?
    {
        return Err(hidden_origin().into());
    }

    let assigned = scope.support_work
        && row["owner_id"].as_str() == Some(current.user_id().as_str())
        && row["owner_eligible"].as_i64().unwrap_or(0) > 0;
    if purpose == "internal_evidence" && !scope.support_manage && !assigned {
        return Err(BusinessError::new(
            FailureKind::Forbidden, "ATTACHMENT_FORBIDDEN",
            "Internal evidence is limited to the current assigned Support colleague and Support managers.",
        ).into());
    }
    Ok(())
}
