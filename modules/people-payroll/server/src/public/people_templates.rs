//! Native Holding template publish/adoption-preview/adoption commands.
pub use crate::adapters::people_templates::{
    PeopleTemplateActor, PeopleTemplateAttributePort, PeopleTemplateIamBond, TemplatesFuture,
    adopt_holding_template, preview_template_adoption, publish_holding_template,
    require_template_scope,
};
pub use crate::domain::people_templates::{
    ADOPT_OPERATION, AdoptInput, AdoptResult, AttributeStampRow, PUBLISH_OPERATION,
    PublishInput, PublishResult, SettingsStampRow, TemplateDefinition, TemplateField,
    TemplateStampRow, iam_digest, parse_adopt_input, parse_definition, parse_publish_input,
    preview_stamp,
};
