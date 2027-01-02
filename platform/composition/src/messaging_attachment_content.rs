//! Generic Messaging link content in the selected, source-leased Holding unit.
use crate::{
    field_attachment_link_routing::{WithdrawLinkRoute, inspect_withdraw_link_routing},
    files_object_store::HoldingOriginalStore,
    messaging_attachment_history::require_messaging_attachment_history,
    messaging_attachment_leases::lock_messaging_attachment_company_grants,
    supplier_bill_attachment_content::{link_missing, read_bytes, read_link, visible_link},
};
use erpx_collaboration_server::public::messaging_attachment_source::{
    may_read_messaging_attachment_room, read_messaging_attachment_source,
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
const TARGET: &str = "messaging_room";

#[derive(Clone)]
pub(crate) struct MessagingAttachmentContentConfiguration {
    pub(crate) store: Option<Arc<HoldingOriginalStore>>,
    pub(crate) catalogue: Arc<CommercialCatalogue>,
    pub(crate) mode: Result<PackageEnforcementMode, BusinessError>,
    pub(crate) scheduled_release: bool,
    pub(crate) read_only: bool,
}

fn room_changed(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MESSAGING_FILE_READ_CHANGED",
        message,
    )
}

async fn require_room_audience(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    company: &CompanyId,
    room: &RecordId,
) -> Result<(), Error> {
    if !may_read_messaging_attachment_room(connection, company, room, current.user_id()).await? {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "CHAT_NOT_FOUND",
            "This conversation is unavailable.",
        )
        .into());
    }
    Ok(())
}

pub(crate) struct MessagingLinkRead<'a, C> {
    pub(crate) connection: &'a mut PgConnection,
    pub(crate) current: &'a AuthorizedWorkContext,
    pub(crate) company: &'a CompanyId,
    pub(crate) config: &'a MessagingAttachmentContentConfiguration,
    pub(crate) clock: &'a C,
    pub(crate) link_id: &'a str,
    pub(crate) variant: ContentVariant,
    pub(crate) expected_attachment: Option<&'a RecordId>,
}

/// A committed denial is returned as an inner error. A failed final
/// authority, source, or audit check aborts the entire outer transaction.
pub(crate) async fn read_messaging_link_content<C: Clock>(
    read: MessagingLinkRead<'_, C>,
) -> Result<Result<Option<AttachmentContentHttpReply>, BusinessError>, Error> {
    let MessagingLinkRead {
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
    lock_messaging_attachment_company_grants(connection, company).await?;
    let Some(witness) = read_private_attachment_source(connection, company, &id)
        .await?
        .filter(|source| source.target_type == TARGET)
    else {
        return Ok(Ok(None));
    };
    let mode = config.mode.clone()?;

    let routing = inspect_withdraw_link_routing(connection, company, link_id).await?;
    if routing.route() != WithdrawLinkRoute::Generic {
        return Err(room_changed("The original private conversation file route changed.").into());
    }
    let room_id = RecordId::new(witness.target_id.clone())?;
    require_messaging_attachment_history(
        connection,
        current,
        &config.catalogue,
        mode,
        config.scheduled_release,
        clock.now(),
    )
    .await?;
    let room = read_messaging_attachment_source(connection, company, &room_id, &id)
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_TARGET_NOT_FOUND",
                "The original private conversation is unavailable.",
            )
        })?;
    let Some(source) = read_link(connection, company, link_id, TARGET).await? else {
        return Err(room_changed("The original private conversation file route changed.").into());
    };
    if let Some(expected) = expected_attachment
        && source.attachment_id.as_deref() != Some(expected.as_str())
    {
        return Err(room_changed("The original private conversation file route changed.").into());
    }
    let Some(attachment_id) = source.attachment_id.as_deref() else {
        return Ok(Err(link_missing()));
    };

    let result = async {
        visible_link(&source, current, config.read_only)?;
        if witness.purpose_key != "message_attachment" || witness.component_kind != "message" {
            return Err(BusinessError::invalid(
                "ATTACHMENT_POLICY_UNKNOWN",
                "This file purpose is not registered for the selected record and context.",
            )
            .into());
        }
        require_room_audience(connection, current, company, &room_id).await?;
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
            PgTransactionError::Business(_) => BusinessError::new(
                FailureKind::Conflict,
                "ATTACHMENT_FILE_READ_CHANGED",
                "The private file routing, evidence or current authority changed while it was being read.",
            )
            .into(),
            error => error,
        })?;
    require_messaging_attachment_history(
        connection,
        current,
        &config.catalogue,
        mode,
        config.scheduled_release,
        now,
    )
    .await?;
    if result.is_ok() {
        require_room_audience(connection, current, company, &room_id).await?;
    }
    routing.require_current(connection).await?;
    if read_private_attachment_source(connection, company, &id)
        .await?
        .as_ref()
        != Some(&witness)
        || read_messaging_attachment_source(connection, company, &room_id, &id)
            .await?
            .as_ref()
            != Some(&room)
    {
        return Err(room_changed(
            "The private conversation source or evidence changed during its access audit.",
        )
        .into());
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
            return Err(room_changed("The original private-file denial audit changed.").into());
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
        return Err(room_changed("The original private-file access audit changed.").into());
    }
    match result {
        Ok(bytes) => Ok(Ok(Some(bytes))),
        Err(PgTransactionError::Business(error)) => Ok(Err(error)),
        Err(error) => Err(error),
    }
}
