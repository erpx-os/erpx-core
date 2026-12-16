//! Selected Holding transaction for verified private Brand file bytes.
use crate::{
    brand_identity::brand_actor,
    field_attachment_link_routing::{WithdrawLinkRoute, inspect_withdraw_link_routing},
    files_object_store::HoldingOriginalStore,
    messaging_attachment_leases::lock_private_file_authority_sources,
    supplier_bill_attachment_content::{link_missing, read_bytes, read_link, visible_link},
};
use erpx_brand_server::public::branding::{
    BrandAttachmentAccess, BrandAttachmentTarget, PgBranding,
    lock_brand_attachment_witness_sources, read_brand_attachment_witness,
};
use erpx_commercial_server::public::purchase_command_boundary::lock_company_purchase_advisory_sources;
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
use erpx_platform_administration_server::public::{
    scheduled_engineering_sources::lock_scheduled_engineering_sources,
    scheduled_release_sources::lock_scheduled_release_sources,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind, RecordId};
use sqlx::{AssertSqlSafe, PgConnection};
use std::{collections::HashSet, sync::Arc};

type Error = PgTransactionError<BusinessError>;

#[derive(Clone)]
pub(crate) struct BrandAttachmentContentConfiguration {
    pub(crate) store: Option<Arc<HoldingOriginalStore>>,
    pub(crate) scheduled_release: bool,
    pub(crate) read_only: bool,
}

pub(crate) async fn lock_brand_content_sources(
    connection: &mut PgConnection,
    scheduled_release: bool,
) -> Result<(), Error> {
    for sql in [
        "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE NOWAIT",
        "LOCK TABLE company_package_history_rights IN SHARE MODE NOWAIT",
    ] {
        sqlx::query(sql)
            .execute(&mut *connection)
            .await
            .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    }
    lock_brand_attachment_witness_sources(connection).await?;
    lock_private_file_authority_sources(connection).await?;
    if scheduled_release {
        sqlx::query("LOCK TABLE company_feature_rollouts IN SHARE MODE NOWAIT")
            .execute(&mut *connection)
            .await
            .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
        lock_scheduled_release_sources(connection).await?;
        lock_scheduled_engineering_sources(connection).await?;
    }
    Ok(())
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "BRAND_FILE_READ_CHANGED",
        "The original Brand evidence, organization source or current account changed during its private read.",
    )
}

fn attachment_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_FILE_READ_CHANGED",
        "The private file routing, evidence or current authority changed while it was being read.",
    )
}

pub(crate) struct BrandLinkRead<'a, C> {
    pub(crate) connection: &'a mut PgConnection,
    pub(crate) current: &'a AuthorizedWorkContext,
    pub(crate) company: &'a CompanyId,
    pub(crate) config: &'a BrandAttachmentContentConfiguration,
    pub(crate) clock: &'a C,
    pub(crate) link_id: &'a str,
    pub(crate) variant: ContentVariant,
    pub(crate) expected_attachment: Option<&'a RecordId>,
}

/// The reply, audit row and final selected/owner witness all come from the same
/// Holding transaction. A stable denial commits its audit before being returned.
pub(crate) async fn read_brand_link_content<C: Clock>(
    read: BrandLinkRead<'_, C>,
) -> Result<Result<Option<AttachmentContentHttpReply>, BusinessError>, Error> {
    let BrandLinkRead {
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
    lock_company_purchase_advisory_sources(connection, company).await?;
    let Some(witness) = read_private_attachment_source(connection, company, &id).await? else {
        return Ok(Ok(None));
    };
    let Some(target) = BrandAttachmentTarget::parse(&witness.target_type) else {
        return Ok(Ok(None));
    };
    let routing = inspect_withdraw_link_routing(connection, company, link_id).await?;
    if routing.route() == WithdrawLinkRoute::Field {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "FIELD_FILES_NATIVE_REQUIRED",
            "The native Field file service is required.",
        )
        .into());
    }
    if routing.route() != WithdrawLinkRoute::Generic {
        return Err(changed().into());
    }
    let actor = brand_actor(current)?;
    let before =
        read_brand_attachment_witness(connection, company, target, &witness.target_id).await?;
    let Some(source) = read_link(connection, company, link_id, &witness.target_type).await? else {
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
    let previous_denials =
        read_private_attachment_denial_audits(connection, company, current.user_id(), &id)
            .await?
            .into_iter()
            .map(|audit| audit.id)
            .collect::<HashSet<_>>();

    let result = async {
        visible_link(&source, current, config.read_only)?;
        let valid_purpose = match target {
            BrandAttachmentTarget::Holding | BrandAttachmentTarget::Branch => {
                matches!(witness.purpose_key.as_str(), "primary" | "inverse")
            }
            BrandAttachmentTarget::CompanyStorefront => witness.purpose_key == "logo",
        };
        if witness.component_kind != "publication" || !valid_purpose {
            return Err(BusinessError::invalid(
                "ATTACHMENT_POLICY_UNKNOWN",
                "This file purpose is not registered for the selected record and context.",
            )
            .into());
        }
        PgBranding::new(connection, &actor, clock.now().get())
            .authorize_attachment_target(target, &witness.target_id, BrandAttachmentAccess::Read)
            .await?;
        Ok::<_, Error>(read_bytes(config.store.as_deref(), &source, variant).await?)
    }
    .await;
    let (outcome, reason) = match &result {
        Ok(_) => ("allowed", None),
        Err(PgTransactionError::Business(error))
            if matches!(
                error.kind,
                FailureKind::Forbidden | FailureKind::NotFound | FailureKind::Unavailable
            ) || error.code == "ATTACHMENT_NOT_AVAILABLE" =>
        {
            ("denied", Some(error.code))
        }
        _ => return result.map(|bytes| Ok(Some(bytes))),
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
    let denial_witness = if let Some(reason) = reason {
        let denials =
            read_private_attachment_denial_audits(connection, company, current.user_id(), &id)
                .await?;
        let mut added = denials
            .into_iter()
            .filter(|denial| !previous_denials.contains(&denial.id));
        let Some(denial) = added
            .next()
            .filter(|denial| denial.id == audit_id && denial.reason.as_deref() == Some(reason))
        else {
            return Err(changed().into());
        };
        if added.next().is_some() {
            return Err(changed().into());
        }
        Some(denial)
    } else {
        None
    };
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
    if result.is_ok() {
        PgBranding::new(connection, &actor, now.get())
            .authorize_attachment_target(target, &witness.target_id, BrandAttachmentAccess::Read)
            .await?;
    }
    routing.require_current(connection).await.map_err(|error| {
        if matches!(&error, PgTransactionError::Business(reason) if reason.code == "FIELD_LINK_ROUTE_CHANGED") {
            changed().into()
        } else {
            error
        }
    })?;
    let after = read_private_attachment_source(connection, company, &id)
        .await?
        .ok_or_else(attachment_changed)?;
    if after.set_id != witness.set_id
        || after.target_type != witness.target_type
        || after.target_id != witness.target_id
        || after.purpose_key != witness.purpose_key
        || after.component_kind != witness.component_kind
        || after.component_ref != witness.component_ref
    {
        return Err(attachment_changed().into());
    }
    if after != witness
        || read_brand_attachment_witness(connection, company, target, &witness.target_id).await?
            != before
    {
        return Err(changed().into());
    }
    if let Some(denial) = denial_witness {
        let retained =
            read_private_attachment_denial_audits(connection, company, current.user_id(), &id)
                .await?
                .into_iter()
                .find(|event| event.id == audit_id);
        if retained.as_ref() != Some(&denial) {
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
        Ok(bytes) => Ok(Ok(Some(bytes))),
        Err(PgTransactionError::Business(error)) => Ok(Err(error)),
        Err(error) => Err(error),
    }
}
