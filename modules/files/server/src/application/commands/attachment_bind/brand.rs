/// Brand publication targets (retained `brandPublicationTargets`).
pub fn is_brand_publication_target(target_type: &str) -> bool {
    matches!(
        target_type,
        "holding_brand"
            | "branch_brand"
            | "company_storefront_brand"
            | "pms_property"
            | "pms_room_type"
    )
}
