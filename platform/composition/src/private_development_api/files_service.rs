use super::*;

pub(super) fn fully_mounted_files_service<C: Clock + Send + Sync + 'static>(
    files_service: crate::files::FilesService<C>,
    store: Option<Arc<crate::files_object_store::HoldingOriginalStore>>,
    catalogue: Arc<erpx_commercial_server::public::purchases::CommercialCatalogue>,
    read_only: bool,
    scheduled_release_node_env: bool,
    scheduled_release_config: bool,
    supplier_mode: erpx_commercial_server::public::purchases::PackageEnforcementMode,
    environment: &str,
) -> crate::files::FilesService<C> {
    let files_service = files_service.with_messaging_content(
        crate::messaging_attachment_content::MessagingAttachmentContentConfiguration {
            store: store.clone(),
            catalogue: catalogue.clone(),
            mode: crate::messaging_attachment_history::messaging_attachment_package_mode(
                environment,
            ),
            scheduled_release: scheduled_release_node_env,
            read_only,
        },
    );
    let files_service = files_service.with_talent_content(
        crate::talent_attachment_content::TalentAttachmentContentConfiguration {
            store: store.clone(),
            catalogue: catalogue.clone(),
            mode: crate::records::package_mode("ERPX_TALENT_PACKAGE_ENFORCEMENT"),
            scheduled_release: scheduled_release_node_env,
        },
    );
    let files_service = files_service.with_incident_content(
        crate::incident_attachment_content::IncidentAttachmentContentConfiguration {
            store: store.clone(),
            catalogue: catalogue.clone(),
            mode: crate::incident_attachment_policy::incident_attachment_package_mode(
                if environment == "development" {
                    "local"
                } else {
                    environment
                },
            ),
            scheduled_release: scheduled_release_node_env,
            read_only,
        },
    );
    let files_service = files_service.with_brand_content(
        crate::brand_attachment_content::BrandAttachmentContentConfiguration {
            store: store.clone(),
            scheduled_release: scheduled_release_node_env,
            read_only,
        },
    );
    let files_service = files_service.with_support_ticket_content(
        crate::support_ticket_attachment_content::SupportTicketAttachmentContentConfiguration {
            store: store.clone(),
            catalogue: catalogue.clone(),
            modes: crate::support_ticket_attachment_policy::TicketAttachmentPackageModes::from_environment(
                environment,
            ),
            scheduled_release: scheduled_release_node_env,
            read_only,
        },
    );
    let files_service = files_service.with_generic_content_store(store.clone());
    let files_service = files_service.with_inventory_content(
        crate::inventory_attachment_content::InventoryAttachmentContentConfiguration {
            store: store.clone(),
            catalogue: catalogue.clone(),
            mode: match crate::work_probe::package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT") {
                Ok(erpx_commercial_server::public::purchases::PackageEnforcementMode::Disabled) => {
                    Ok(erpx_inventory_server::public::flow_purchase_guard::InventoryEnforcementMode::Disabled)
                }
                Ok(erpx_commercial_server::public::purchases::PackageEnforcementMode::Shadow) => {
                    Ok(erpx_inventory_server::public::flow_purchase_guard::InventoryEnforcementMode::Shadow)
                }
                Ok(erpx_commercial_server::public::purchases::PackageEnforcementMode::Enforced) => {
                    Ok(erpx_inventory_server::public::flow_purchase_guard::InventoryEnforcementMode::Enforced)
                }
                Err(error) => Err(error),
            },
            scheduled_release: scheduled_release_config,
        },
    );
    files_service.with_supplier_bill_content(
        crate::supplier_bill_attachment_content::SupplierBillAttachmentContentConfiguration {
            store,
            catalogue,
            mode: supplier_mode,
            scheduled_release: scheduled_release_config,
            read_only,
        },
    )
}
