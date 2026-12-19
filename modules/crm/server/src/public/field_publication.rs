use erpx_identity_access_server::public::field_sharing::{
    FieldClass, FieldPublication, FieldSharingKey,
};

fn lead_field(field_id: &str, kind: FieldClass) -> FieldPublication {
    FieldPublication {
        key: FieldSharingKey {
            app_id: "crm".to_owned(),
            module_id: "crm".to_owned(),
            record_type: "lead".to_owned(),
            field_id: field_id.to_owned(),
        },
        kind,
    }
}

pub fn lead_field_publication() -> Vec<FieldPublication> {
    vec![
        lead_field("lead.contact_name", FieldClass::Normal),
        lead_field("lead.contact_detail", FieldClass::Normal),
        lead_field("lead.brief", FieldClass::Private),
    ]
}
