use crate::procurement_rfq_access::{RfqRequestTeamHandler, rfq_request_team_handlers};
use crate::procurement_rfq_approval::{RfqPriorReviewer, rfq_prior_reviewer};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::rfq_request_membership::{
    rfq_request_service_member, rfq_request_service_owner,
};
use erpx_organization_server::public::rfq_request_scope::{
    rfq_scope_branch, rfq_scope_company, rfq_scope_department,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_records_server::public::rfq_request_source::CurrentRfqQuotationRow;
use erpx_support_server::public::rfq_request_access::rfq_in_service_workspace;
#[path = "rfq-designated-step.rs"]
mod designated;
use designated::{RfqDesignatedStep, rfq_designated_step};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

pub(crate) async fn validate_rfq_request_service_scope(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    source: &CurrentRfqQuotationRow,
) -> Result<(), Error> {
    let w = current.selection().workspace();
    if source.company() != &w.company_id {
        return Err(PersistenceError::new("RFQ_REQUEST_COMPANY_MISMATCH").into());
    }
    source.require_current(&mut *c).await?;
    let row: serde_json::Value = serde_json::from_str(
        source
            .image_json()
            .ok_or_else(|| PersistenceError::new("RFQ_REQUEST_IMAGE_INVALID"))?,
    )
    .map_err(|_| PersistenceError::new("RFQ_REQUEST_IMAGE_INVALID"))?;
    let branch = row.get("branch_id").and_then(|v| v.as_str());
    let department = row.get("department_id").and_then(|v| v.as_str());
    if !rfq_in_service_workspace(
        w.company_id.as_str(),
        w.branch_id.as_ref().map(|id| id.as_str()),
        w.department_id.as_ref().map(|id| id.as_str()),
        w.company_id.as_str(),
        branch,
        department,
    ) || !rfq_request_service_member(
        &mut *c,
        w.company_id.as_str(),
        current.user_id().as_str(),
        branch,
        department,
    )
    .await?
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "REQUEST_SCOPE_FORBIDDEN",
            "Choose a location within your authorized workspace.",
        )
        .into());
    }
    if !rfq_scope_company(&mut *c, w.company_id.as_str()).await? {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "COMPANY_UNAVAILABLE",
            "The company is unavailable.",
        )
        .into());
    }
    if let Some(branch) = branch.filter(|v| !v.is_empty())
        && !rfq_scope_branch(&mut *c, w.company_id.as_str(), branch).await? {
            return Err(
                BusinessError::invalid("LOCATION_INVALID", "Select an active branch.").into(),
            );
        }
    if let Some(department) = department.filter(|v| !v.is_empty())
        && !rfq_scope_department(&mut *c, w.company_id.as_str(), branch, department).await? {
            return Err(BusinessError::invalid(
                "LOCATION_INVALID",
                "Select a department in this branch.",
            )
            .into());
        }
    source.require_current(c).await?;
    Ok(())
}

#[allow(dead_code)]
pub(crate) enum RfqInitialRequestAccess {
    Missing,
    JsonSyntax,
    PropertyTypeError,
    RuntimeCoercionUnproven,
    DepartmentPolicyRequired,
    NotFound,
    ApprovalRouteRequired {
        owner: bool,
        handlers: Vec<RfqRequestTeamHandler>,
    },
    DetailRequired {
        owner: bool,
        handlers: Vec<RfqRequestTeamHandler>,
    },
}

pub(crate) async fn initial_rfq_request_access(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    source: &CurrentRfqQuotationRow,
    policy_now: i64,
) -> Result<RfqInitialRequestAccess, Error> {
    let workspace = current.selection().workspace();
    if source.company() != &workspace.company_id {
        return Err(PersistenceError::new("RFQ_REQUEST_COMPANY_MISMATCH").into());
    }
    source.require_current(&mut *c).await?;
    let Some(image) = source.image_json() else {
        return Ok(RfqInitialRequestAccess::Missing);
    };
    let row: serde_json::Value = serde_json::from_str(image)
        .map_err(|_| PersistenceError::new("RFQ_REQUEST_IMAGE_INVALID"))?;
    let approval = row
        .get("approval_json")
        .and_then(|v| v.as_str())
        .ok_or_else(|| PersistenceError::new("RFQ_REQUEST_IMAGE_INVALID"))?;
    let designated = rfq_designated_step(approval, |id| current.same_person_user_raw(id));
    let result = match designated {
        RfqDesignatedStep::JsonSyntax => RfqInitialRequestAccess::JsonSyntax,
        RfqDesignatedStep::NullProperty | RfqDesignatedStep::PropertyKeyTypeError => {
            RfqInitialRequestAccess::PropertyTypeError
        }
        RfqDesignatedStep::RuntimeCoercionUnproven => {
            RfqInitialRequestAccess::RuntimeCoercionUnproven
        }
        RfqDesignatedStep::DepartmentPolicy => RfqInitialRequestAccess::DepartmentPolicyRequired,
        RfqDesignatedStep::None => {
            let branch = row.get("branch_id").and_then(|v| v.as_str());
            let department = row.get("department_id").and_then(|v| v.as_str());
            let in_workspace = rfq_in_service_workspace(
                workspace.company_id.as_str(),
                workspace.branch_id.as_ref().map(|id| id.as_str()),
                workspace.department_id.as_ref().map(|id| id.as_str()),
                workspace.company_id.as_str(),
                branch,
                department,
            );
            if !in_workspace
                || !rfq_request_service_member(
                    &mut *c,
                    workspace.company_id.as_str(),
                    current.user_id().as_str(),
                    branch,
                    department,
                )
                .await?
            {
                RfqInitialRequestAccess::NotFound
            } else {
                let owner = rfq_request_service_owner(
                    &mut *c,
                    current.selection().assignment().id.as_str(),
                    workspace.company_id.as_str(),
                    policy_now,
                )
                .await?;
                let team = row.get("team_id").and_then(|v| v.as_str());
                let handlers = rfq_request_team_handlers(
                    &mut *c,
                    workspace.company_id.as_str(),
                    branch,
                    department,
                    team,
                )
                .await?;
                let state = row
                    .get("state")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| PersistenceError::new("RFQ_REQUEST_IMAGE_INVALID"))?;
                if state == "awaiting_approval" {
                    RfqInitialRequestAccess::ApprovalRouteRequired { owner, handlers }
                } else {
                    let own = ["requester_user_id", "created_by"].iter().any(|key| {
                        row.get(*key)
                            .and_then(|v| v.as_str())
                            .is_some_and(|id| current.same_person_user_raw(id))
                    });
                    let member = handlers
                        .iter()
                        .any(|handler| handler.user_id == current.user_id().as_str());
                    let visible = if own || owner || member {
                        RfqPriorReviewer::Yes
                    } else {
                        rfq_prior_reviewer(approval, |id| current.same_person_user_raw(id))
                    };
                    match visible {
                        RfqPriorReviewer::Yes => {
                            RfqInitialRequestAccess::DetailRequired { owner, handlers }
                        }
                        RfqPriorReviewer::No => RfqInitialRequestAccess::NotFound,
                        RfqPriorReviewer::JsonSyntax => RfqInitialRequestAccess::JsonSyntax,
                        RfqPriorReviewer::PropertyTypeError => {
                            RfqInitialRequestAccess::PropertyTypeError
                        }
                    }
                }
            }
        }
    };
    source.require_current(c).await?;
    Ok(result)
}


