//! The complete pre/post source witness for a Support Ticket file read.

use crate::messaging_attachment_leases::lock_private_file_authority_sources;
use erpx_assets_server::public::native_read::{
    FieldServiceAssetAttachmentSource, lock_field_service_asset_attachment_source,
    read_field_service_asset_attachment_source,
};
use erpx_commerce_server::public::native_commerce_read_sql::{
    lock_support_order_attachment_sources, support_order_attachment_source_image,
};
use erpx_commercial_server::public::purchase_command_boundary::lock_company_purchase_advisory_sources;
use erpx_finance_server::public::field_service_customer::{
    FieldServiceCustomerAttachmentSource, lock_field_service_customer_attachment_sources,
    read_field_service_customer_attachment_source,
};
use erpx_platform_administration_server::public::{
    scheduled_engineering_sources::lock_scheduled_engineering_sources,
    scheduled_release_sources::lock_scheduled_release_sources,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, RecordId};
use erpx_pos_server::public::attachment_read_sources::{
    lock_pos_attachment_read_sources, read_pos_sale_attachment_source_image,
};
use erpx_support_server::public::native_support_read_sql::{
    SupportTicketAttachmentPmsSource, SupportTicketAttachmentSource,
    lock_support_ticket_attachment_owner_sources, read_support_ticket_attachment_pms_source,
    read_support_ticket_attachment_source,
};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

#[derive(Eq, PartialEq)]
enum Origin {
    PosSale(String),
    Asset(FieldServiceAssetAttachmentSource),
    Pms(SupportTicketAttachmentPmsSource),
}

#[derive(Eq, PartialEq)]
pub struct SupportTicketAttachmentSources {
    ticket: SupportTicketAttachmentSource,
    origin: Option<Origin>,
    order: Option<String>,
    customer: Option<FieldServiceCustomerAttachmentSource>,
}

/// Keep the original owner order before the first Holding data query. A
/// contended relation lease aborts preparation so the whole unit can retry.
pub async fn lock_support_ticket_attachment_sources(
    connection: &mut PgConnection,
    scheduled_release: bool,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("SUPPORT_FILE_READ_TRANSACTION_REQUIRED").into());
    }
    for sql in [
        "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE NOWAIT",
        "LOCK TABLE company_package_history_rights IN SHARE MODE NOWAIT",
    ] {
        sqlx::query(sql)
            .execute(&mut *connection)
            .await
            .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    }
    lock_support_ticket_attachment_owner_sources(connection).await?;
    lock_support_order_attachment_sources(connection)
        .await
        .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    lock_field_service_asset_attachment_source(connection).await?;
    lock_field_service_customer_attachment_sources(connection).await?;
    lock_pos_attachment_read_sources(connection)
        .await
        .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    sqlx::query(
        "LOCK TABLE pms_records,pms_properties,pms_transfer_requests,pms_charge_corrections IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    )
    .execute(&mut *connection)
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

/// Acquire the Company advisory and grant-row locks on the prepared unit.
pub async fn lock_support_ticket_attachment_company_grants(
    connection: &mut PgConnection,
    company: &CompanyId,
) -> Result<(), Error> {
    lock_company_purchase_advisory_sources(connection, company).await
}

/// This captures evidence only. The caller still binds and rechecks the
/// selected actor, purchase decision, and origin-specific read authority.
pub async fn read_support_ticket_attachment_sources(
    connection: &mut PgConnection,
    company: &CompanyId,
    ticket_id: &RecordId,
) -> Result<Option<SupportTicketAttachmentSources>, Error> {
    let Some(ticket) =
        read_support_ticket_attachment_source(connection, company, ticket_id).await?
    else {
        return Ok(None);
    };
    let origin = read_origin(connection, company, ticket.source_record_json()).await?;
    let order = match ticket.order_id().filter(|id| !id.is_empty()) {
        Some(id) => {
            support_order_attachment_source_image(connection, company, &RecordId::new(id)?).await?
        }
        None => None,
    };
    let customer = match ticket.customer_id().filter(|id| !id.is_empty()) {
        Some(id) => {
            read_field_service_customer_attachment_source(connection, company, &RecordId::new(id)?)
                .await?
        }
        None => None,
    };
    Ok(Some(SupportTicketAttachmentSources {
        ticket,
        origin,
        order,
        customer,
    }))
}

async fn read_origin(
    connection: &mut PgConnection,
    company: &CompanyId,
    raw_source: Option<&str>,
) -> Result<Option<Origin>, Error> {
    let Some(raw_source) = raw_source.filter(|raw| !raw.is_empty()) else {
        return Ok(None);
    };
    let source: Value = serde_json::from_str(raw_source)
        .map_err(|_| PersistenceError::new("SUPPORT_TICKET_SOURCE_IMAGE_INVALID"))?;
    let Some(id) = source
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    else {
        return Ok(None);
    };
    let origin = match source.get("kind").and_then(Value::as_str) {
        Some("pos_sale") => {
            read_pos_sale_attachment_source_image(connection, company, &RecordId::new(id)?)
                .await?
                .map(Origin::PosSale)
        }
        Some("asset") => {
            read_field_service_asset_attachment_source(connection, company, &RecordId::new(id)?)
                .await?
                .map(Origin::Asset)
        }
        Some("pms_record") => {
            read_support_ticket_attachment_pms_source(connection, company, &RecordId::new(id)?)
                .await?
                .map(Origin::Pms)
        }
        // Ticket origins are typed POS, PMS or Asset only. A Staff Task
        // source never mints a Ticket origin image here; Staff Task
        // linked Social post authority is composed separately in
        // `staff_task_social_post_authority`.
        Some("staff_task") => None,
        _ => None,
    };
    Ok(origin)
}
