//! Generic Support Incident link content in the selected, source-leased Holding unit.
use crate::{
    field_attachment_link_routing::{WithdrawLinkRoute, inspect_withdraw_link_routing},
    files_object_store::HoldingOriginalStore,
    incident_attachment_policy::require_incident_attachment_read,
    incident_attachment_sources::{
        lock_incident_attachment_company_grants, read_incident_attachment_sources,
    },
    supplier_bill_attachment_content::{link_missing, read_bytes, read_link, visible_link},
};
use erpx_commercial_server::public::purchases::{CommercialCatalogue, PackageEnforcementMode};
use erpx_files_server::public::{
    attachment_content::{
        ContentVariant, read_private_attachment_denial_audits, read_private_attachment_source,
    },
    attachment_http::AttachmentContentHttpReply,
};
use erpx_identity_access_server::public::{
    effective_authority::AuthorizedWorkContext,
    selected_command_authority::require_selected_actor_current,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind, RecordId};
use sqlx::{AssertSqlSafe, PgConnection};
use std::{collections::HashSet, sync::Arc};

type Error = PgTransactionError<BusinessError>;
const TARGET: &str = "support_incident";

#[derive(Clone)]
pub(crate) struct IncidentAttachmentContentConfiguration {
    pub(crate) store: Option<Arc<HoldingOriginalStore>>,
    pub(crate) catalogue: Arc<CommercialCatalogue>,
    pub(crate) mode: Result<PackageEnforcementMode, BusinessError>,
    pub(crate) scheduled_release: bool,
    pub(crate) read_only: bool,
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "SUPPORT_INCIDENT_FILE_READ_CHANGED",
        "The original incident, eligible owner/reviewer, linked source or current account changed during its private read.",
    )
}

pub(crate) struct IncidentLinkRead<'a, C> {
    pub(crate) connection: &'a mut PgConnection,
    pub(crate) current: &'a AuthorizedWorkContext,
    pub(crate) company: &'a CompanyId,
    pub(crate) config: &'a IncidentAttachmentContentConfiguration,
    pub(crate) clock: &'a C,
    pub(crate) link_id: &'a str,
    pub(crate) variant: ContentVariant,
    pub(crate) expected_attachment: Option<&'a RecordId>,
}

/// A committed denial is returned as an inner error. A failed final
/// authority, source, or audit check aborts the entire outer transaction.
pub(crate) async fn read_incident_link_content<C: Clock>(
    read: IncidentLinkRead<'_, C>,
) -> Result<Result<Option<AttachmentContentHttpReply>, BusinessError>, Error> {
    let IncidentLinkRead {
        connection,
        current,
        company,
        config,
        clock,
        link_id,
        variant,
        expected_attachment,
    } = read;
    let id = RecordId::new(link_id)?;
    lock_incident_attachment_company_grants(connection, company).await?;
    let Some(witness) = read_private_attachment_source(connection, company, &id)
        .await?
        .filter(|source| source.target_type == TARGET)
    else {
        return Ok(Ok(None));
    };
    let routing = inspect_withdraw_link_routing(connection, company, link_id).await?;
    if routing.route() != WithdrawLinkRoute::Generic {
        return Err(changed().into());
    }
    let incident_id = RecordId::new(witness.target_id.clone())?;
    let before =
        read_incident_attachment_sources(connection, company, &incident_id, current.user_id())
            .await?;
    let Some(source) = read_link(connection, company, link_id, TARGET).await? else {
        return Err(changed().into());
    };
    if let Some(expected) = expected_attachment
        && source.attachment_id.as_deref() != Some(expected.as_str())
    {
        return Err(changed().into());
    }
    let Some(attachment_id) = source.attachment_id.as_deref() else {
        return Ok(Err(link_missing()));
    };

    let result = async {
        visible_link(&source, current, config.read_only)?;
        if witness.purpose_key != "incident_evidence" || witness.component_kind != "action" {
            return Err(BusinessError::invalid(
                "ATTACHMENT_POLICY_UNKNOWN",
                "This file purpose is not registered for the selected record and context.",
            )
            .into());
        }
        let scope = require_incident_attachment_read(
            connection,
            current,
            &config.catalogue,
            config.mode.clone()?,
            &incident_id,
            clock.now(),
        )
        .await?;
        if &scope.company_id != company || before.is_none() {
            return Err(changed().into());
        }
        let bytes = read_bytes(config.store.as_deref(), &source, variant).await?;
        Ok::<_, Error>((bytes, scope))
    }
    .await;
    let (outcome, reason) = match &result {
        Ok(_) => ("allowed", None),
        Err(PgTransactionError::Business(error))
            if matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
                || matches!(error.code, "ATTACHMENT_NOT_AVAILABLE" | "FILE_UNAVAILABLE") =>
        {
            ("denied", Some(error.code))
        }
        _ => return result.map(|(bytes, _)| Ok(Some(bytes))),
    };
    let previous_denials = if reason.is_some() {
        read_private_attachment_denial_audits(connection, company, current.user_id(), &id)
            .await?
            .into_iter()
            .map(|audit| audit.id)
            .collect::<HashSet<_>>()
    } else {
        HashSet::new()
    };
    let audit_id = format!("attachment-access-{}", uuid::Uuid::new_v4());
    let created_at = clock.now().get();
    sqlx::query(
        "INSERT INTO attachment_access_events \
         (id,company_id,attachment_id,link_id,actor_id,variant,outcome,reason,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(&audit_id)
    .bind(company.as_str())
    .bind(attachment_id)
    .bind(id.as_str())
    .bind(current.user_id().as_str())
    .bind(variant.as_str())
    .bind(outcome)
    .bind(reason)
    .bind(created_at)
    .execute(&mut *connection)
    .await?;
    for statement in [
        "SET CONSTRAINTS finance_book_projection IMMEDIATE",
        "SET CONSTRAINTS finance_book_projection DEFERRED",
        "SET CONSTRAINTS ALL IMMEDIATE",
    ] {
        sqlx::query(AssertSqlSafe(statement))
            .execute(&mut *connection)
            .await?;
    }

    let now = clock.now();
    require_selected_actor_current(connection, current, now.get())
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(_) => changed().into(),
            error => error,
        })?;
    if let Ok((_, before_scope)) = &result {
        let after_scope = require_incident_attachment_read(
            connection,
            current,
            &config.catalogue,
            config.mode.clone()?,
            &incident_id,
            now,
        )
        .await?;
        if &after_scope != before_scope {
            return Err(changed().into());
        }
    }
    routing.require_current(connection).await?;
    if read_private_attachment_source(connection, company, &id)
        .await?
        .as_ref()
        != Some(&witness)
        || read_incident_attachment_sources(connection, company, &incident_id, current.user_id())
            .await?
            != before
    {
        return Err(changed().into());
    }
    if let Some(reason) = reason {
        let denials =
            read_private_attachment_denial_audits(connection, company, current.user_id(), &id)
                .await?;
        let mut added = denials
            .iter()
            .filter(|denial| !previous_denials.contains(&denial.id));
        if !added
            .next()
            .is_some_and(|denial| denial.id == audit_id && denial.reason.as_deref() == Some(reason))
            || added.next().is_some()
        {
            return Err(changed().into());
        }
    }
    let audit_retained: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM attachment_access_events WHERE id=$1 AND company_id=$2 \
         AND attachment_id=$3 AND link_id=$4 AND actor_id=$5 AND variant=$6 AND outcome=$7 \
         AND reason IS NOT DISTINCT FROM $8 AND created_at=$9)",
    )
    .bind(&audit_id)
    .bind(company.as_str())
    .bind(attachment_id)
    .bind(id.as_str())
    .bind(current.user_id().as_str())
    .bind(variant.as_str())
    .bind(outcome)
    .bind(reason)
    .bind(created_at)
    .fetch_one(connection)
    .await?;
    if !audit_retained {
        return Err(changed().into());
    }
    match result {
        Ok((bytes, _)) => Ok(Ok(Some(bytes))),
        Err(PgTransactionError::Business(error)) => Ok(Err(error)),
        Err(error) => Err(error),
    }
}
