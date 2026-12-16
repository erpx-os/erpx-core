//! Source preparation and snapshots for the native Support Incident Files read.

use crate::messaging_attachment_leases::lock_private_file_authority_sources;
use erpx_commerce_server::public::native_commerce_read_sql::{
    lock_support_order_attachment_sources, support_order_attachment_source_image,
};
use erpx_commercial_server::public::purchase_command_boundary::lock_company_purchase_advisory_sources;
use erpx_platform_administration_server::public::{
    scheduled_engineering_sources::lock_scheduled_engineering_sources,
    scheduled_release_sources::lock_scheduled_release_sources,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, RecordId, UserId};
use erpx_support_server::public::native_support_read_sql::{
    IncidentAttachmentSource, IncidentAttachmentSourceLink, lock_incident_attachment_owner_sources,
    read_incident_attachment_source, read_incident_attachment_source_links,
};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

#[derive(Eq, PartialEq)]
pub struct IncidentAttachmentSources {
    incident: IncidentAttachmentSource,
    linked_orders: Vec<(IncidentAttachmentSourceLink, Option<String>)>,
}

/// Acquire source leases in the existing settlement, Support, Commerce, Files,
/// current-account and scheduled-release order before any Holding data query.
pub async fn lock_incident_attachment_sources(
    connection: &mut PgConnection,
    scheduled_release: bool,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(
            PersistenceError::new("SUPPORT_INCIDENT_FILE_READ_TRANSACTION_REQUIRED").into(),
        );
    }
    sqlx::query("LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE NOWAIT")
        .execute(&mut *connection)
        .await
        .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    sqlx::query("LOCK TABLE company_package_history_rights IN SHARE MODE NOWAIT")
        .execute(&mut *connection)
        .await
        .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    lock_incident_attachment_owner_sources(connection).await?;
    lock_support_order_attachment_sources(connection)
        .await
        .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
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

/// Acquire the advisory and grant-row locks after the current Company has been
/// selected on the already prepared Holding transaction.
pub async fn lock_incident_attachment_company_grants(
    connection: &mut PgConnection,
    company: &CompanyId,
) -> Result<(), Error> {
    lock_company_purchase_advisory_sources(connection, company).await
}

/// Capture the exact Incident image, ordered same-Company ticket projections,
/// and matching Commerce order images for both sides of an access audit.
pub async fn read_incident_attachment_sources(
    connection: &mut PgConnection,
    company: &CompanyId,
    incident: &RecordId,
    user: &UserId,
) -> Result<Option<IncidentAttachmentSources>, Error> {
    let Some(source) = read_incident_attachment_source(connection, company, incident, user).await?
    else {
        return Ok(None);
    };
    let links = read_incident_attachment_source_links(connection, company, incident).await?;
    let mut linked_orders = Vec::with_capacity(links.len());
    for link in links {
        let order_image = match link.order_id() {
            Some(id) => {
                let order = RecordId::new(id.to_owned())?;
                support_order_attachment_source_image(connection, company, &order).await?
            }
            None => None,
        };
        linked_orders.push((link, order_image));
    }
    Ok(Some(IncidentAttachmentSources {
        incident: source,
        linked_orders,
    }))
}
