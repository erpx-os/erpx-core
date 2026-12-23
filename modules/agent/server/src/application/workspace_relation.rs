use crate::application::supplementary_menu::{
    MenuDraftRecord, MenuPublishGate, MenuSubmissionEditInput, MenuSubmissionEditRecord,
    MenuSubmissionInput, MenuSubmissionRecord, StoredMenuSubmission, SupplementaryMenuPorts,
    edit_menu_submission, submit_menu_submission, validate_menu_submission,
};
use crate::domain::supplementary_menu::{
    ApprovedFields, MAX_APPROVED_FIELDS, MenuDefinition, MenuDefinitionState, MenuField,
    MenuFieldKind, ValidatedMenuSubmission, identifier,
};
use crate::domain::workspace_collection::CollectionRecord;
use crate::domain::workspace_relation::{
    CollectionRelation, RelationDeletionPlan, ResolvedRelation, check_relation_set,
    check_relation_write, plan_relation_delete, resolve_relation,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const MAX_AUTHORIZED_FIELDS: usize = 100;
const MAX_ROLES: usize = 64;
const MAX_ROLE_LEN: usize = 64;
const MAX_FANOUT_RECORDS: usize = 1000;
const FRESH_PAGE: usize = MAX_FANOUT_RECORDS + 1;

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_RELATION_INVALID", message)
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_RELATION_SCOPE_MISMATCH",
        "A collection relation binds records within one Company owner scope only.",
    )
}

fn not_published() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_RELATION_MENU_NOT_PUBLISHED",
        "Use a collection relation only against published supplementary menu versions.",
    )
}

fn stale_authority() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_RELATION_STALE_AUTHORITY",
        "Collection relation authority changed; retry with the current published menus.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "WORKSPACE_RELATION_MENU_NOT_FOUND",
        "No published supplementary menu exists for this collection relation.",
    )
}

fn unknown_field() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_RELATION_UNKNOWN_FIELD",
        "A collection relation names a field that is not in the source or target supplementary menu.",
    )
}

fn field_not_permitted() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_RELATION_FIELD_NOT_PERMITTED",
        "The actor may not access a collection relation field.",
    )
}

fn unknown_collection() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_RELATION_UNKNOWN_COLLECTION",
        "A collection relation names a supplementary menu or collection that is not its permitted source or target collection.",
    )
}

fn type_mismatch() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_RELATION_TYPE_MISMATCH",
        "A collection relation reference field and target key field must share the text or number type.",
    )
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "WORKSPACE_RELATION_UNAUTHENTICATED",
        "Sign in before changing records through a collection relation.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn roles_valid(roles: &BTreeSet<String>) -> bool {
    roles.len() <= MAX_ROLES && roles.iter().all(|role| bounded(role, MAX_ROLE_LEN))
}

fn authorized_valid(fields: &BTreeSet<String>) -> bool {
    fields.len() <= MAX_AUTHORIZED_FIELDS && fields.iter().all(|field| identifier(field))
}

fn fanout_bounded(sources: &[CollectionRecord], targets: &[CollectionRecord]) -> Result<(), BusinessError> {
    if sources.len() > MAX_FANOUT_RECORDS || targets.len() > MAX_FANOUT_RECORDS {
        return Err(invalid(
            "Provide at most 1000 collection records to a relation guard.",
        ));
    }
    Ok(())
}

fn field_of<'a>(definition: &'a MenuDefinition, name: &str) -> Option<&'a MenuField> {
    definition.fields.iter().find(|field| field.name == name)
}

fn relation_fields<'a>(
    relation: &CollectionRelation,
    source: &'a MenuDefinition,
    target: &'a MenuDefinition,
) -> Result<(&'a MenuField, &'a MenuField), BusinessError> {
    let source_field = field_of(source, &relation.source_field).ok_or_else(unknown_field)?;
    let target_field = field_of(target, &relation.target_key_field).ok_or_else(unknown_field)?;
    if source_field.kind != target_field.kind
        || !matches!(source_field.kind, MenuFieldKind::Text | MenuFieldKind::Number)
    {
        return Err(type_mismatch());
    }
    Ok((source_field, target_field))
}

fn materialized(definition: &MenuDefinition) -> MenuDefinition {
    let mut owned = definition.clone();
    owned.materialize_audiences();
    owned
}

fn visible_target(
    target: &MenuDefinition,
    actor_roles: &BTreeSet<String>,
    resolved: &mut ResolvedRelation,
) {
    let Some(record) = resolved.target.as_mut() else {
        return;
    };
    let visible: BTreeSet<&str> = target
        .fields
        .iter()
        .filter(|field| field.kind != MenuFieldKind::Money && field.read_permitted(actor_roles))
        .map(|field| field.name.as_str())
        .collect();
    record.values.retain(|name, _| visible.contains(name.as_str()));
    record.preserved.clear();
}

fn scope_check(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    company_id: &str,
    approved_fields: &BTreeSet<String>,
) -> Result<ApprovedFields, BusinessError> {
    if !bounded(company_id, 180) {
        return Err(invalid(
            "Provide a bounded collection relation Company scope.",
        ));
    }
    if approved_fields.len() > MAX_APPROVED_FIELDS {
        return Err(invalid(
            "Provide bounded collection relation approved extension fields.",
        ));
    }
    if company_id != relation.company_id
        || company_id != source.company_id
        || company_id != target.company_id
    {
        return Err(scope_mismatch());
    }
    if source.id != relation.source_menu_id
        || target.id != relation.target_menu_id
        || source.storage.collection != relation.source_collection
        || target.storage.collection != relation.target_collection
    {
        return Err(unknown_collection());
    }
    if source.state != MenuDefinitionState::Published
        || target.state != MenuDefinitionState::Published
    {
        return Err(not_published());
    }
    Ok(ApprovedFields::new(approved_fields.iter().cloned()))
}

#[derive(Clone, Debug, PartialEq)]
pub struct RelationWriteInput {
    pub company_id: String,
    pub approved_extension_fields: BTreeSet<String>,
    pub actor_roles: BTreeSet<String>,
    pub authorized_fields: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RelationReadInput {
    pub company_id: String,
    pub approved_extension_fields: BTreeSet<String>,
    pub actor_roles: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RelationDeleteInput {
    pub company_id: String,
    pub approved_extension_fields: BTreeSet<String>,
    pub actor_roles: BTreeSet<String>,
    pub actor_id: String,
}

pub fn stored_record(
    definition: &MenuDefinition,
    version: i64,
    values: BTreeMap<String, Value>,
) -> CollectionRecord {
    CollectionRecord {
        company_id: definition.company_id.clone(),
        menu_id: definition.id.clone(),
        collection: definition.storage.collection.clone(),
        version,
        values,
        preserved: BTreeMap::new(),
    }
}

pub fn check_relation_before_write(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    input: &RelationWriteInput,
    source_record: &CollectionRecord,
    targets: &[CollectionRecord],
) -> Result<(), BusinessError> {
    let (source, target) = (materialized(source), materialized(target));
    let approved = scope_check(
        relation,
        &source,
        &target,
        &input.company_id,
        &input.approved_extension_fields,
    )?;
    if !roles_valid(&input.actor_roles) {
        return Err(invalid("Provide bounded collection relation actor roles."));
    }
    if !authorized_valid(&input.authorized_fields) {
        return Err(invalid(
            "Provide bounded collection relation authorized fields.",
        ));
    }
    let (source_field, target_field) = relation_fields(relation, &source, &target)?;
    if !input.authorized_fields.contains(&relation.source_field)
        || !source_field.write_permitted(&input.actor_roles)
        || (source_record.values.contains_key(&relation.source_field)
            && (!source_field.read_permitted(&input.actor_roles)
                || !target_field.read_permitted(&input.actor_roles)))
    {
        return Err(field_not_permitted());
    }
    check_relation_write(
        relation,
        &source,
        &target,
        &approved,
        &input.actor_roles,
        &input.authorized_fields,
        source_record,
        targets,
    )
}

pub fn check_relation_submission(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    input: &RelationWriteInput,
    submission: &ValidatedMenuSubmission,
    targets: &[CollectionRecord],
) -> Result<CollectionRecord, BusinessError> {
    let (source, target) = (materialized(source), materialized(target));
    let approved = scope_check(
        relation,
        &source,
        &target,
        &input.company_id,
        &input.approved_extension_fields,
    )?;
    let record = CollectionRecord::from_validated(submission, &source, &approved)?;
    check_relation_before_write(relation, &source, &target, input, &record, targets)?;
    Ok(record)
}

pub fn check_relation_set_before_write(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    input: &RelationWriteInput,
    sources: &[CollectionRecord],
    targets: &[CollectionRecord],
) -> Result<(), BusinessError> {
    let (source, target) = (materialized(source), materialized(target));
    let approved = scope_check(
        relation,
        &source,
        &target,
        &input.company_id,
        &input.approved_extension_fields,
    )?;
    if !roles_valid(&input.actor_roles) {
        return Err(invalid("Provide bounded collection relation actor roles."));
    }
    if !authorized_valid(&input.authorized_fields) {
        return Err(invalid(
            "Provide bounded collection relation authorized fields.",
        ));
    }
    let (source_field, target_field) = relation_fields(relation, &source, &target)?;
    let linked = sources
        .iter()
        .any(|record| record.values.contains_key(&relation.source_field));
    if !input.authorized_fields.contains(&relation.source_field)
        || !source_field.write_permitted(&input.actor_roles)
        || (linked
            && (!source_field.read_permitted(&input.actor_roles)
                || !target_field.read_permitted(&input.actor_roles)))
    {
        return Err(field_not_permitted());
    }
    check_relation_set(relation, &source, &target, &approved, sources, targets)
}

pub fn resolve_relation_for_read(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    input: &RelationReadInput,
    source_record: &CollectionRecord,
    targets: &[CollectionRecord],
) -> Result<ResolvedRelation, BusinessError> {
    let (source, target) = (materialized(source), materialized(target));
    let approved = scope_check(
        relation,
        &source,
        &target,
        &input.company_id,
        &input.approved_extension_fields,
    )?;
    if !roles_valid(&input.actor_roles) {
        return Err(invalid("Provide bounded collection relation actor roles."));
    }
    let (source_field, target_field) = relation_fields(relation, &source, &target)?;
    if !source_field.read_permitted(&input.actor_roles)
        || !target_field.read_permitted(&input.actor_roles)
    {
        return Err(field_not_permitted());
    }
    let mut resolved = resolve_relation(
        relation,
        &source,
        &target,
        &approved,
        &input.actor_roles,
        source_record,
        targets,
    )?;
    visible_target(&target, &input.actor_roles, &mut resolved);
    Ok(resolved)
}

pub fn resolve_relations_for_read(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    input: &RelationReadInput,
    sources: &[CollectionRecord],
    targets: &[CollectionRecord],
) -> Result<Vec<ResolvedRelation>, BusinessError> {
    let (source, target) = (materialized(source), materialized(target));
    let approved = scope_check(
        relation,
        &source,
        &target,
        &input.company_id,
        &input.approved_extension_fields,
    )?;
    if !roles_valid(&input.actor_roles) {
        return Err(invalid("Provide bounded collection relation actor roles."));
    }
    let (source_field, target_field) = relation_fields(relation, &source, &target)?;
    if !source_field.read_permitted(&input.actor_roles)
        || !target_field.read_permitted(&input.actor_roles)
    {
        return Err(field_not_permitted());
    }
    fanout_bounded(sources, targets)?;
    let mut resolved = Vec::with_capacity(sources.len());
    for source_record in sources {
        let mut item = resolve_relation(
            relation,
            &source,
            &target,
            &approved,
            &input.actor_roles,
            source_record,
            targets,
        )?;
        visible_target(&target, &input.actor_roles, &mut item);
        resolved.push(item);
    }
    Ok(resolved)
}

pub fn plan_relation_delete_for_command(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    input: &RelationDeleteInput,
    target_record: &CollectionRecord,
    sources: &[CollectionRecord],
) -> Result<RelationDeletionPlan, BusinessError> {
    let (source, target) = (materialized(source), materialized(target));
    let approved = scope_check(
        relation,
        &source,
        &target,
        &input.company_id,
        &input.approved_extension_fields,
    )?;
    let actor_id = input.actor_id.trim();
    if actor_id.is_empty() {
        return Err(unauthenticated());
    }
    if actor_id.chars().count() > 180 || actor_id.chars().any(char::is_control) {
        return Err(invalid("Provide a bounded collection relation actor."));
    }
    if !roles_valid(&input.actor_roles) {
        return Err(invalid("Provide bounded collection relation actor roles."));
    }
    let (source_field, target_field) = relation_fields(relation, &source, &target)?;
    if !source_field.write_permitted(&input.actor_roles)
        || !target_field.read_permitted(&input.actor_roles)
    {
        return Err(field_not_permitted());
    }
    plan_relation_delete(relation, &source, &target, &approved, target_record, sources)
}

async fn relation_definitions<P: SupplementaryMenuPorts>(
    ports: &mut P,
    relation: &CollectionRelation,
    company_id: &str,
) -> Result<(MenuDefinition, MenuDefinition), P::Error> {
    let source = ports
        .published(&relation.source_menu_id, company_id)
        .await?
        .ok_or_else(not_found)?;
    let target = ports
        .published(&relation.target_menu_id, company_id)
        .await?
        .ok_or_else(not_found)?;
    Ok((source, target))
}

struct EditPorts<'a, P>(&'a mut P);

impl<P: SupplementaryMenuPorts + Send> SupplementaryMenuPorts for EditPorts<'_, P> {
    type Error = P::Error;

    async fn published(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<MenuDefinition>, Self::Error> {
        self.0.published(menu_id, company_id).await
    }

    async fn list_published(
        &mut self,
        company_id: &str,
        after_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MenuDefinition>, Self::Error> {
        self.0.list_published(company_id, after_id, limit).await
    }

    async fn pending_review(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, Self::Error> {
        self.0.pending_review(menu_id, company_id).await
    }

    async fn save_pending_review(
        &mut self,
        draft: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> Result<(), Self::Error> {
        self.0.save_pending_review(draft, gate).await
    }

    async fn save_published(
        &mut self,
        definition: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> Result<(), Self::Error> {
        self.0.save_published(definition, gate).await
    }

    async fn disable_published(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<MenuDefinition>, Self::Error> {
        self.0.disable_published(menu_id, company_id).await
    }

    async fn uninstall_published(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<bool, Self::Error> {
        self.0.uninstall_published(menu_id, company_id).await
    }

    async fn record_denied_gate(&mut self, gate: &MenuPublishGate) -> Result<(), Self::Error> {
        self.0.record_denied_gate(gate).await
    }

    async fn stored_assessments(
        &mut self,
        company_id: &str,
        menu_id: &str,
        limit: usize,
    ) -> Result<Vec<MenuPublishGate>, Self::Error> {
        self.0.stored_assessments(company_id, menu_id, limit).await
    }

    async fn save_draft(&mut self, draft: &MenuDraftRecord) -> Result<(), Self::Error> {
        self.0.save_draft(draft).await
    }

    async fn load_draft(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<MenuDraftRecord>, Self::Error> {
        self.0.load_draft(menu_id, company_id).await
    }

    async fn save_submission(
        &mut self,
        record: &MenuSubmissionRecord,
    ) -> Result<(), Self::Error> {
        self.0.save_submission(record).await
    }

    async fn stored_submissions(
        &mut self,
        menu_id: &str,
        company_id: &str,
        version: i64,
        limit: usize,
    ) -> Result<Vec<StoredMenuSubmission>, Self::Error> {
        self.0.stored_submissions(menu_id, company_id, version, limit).await
    }

    async fn stored_submissions_scoped(
        &mut self,
        menu_id: &str,
        company_id: &str,
        version: i64,
        limit: usize,
        actor_id: Option<&str>,
        read_all_records: bool,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> Result<Vec<StoredMenuSubmission>, Self::Error> {
        self.0
            .stored_submissions_scoped(
                menu_id,
                company_id,
                version,
                limit,
                actor_id,
                read_all_records,
                branch_id,
                department_id,
            )
            .await
    }

    async fn stored_submission_for_edit(
        &mut self,
        menu_id: &str,
        company_id: &str,
        version: i64,
        submission_id: i64,
        actor_id: Option<&str>,
        write_all_records: bool,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> Result<Option<StoredMenuSubmission>, Self::Error> {
        if submission_id < 1 {
            return Ok(None);
        }
        let row = self
            .0
            .stored_submission_for_edit(
                menu_id,
                company_id,
                version,
                submission_id,
                actor_id,
                write_all_records,
                branch_id,
                department_id,
            )
            .await?;
        match row {
            Some(row) => Ok(Some(row)),
            None => Ok(self
                .0
                .stored_submissions_scoped(
                    menu_id,
                    company_id,
                    version,
                    FRESH_PAGE,
                    actor_id,
                    write_all_records,
                    branch_id,
                    department_id,
                )
                .await?
                .into_iter()
                .find(|row| row.id == submission_id && row.version == version)),
        }
    }

    async fn update_submission(
        &mut self,
        record: &MenuSubmissionEditRecord,
    ) -> Result<(), Self::Error> {
        self.0.update_submission(record).await
    }
}

fn write_input_matches(
    relation: &CollectionRelation,
    input: &RelationWriteInput,
    menu_id: &str,
    company_id: &str,
    approved_fields: &BTreeSet<String>,
    actor_roles: &BTreeSet<String>,
    authorized_fields: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    if menu_id != relation.source_menu_id
        || company_id != input.company_id
        || approved_fields != &input.approved_extension_fields
        || actor_roles != &input.actor_roles
        || authorized_fields != &input.authorized_fields
    {
        return Err(invalid(
            "The submission input must match the collection relation scope.",
        ));
    }
    Ok(())
}

pub async fn submit_menu_submission_with_relation<P: SupplementaryMenuPorts>(
    ports: &mut P,
    relation: &CollectionRelation,
    input: &RelationWriteInput,
    submission_input: &MenuSubmissionInput,
    actor_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    idempotency_key: &str,
    targets: &[CollectionRecord],
) -> Result<ValidatedMenuSubmission, P::Error> {
    write_input_matches(
        relation,
        input,
        &submission_input.menu_id,
        &submission_input.company_id,
        &submission_input.approved_extension_fields,
        &submission_input.actor_roles,
        &submission_input.authorized_fields,
    )?;
    let validated = validate_menu_submission(ports, submission_input).await?;
    let (source, target) = relation_definitions(ports, relation, &input.company_id).await?;
    check_relation_submission(relation, &source, &target, input, &validated, targets)?;
    let (fresh_source, fresh_target) =
        relation_definitions(ports, relation, &input.company_id).await?;
    if fresh_source != source || fresh_target != target {
        return Err(stale_authority().into());
    }
    submit_menu_submission(
        ports,
        submission_input,
        actor_id,
        branch_id,
        department_id,
        idempotency_key,
    )
    .await
}

pub async fn edit_menu_submission_with_relation<P: SupplementaryMenuPorts + Send>(
    ports: &mut P,
    relation: &CollectionRelation,
    input: &RelationWriteInput,
    edit_input: &MenuSubmissionEditInput,
    actor_id: &str,
    targets: &[CollectionRecord],
) -> Result<ValidatedMenuSubmission, P::Error> {
    write_input_matches(
        relation,
        input,
        &edit_input.menu_id,
        &edit_input.company_id,
        &edit_input.approved_extension_fields,
        &edit_input.actor_roles,
        &edit_input.authorized_fields,
    )?;
    let validated = validate_menu_submission(
        ports,
        &MenuSubmissionInput {
            menu_id: edit_input.menu_id.clone(),
            company_id: edit_input.company_id.clone(),
            expected_version: edit_input.expected_version,
            approved_extension_fields: edit_input.approved_extension_fields.clone(),
            actor_roles: edit_input.actor_roles.clone(),
            authorized_fields: edit_input.authorized_fields.clone(),
            money_write: edit_input.money_write,
            submission: edit_input.submission.clone(),
        },
    )
    .await?;
    let (source, target) = relation_definitions(ports, relation, &input.company_id).await?;
    check_relation_submission(relation, &source, &target, input, &validated, targets)?;
    let (fresh_source, fresh_target) =
        relation_definitions(ports, relation, &input.company_id).await?;
    if fresh_source != source || fresh_target != target {
        return Err(stale_authority().into());
    }
    let mut edit_ports = EditPorts(ports);
    edit_menu_submission(&mut edit_ports, edit_input, actor_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::supplementary_menu::{
        MenuDraftRecord, MenuPublishGate, MenuSubmissionEditRecord, MenuSubmissionRecord,
        StoredMenuSubmission,
    };
    use crate::domain::supplementary_menu::{MenuFieldKind, MenuStorageBinding, MenuSubmission};
    use crate::domain::workspace_relation::{RelationCardinality, RelationOnDelete};
    use serde_json::json;

    fn approved() -> BTreeSet<String> {
        [
            "shift.note",
            "shift.hours",
            "shift.lead",
            "shift.reviewed",
            "crew.code",
            "crew.display",
            "crew.level",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    fn field(
        name: &str,
        kind: MenuFieldKind,
        extension: &str,
        audience: &[&str],
        read_audience: &[&str],
    ) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind,
            required: false,
            validation: None,
            default: None,
            audience: audience.iter().map(|tag| tag.to_string()).collect(),
            read_audience: read_audience.iter().map(|tag| tag.to_string()).collect(),
            export_audience: Vec::new(),
            extension_field: extension.to_owned(),
        }
    }

    fn source_menu() -> MenuDefinition {
        let mut note = field("note", MenuFieldKind::Text, "shift.note", &[], &[]);
        note.required = true;
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                note,
                field("hours", MenuFieldKind::Number, "shift.hours", &[], &[]),
                field(
                    "lead",
                    MenuFieldKind::Text,
                    "shift.lead",
                    &["managers"],
                    &[],
                ),
                field(
                    "reviewed",
                    MenuFieldKind::Boolean,
                    "shift.reviewed",
                    &[],
                    &[],
                ),
            ],
        }
    }

    fn target_menu() -> MenuDefinition {
        let mut code = field("code", MenuFieldKind::Text, "crew.code", &[], &["managers"]);
        code.required = true;
        MenuDefinition {
            id: "menu-crew-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Crew record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_crew_records".to_owned(),
            },
            fields: vec![
                code,
                field("display", MenuFieldKind::Text, "crew.display", &[], &[]),
                field("level", MenuFieldKind::Number, "crew.level", &[], &[]),
            ],
        }
    }

    fn relation() -> CollectionRelation {
        CollectionRelation {
            id: "shift-lead-relation".to_owned(),
            company_id: "company".to_owned(),
            source_menu_id: "menu-shift-record".to_owned(),
            source_collection: "ext_shift_records".to_owned(),
            source_field: "lead".to_owned(),
            target_menu_id: "menu-crew-record".to_owned(),
            target_collection: "ext_crew_records".to_owned(),
            target_key_field: "code".to_owned(),
            cardinality: RelationCardinality::ManyToOne,
            on_delete: RelationOnDelete::Restrict,
        }
    }

    fn source_record(lead: Option<&str>) -> CollectionRecord {
        let mut values = BTreeMap::from([
            ("note".to_owned(), json!("hello")),
            ("hours".to_owned(), json!(8)),
        ]);
        if let Some(lead) = lead {
            values.insert("lead".to_owned(), json!(lead));
        }
        CollectionRecord {
            company_id: "company".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            collection: "ext_shift_records".to_owned(),
            version: 1,
            values,
            preserved: BTreeMap::new(),
        }
    }

    fn target_record(code: &str) -> CollectionRecord {
        CollectionRecord {
            company_id: "company".to_owned(),
            menu_id: "menu-crew-record".to_owned(),
            collection: "ext_crew_records".to_owned(),
            version: 1,
            values: BTreeMap::from([
                ("code".to_owned(), json!(code)),
                ("display".to_owned(), json!("Crew lead")),
                ("level".to_owned(), json!(3)),
            ]),
            preserved: BTreeMap::new(),
        }
    }

    fn roles(tags: &[&str]) -> BTreeSet<String> {
        tags.iter().map(|tag| tag.to_string()).collect()
    }

    fn write_input(tags: &[&str]) -> RelationWriteInput {
        RelationWriteInput {
            company_id: "company".to_owned(),
            approved_extension_fields: approved(),
            actor_roles: roles(tags),
            authorized_fields: BTreeSet::from([
                "note".to_owned(),
                "hours".to_owned(),
                "lead".to_owned(),
            ]),
        }
    }

    fn read_input(tags: &[&str]) -> RelationReadInput {
        RelationReadInput {
            company_id: "company".to_owned(),
            approved_extension_fields: approved(),
            actor_roles: roles(tags),
        }
    }

    fn delete_input(tags: &[&str], actor_id: &str) -> RelationDeleteInput {
        RelationDeleteInput {
            company_id: "company".to_owned(),
            approved_extension_fields: approved(),
            actor_roles: roles(tags),
            actor_id: actor_id.to_owned(),
        }
    }

    fn validated(lead: Option<&str>) -> ValidatedMenuSubmission {
        let mut values = serde_json::Map::from_iter([
            ("note".to_owned(), json!("hello")),
            ("hours".to_owned(), json!(8)),
        ]);
        if let Some(lead) = lead {
            values.insert("lead".to_owned(), json!(lead));
        }
        let submission = MenuSubmission::parse(&Value::Object(values)).unwrap();
        source_menu()
            .validate_submission_for_version(&approved(), &roles(&["managers"]), 1, &submission)
            .unwrap()
    }

    #[test]
    fn write_guard_enforces_scope_publication_permission_and_dangling() {
        let targets = vec![target_record("crew-1")];
        check_relation_before_write(
            &relation(),
            &source_menu(),
            &target_menu(),
            &write_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap();
        let dangling = check_relation_before_write(
            &relation(),
            &source_menu(),
            &target_menu(),
            &write_input(&["managers"]),
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(dangling.code, "WORKSPACE_RELATION_DANGLING_REFERENCE");
        let staff = check_relation_before_write(
            &relation(),
            &source_menu(),
            &target_menu(),
            &write_input(&["staff"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(staff.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(staff.kind, FailureKind::Forbidden);
        let mut other_company = write_input(&["managers"]);
        other_company.company_id = "other".to_owned();
        let scoped = check_relation_before_write(
            &relation(),
            &source_menu(),
            &target_menu(),
            &other_company,
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(scoped.code, "WORKSPACE_RELATION_SCOPE_MISMATCH");
        assert_eq!(scoped.kind, FailureKind::Conflict);
        let mut draft_source = source_menu();
        draft_source.state = MenuDefinitionState::Draft;
        let unpublished = check_relation_before_write(
            &relation(),
            &draft_source,
            &target_menu(),
            &write_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(unpublished.code, "WORKSPACE_RELATION_MENU_NOT_PUBLISHED");
        assert_eq!(unpublished.kind, FailureKind::Conflict);
    }

    #[test]
    fn submission_guard_converts_validated_values_and_rejects_dangling() {
        let targets = vec![target_record("crew-1")];
        let record = check_relation_submission(
            &relation(),
            &source_menu(),
            &target_menu(),
            &write_input(&["managers"]),
            &validated(Some("crew-1")),
            &targets,
        )
        .unwrap();
        assert_eq!(record.values.get("lead"), Some(&json!("crew-1")));
        assert_eq!(record.collection, "ext_shift_records");
        let dangling = check_relation_submission(
            &relation(),
            &source_menu(),
            &target_menu(),
            &write_input(&["managers"]),
            &validated(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(dangling.code, "WORKSPACE_RELATION_DANGLING_REFERENCE");
    }

    #[test]
    fn write_guard_requires_target_read_at_both_ends() {
        let mut target = target_menu();
        target.fields[0].read_audience = vec!["supervisors".to_owned()];
        let targets = vec![target_record("crew-1")];
        let denied = check_relation_before_write(
            &relation(),
            &source_menu(),
            &target,
            &write_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(denied.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        let oracle = check_relation_before_write(
            &relation(),
            &source_menu(),
            &target,
            &write_input(&["managers"]),
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(oracle.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let denied_submission = check_relation_submission(
            &relation(),
            &source_menu(),
            &target,
            &write_input(&["managers"]),
            &validated(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(denied_submission.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
    }

    #[test]
    fn write_guard_requires_source_read_at_both_ends_when_linked() {
        let mut source = source_menu();
        source.fields[2].audience = Vec::new();
        source.fields[2].read_audience = vec!["supervisors".to_owned()];
        let mut target = target_menu();
        target.fields[0].read_audience = Vec::new();
        let targets = vec![target_record("crew-1")];
        let denied = check_relation_before_write(
            &relation(),
            &source,
            &target,
            &write_input(&["staff"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(denied.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        let oracle = check_relation_before_write(
            &relation(),
            &source,
            &target,
            &write_input(&["staff"]),
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(oracle.code, denied.code);
        assert_eq!(oracle.kind, denied.kind);
        let denied_submission = check_relation_submission(
            &relation(),
            &source,
            &target,
            &write_input(&["staff"]),
            &validated(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(denied_submission.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let denied_set = check_relation_set_before_write(
            &relation(),
            &source,
            &target,
            &write_input(&["staff"]),
            &[source_record(Some("crew-1"))],
            &targets,
        )
        .unwrap_err();
        assert_eq!(denied_set.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        check_relation_before_write(
            &relation(),
            &source,
            &target,
            &write_input(&["staff"]),
            &source_record(None),
            &targets,
        )
        .unwrap();
        check_relation_set_before_write(
            &relation(),
            &source,
            &target,
            &write_input(&["supervisors"]),
            &[source_record(Some("crew-1"))],
            &targets,
        )
        .unwrap();
    }

    #[test]
    fn read_guard_requires_both_fields_before_missing_or_foreign_targets() {
        let targets = vec![target_record("crew-1")];
        let mut foreign = target_record("crew-1");
        foreign.company_id = "other".to_owned();
        let missing = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["staff"]),
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(missing.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(missing.kind, FailureKind::Forbidden);
        let foreign_target = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["staff"]),
            &source_record(Some("crew-1")),
            &[foreign],
        )
        .unwrap_err();
        assert_eq!(foreign_target.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let unlinked = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["staff"]),
            &source_record(None),
            &targets,
        )
        .unwrap_err();
        assert_eq!(unlinked.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let batch = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["staff"]),
            &[source_record(Some("missing"))],
            &targets,
        )
        .unwrap_err();
        assert_eq!(batch.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let mut source = source_menu();
        source.fields[2].read_audience = vec!["managers".to_owned()];
        let mut target = target_menu();
        target.fields[0].read_audience = Vec::new();
        let source_denied = resolve_relation_for_read(
            &relation(),
            &source,
            &target,
            &read_input(&["staff"]),
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(source_denied.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let dangling = resolve_relation_for_read(
            &relation(),
            &source,
            &target,
            &read_input(&["managers"]),
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(dangling.code, "WORKSPACE_RELATION_DANGLING_REFERENCE");
    }

    #[test]
    fn write_guard_requires_source_write_before_missing_or_foreign_targets() {
        let targets = vec![target_record("crew-1")];
        let mut target = target_menu();
        target.fields[0].read_audience = Vec::new();
        let mut foreign = target_record("crew-1");
        foreign.company_id = "other".to_owned();
        let missing = check_relation_before_write(
            &relation(),
            &source_menu(),
            &target,
            &write_input(&["staff"]),
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(missing.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(missing.kind, FailureKind::Forbidden);
        let foreign_target = check_relation_before_write(
            &relation(),
            &source_menu(),
            &target,
            &write_input(&["staff"]),
            &source_record(Some("crew-1")),
            &[foreign],
        )
        .unwrap_err();
        assert_eq!(foreign_target.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let mut unauthorized = write_input(&["managers"]);
        unauthorized.authorized_fields = BTreeSet::from(["note".to_owned()]);
        let denied = check_relation_before_write(
            &relation(),
            &source_menu(),
            &target,
            &unauthorized,
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(denied.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let dangling = check_relation_before_write(
            &relation(),
            &source_menu(),
            &target,
            &write_input(&["managers"]),
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(dangling.code, "WORKSPACE_RELATION_DANGLING_REFERENCE");
    }

    #[test]
    fn write_guard_without_link_needs_no_target_read() {
        let mut target = target_menu();
        target.fields[0].read_audience = vec!["supervisors".to_owned()];
        let targets = vec![target_record("crew-1")];
        check_relation_before_write(
            &relation(),
            &source_menu(),
            &target,
            &write_input(&["managers"]),
            &source_record(None),
            &targets,
        )
        .unwrap();
        check_relation_set_before_write(
            &relation(),
            &source_menu(),
            &target,
            &write_input(&["managers"]),
            &[source_record(None)],
            &targets,
        )
        .unwrap();
    }

    #[test]
    fn set_guard_adds_the_actor_check_the_domain_set_check_omits() {
        let targets = vec![target_record("crew-1"), target_record("crew-2")];
        let sources = vec![source_record(Some("crew-1")), source_record(Some("crew-1"))];
        check_relation_set_before_write(
            &relation(),
            &source_menu(),
            &target_menu(),
            &write_input(&["managers"]),
            &sources,
            &targets,
        )
        .unwrap();
        let staff = check_relation_set_before_write(
            &relation(),
            &source_menu(),
            &target_menu(),
            &write_input(&["staff"]),
            &sources,
            &targets,
        )
        .unwrap_err();
        assert_eq!(staff.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(staff.kind, FailureKind::Forbidden);
        let mut unauthorized = write_input(&["managers"]);
        unauthorized.authorized_fields = BTreeSet::from(["note".to_owned()]);
        let denied = check_relation_set_before_write(
            &relation(),
            &source_menu(),
            &target_menu(),
            &unauthorized,
            &sources,
            &targets,
        )
        .unwrap_err();
        assert_eq!(denied.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let dangling = check_relation_set_before_write(
            &relation(),
            &source_menu(),
            &target_menu(),
            &write_input(&["managers"]),
            &[source_record(Some("missing"))],
            &targets,
        )
        .unwrap_err();
        assert_eq!(dangling.code, "WORKSPACE_RELATION_DANGLING_REFERENCE");
    }

    #[test]
    fn read_query_resolves_in_scope_and_rejects_unpermitted_unpublished_cross_scope() {
        let targets = vec![target_record("crew-1"), target_record("crew-2")];
        let resolved = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["managers"]),
            &source_record(Some("crew-2")),
            &targets,
        )
        .unwrap();
        assert_eq!(resolved.target, Some(target_record("crew-2")));
        let batch = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["managers"]),
            &[source_record(Some("crew-1")), source_record(None)],
            &targets,
        )
        .unwrap();
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0].target_key, Some(json!("crew-1")));
        assert_eq!(batch[1].target, None);
        let staff = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["staff"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(staff.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let mut draft_target = target_menu();
        draft_target.state = MenuDefinitionState::Draft;
        let unpublished = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &draft_target,
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(unpublished.code, "WORKSPACE_RELATION_MENU_NOT_PUBLISHED");
        let mut other_company = read_input(&["managers"]);
        other_company.company_id = "other".to_owned();
        let scoped = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &other_company,
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(scoped.code, "WORKSPACE_RELATION_SCOPE_MISMATCH");
        let mut foreign = target_record("crew-1");
        foreign.company_id = "other".to_owned();
        let foreign_target = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &[foreign],
        )
        .unwrap_err();
        assert_eq!(foreign_target.code, "WORKSPACE_COLLECTION_SCOPE_MISMATCH");
        let dangling = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["managers"]),
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(dangling.code, "WORKSPACE_RELATION_DANGLING_REFERENCE");
    }

    #[test]
    fn delete_command_requires_actor_and_permission_then_plans_restrict() {
        let sources = vec![
            source_record(Some("crew-1")),
            source_record(Some("crew-2")),
            source_record(None),
        ];
        let anonymous = plan_relation_delete_for_command(
            &relation(),
            &source_menu(),
            &target_menu(),
            &delete_input(&["managers"], "  "),
            &target_record("crew-3"),
            &sources,
        )
        .unwrap_err();
        assert_eq!(anonymous.code, "WORKSPACE_RELATION_UNAUTHENTICATED");
        assert_eq!(anonymous.kind, FailureKind::Unauthenticated);
        let staff = plan_relation_delete_for_command(
            &relation(),
            &source_menu(),
            &target_menu(),
            &delete_input(&["staff"], "editor-1"),
            &target_record("crew-3"),
            &sources,
        )
        .unwrap_err();
        assert_eq!(staff.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let blocked = plan_relation_delete_for_command(
            &relation(),
            &source_menu(),
            &target_menu(),
            &delete_input(&["managers"], "editor-1"),
            &target_record("crew-1"),
            &sources,
        )
        .unwrap_err();
        assert_eq!(blocked.code, "WORKSPACE_RELATION_DELETE_RESTRICTED");
        assert_eq!(blocked.kind, FailureKind::Conflict);
        let plan = plan_relation_delete_for_command(
            &relation(),
            &source_menu(),
            &target_menu(),
            &delete_input(&["managers"], "editor-1"),
            &target_record("crew-3"),
            &sources,
        )
        .unwrap();
        assert_eq!(plan, RelationDeletionPlan::default());
    }

    #[test]
    fn delete_command_clear_plan_needs_manager_and_clears_only_references() {
        let mut clearing = relation();
        clearing.on_delete = RelationOnDelete::Clear;
        let referencing = source_record(Some("crew-1"));
        let before = referencing.clone();
        let staff = plan_relation_delete_for_command(
            &clearing,
            &source_menu(),
            &target_menu(),
            &delete_input(&["staff"], "editor-1"),
            &target_record("crew-1"),
            &[referencing.clone()],
        )
        .unwrap_err();
        assert_eq!(staff.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let plan = plan_relation_delete_for_command(
            &clearing,
            &source_menu(),
            &target_menu(),
            &delete_input(&["managers"], "editor-1"),
            &target_record("crew-1"),
            &[referencing.clone(), source_record(Some("crew-2"))],
        )
        .unwrap();
        assert_eq!(referencing, before);
        assert_eq!(plan.cleared.len(), 1);
        assert!(!plan.cleared[0].values.contains_key("lead"));
        assert!(plan.cascade.is_empty());
    }

    #[test]
    fn stored_record_carries_definition_scope_and_stale_version_fails_closed() {
        let values = BTreeMap::from([
            ("note".to_owned(), json!("hello")),
            ("hours".to_owned(), json!(8)),
            ("lead".to_owned(), json!("crew-1")),
        ]);
        let stored = stored_record(&source_menu(), 1, values);
        assert_eq!(stored.company_id, "company");
        assert_eq!(stored.menu_id, "menu-shift-record");
        assert_eq!(stored.collection, "ext_shift_records");
        let targets = vec![target_record("crew-1")];
        let resolved = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["managers"]),
            &stored,
            &targets,
        )
        .unwrap();
        assert_eq!(resolved.target_key, Some(json!("crew-1")));
        let stale = stored_record(&source_menu(), 2, stored.values.clone());
        let err = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["managers"]),
            &stale,
            &targets,
        )
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_COLLECTION_VERSION_MISMATCH");
    }

    struct Ports {
        menus: Vec<MenuDefinition>,
        saved: Vec<MenuSubmissionRecord>,
        stored: Vec<StoredMenuSubmission>,
        edits: Vec<MenuSubmissionEditRecord>,
        target_reads: usize,
        revoke_target: bool,
    }

    impl SupplementaryMenuPorts for Ports {
        type Error = BusinessError;

        async fn published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, BusinessError> {
            let found = self
                .menus
                .iter()
                .find(|value| value.id == menu_id && value.company_id == company_id)
                .cloned();
            if menu_id == "menu-crew-record" {
                self.target_reads += 1;
                if self.revoke_target && self.target_reads > 1 {
                    return Ok(found.map(|mut definition| {
                        definition.fields[0].read_audience = vec!["supervisors".to_owned()];
                        definition
                    }));
                }
            }
            Ok(found)
        }

        async fn pending_review(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, BusinessError> {
            Ok(None)
        }

        async fn save_pending_review(
            &mut self,
            _draft: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_published(
            &mut self,
            _definition: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_draft(&mut self, _draft: &MenuDraftRecord) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn load_draft(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, BusinessError> {
            Ok(None)
        }

        async fn save_submission(
            &mut self,
            record: &MenuSubmissionRecord,
        ) -> Result<(), BusinessError> {
            self.saved.push(record.clone());
            Ok(())
        }

        async fn stored_submissions(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
            version: i64,
            limit: usize,
        ) -> Result<Vec<StoredMenuSubmission>, BusinessError> {
            let mut rows: Vec<StoredMenuSubmission> = self
                .stored
                .iter()
                .filter(|row| row.version == version)
                .cloned()
                .collect();
            rows.truncate(limit);
            Ok(rows)
        }

        async fn update_submission(
            &mut self,
            record: &MenuSubmissionEditRecord,
        ) -> Result<(), BusinessError> {
            let Some(row) = self.stored.iter_mut().find(|row| {
                row.id == record.submission_id && row.version == record.submission.version
            }) else {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "MENU_SUBMISSION_NOT_FOUND",
                    "No editable supplementary menu submission exists for this menu.",
                ));
            };
            row.values = record
                .submission
                .values
                .iter()
                .map(|(name, value)| (name.clone(), value.as_json()))
                .collect();
            self.edits.push(record.clone());
            Ok(())
        }
    }

    fn store() -> Ports {
        Ports {
            target_reads: 0,
            revoke_target: false,
            menus: vec![source_menu(), target_menu()],
            saved: Vec::new(),
            stored: vec![StoredMenuSubmission {
                id: 7,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: BTreeMap::from([
                    ("note".to_owned(), json!("hello")),
                    ("hours".to_owned(), json!(8)),
                    ("lead".to_owned(), json!("crew-1")),
                ]),
            }],
            edits: Vec::new(),
        }
    }

    fn submission_input(input: &RelationWriteInput, lead: &str) -> MenuSubmissionInput {
        MenuSubmissionInput {
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "hello", "hours": 8, "lead": lead}),
        }
    }

    #[tokio::test]
    async fn submit_with_relation_saves_only_a_scoped_existing_reference() {
        let targets = vec![target_record("crew-1")];
        let input = write_input(&["managers"]);
        let mut ports = store();
        let validated = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &submission_input(&input, "crew-1"),
            "editor-1",
            None,
            None,
            "relation-submit-001",
            &targets,
        )
        .await
        .unwrap();
        assert_eq!(
            validated.values.get("lead").map(|value| value.as_json()),
            Some(json!("crew-1"))
        );
        assert_eq!(ports.saved.len(), 1);
        assert_eq!(ports.saved[0].idempotency_key, "relation-submit-001");
        let mut ports = store();
        let dangling = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &submission_input(&input, "missing"),
            "editor-1",
            None,
            None,
            "relation-submit-002",
            &targets,
        )
        .await
        .unwrap_err();
        assert_eq!(dangling.code, "WORKSPACE_RELATION_DANGLING_REFERENCE");
        assert!(ports.saved.is_empty());
        let mut mismatched = submission_input(&input, "crew-1");
        mismatched.authorized_fields = BTreeSet::from(["note".to_owned()]);
        let mut ports = store();
        let mismatched = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &mismatched,
            "editor-1",
            None,
            None,
            "relation-submit-003",
            &targets,
        )
        .await
        .unwrap_err();
        assert_eq!(mismatched.code, "WORKSPACE_RELATION_INVALID");
        assert!(ports.saved.is_empty());
    }

    #[test]
    fn relation_entrypoint_futures_are_send() {
        fn assert_send<T: Send>(_: &T) {}
        let targets = vec![target_record("crew-1")];
        let input = write_input(&["managers"]);
        let rel = relation();
        let edit_input = MenuSubmissionEditInput {
            submission_id: 7,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "hello", "hours": 8, "lead": "crew-1"}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let mut ports = store();
        assert_send(&EditPorts(&mut ports));
        let sub_input = submission_input(&input, "crew-1");
        {
            let submit = submit_menu_submission_with_relation(
                &mut ports,
                &rel,
                &input,
                &sub_input,
                "editor-1",
                None,
                None,
                "relation-send-001",
                &targets,
            );
            assert_send(&submit);
        }
        let edit = edit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &edit_input,
            "editor-1",
            &targets,
        );
        assert_send(&edit);
    }

    #[tokio::test]
    async fn edit_with_relation_rejects_dangling_before_any_update() {
        let targets = vec![target_record("crew-1")];
        let input = write_input(&["managers"]);
        let edit_input = |lead: &str| MenuSubmissionEditInput {
            submission_id: 7,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "hello", "hours": 8, "lead": lead}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let mut ports = store();
        let dangling = edit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &edit_input("missing"),
            "editor-1",
            &targets,
        )
        .await
        .unwrap_err();
        assert_eq!(dangling.code, "WORKSPACE_RELATION_DANGLING_REFERENCE");
        assert!(ports.edits.is_empty());
        assert_eq!(ports.stored[0].values.get("lead"), Some(&json!("crew-1")));
        let mut ports = store();
        edit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &edit_input("crew-1"),
            "editor-1",
            &targets,
        )
        .await
        .unwrap();
        assert_eq!(ports.edits.len(), 1);
    }

    #[tokio::test]
    async fn async_relation_writes_reject_stale_target_authority() {
        let targets = vec![target_record("crew-1")];
        let input = write_input(&["managers"]);
        let mut ports = store();
        ports.revoke_target = true;
        let stale = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &submission_input(&input, "crew-1"),
            "editor-1",
            None,
            None,
            "relation-submit-stale",
            &targets,
        )
        .await
        .unwrap_err();
        assert_eq!(stale.code, "WORKSPACE_RELATION_STALE_AUTHORITY");
        assert_eq!(stale.kind, FailureKind::Conflict);
        assert!(ports.saved.is_empty());
        let edit_input = MenuSubmissionEditInput {
            submission_id: 7,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "hello", "hours": 8, "lead": "crew-1"}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let mut ports = store();
        ports.revoke_target = true;
        let stale = edit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &edit_input,
            "editor-1",
            &targets,
        )
        .await
        .unwrap_err();
        assert_eq!(stale.code, "WORKSPACE_RELATION_STALE_AUTHORITY");
        assert_eq!(stale.kind, FailureKind::Conflict);
        assert!(ports.edits.is_empty());
        assert_eq!(ports.stored[0].values.get("lead"), Some(&json!("crew-1")));
    }

    #[test]
    fn relation_guard_rejects_unknown_collection_and_mistyped_target_despite_reused_value() {
        let mut foreign_target = target_menu();
        foreign_target.id = "menu-other-record".to_owned();
        foreign_target.storage.collection = "ext_other_records".to_owned();
        let mut foreign_record = target_record("crew-1");
        foreign_record.menu_id = foreign_target.id.clone();
        foreign_record.collection = foreign_target.storage.collection.clone();
        let targets = vec![foreign_record];
        let write = check_relation_before_write(
            &relation(),
            &source_menu(),
            &foreign_target,
            &write_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(write.code, "WORKSPACE_RELATION_UNKNOWN_COLLECTION");
        assert_eq!(write.kind, FailureKind::Conflict);
        let read = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &foreign_target,
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(read.code, "WORKSPACE_RELATION_UNKNOWN_COLLECTION");
        let mut unknown_relation = relation();
        unknown_relation.target_collection = "ext_unknown_records".to_owned();
        let unknown = resolve_relation_for_read(
            &unknown_relation,
            &source_menu(),
            &target_menu(),
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &[target_record("crew-1")],
        )
        .unwrap_err();
        assert_eq!(unknown.code, "WORKSPACE_RELATION_UNKNOWN_COLLECTION");
        let mut mistyped_target = target_menu();
        mistyped_target.fields[0].kind = MenuFieldKind::Number;
        let mistyped = check_relation_before_write(
            &relation(),
            &source_menu(),
            &mistyped_target,
            &write_input(&["managers"]),
            &source_record(Some("crew-1")),
            &[target_record("crew-1")],
        )
        .unwrap_err();
        assert_eq!(mistyped.code, "WORKSPACE_RELATION_TYPE_MISMATCH");
        assert_eq!(mistyped.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn read_redacts_inaccessible_money_and_preserved_target_values() {
        let mut target = target_menu();
        target.fields[1].read_audience = vec!["supervisors".to_owned()];
        target.fields[2].read_audience = vec!["supervisors".to_owned()];
        target.fields.push(field(
            "bonus",
            MenuFieldKind::Money,
            "crew.bonus",
            &[],
            &[],
        ));
        let mut linked = target_record("crew-1");
        linked.values.insert("bonus".to_owned(), json!(500));
        linked
            .preserved
            .insert("legacy_secret".to_owned(), json!("old-schema"));
        let mut managers = read_input(&["managers"]);
        managers
            .approved_extension_fields
            .insert("crew.bonus".to_owned());
        let resolved = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target,
            &managers,
            &source_record(Some("crew-1")),
            &[linked.clone()],
        )
        .unwrap();
        assert_eq!(resolved.target_key, Some(json!("crew-1")));
        let visible = resolved.target.as_ref().unwrap();
        assert_eq!(
            visible.values.keys().cloned().collect::<Vec<_>>(),
            vec!["code".to_owned()]
        );
        assert!(visible.preserved.is_empty());
        let mut supervisors = read_input(&["managers", "supervisors"]);
        supervisors
            .approved_extension_fields
            .insert("crew.bonus".to_owned());
        let batch = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &target,
            &supervisors,
            &[source_record(Some("crew-1"))],
            &[linked],
        )
        .unwrap();
        let visible = batch[0].target.as_ref().unwrap();
        assert!(visible.values.contains_key("display"));
        assert!(visible.values.contains_key("level"));
        assert!(!visible.values.contains_key("bonus"));
        assert!(visible.preserved.is_empty());
    }

    #[test]
    fn relation_guards_materialize_audiences_before_target_disclosure() {
        let mut target = target_menu();
        target.fields[0].audience = vec!["supervisors".to_owned()];
        target.fields[0].read_audience = Vec::new();
        let targets = vec![target_record("crew-1")];
        let existing = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target,
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        let missing = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target,
            &read_input(&["managers"]),
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(existing.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(existing.code, missing.code);
        assert_eq!(existing.kind, missing.kind);
        assert_eq!(existing.kind, FailureKind::Forbidden);
        let batch = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &target,
            &read_input(&["managers"]),
            &[source_record(Some("crew-1"))],
            &targets,
        )
        .unwrap_err();
        assert_eq!(batch.code, existing.code);
        assert_eq!(batch.kind, existing.kind);
        let write_existing = check_relation_before_write(
            &relation(),
            &source_menu(),
            &target,
            &write_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        let write_missing = check_relation_before_write(
            &relation(),
            &source_menu(),
            &target,
            &write_input(&["managers"]),
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(write_existing.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(write_existing.code, write_missing.code);
        assert_eq!(write_existing.kind, write_missing.kind);
        let set_existing = check_relation_set_before_write(
            &relation(),
            &source_menu(),
            &target,
            &write_input(&["managers"]),
            &[source_record(Some("crew-1"))],
            &targets,
        )
        .unwrap_err();
        let set_missing = check_relation_set_before_write(
            &relation(),
            &source_menu(),
            &target,
            &write_input(&["managers"]),
            &[source_record(Some("missing"))],
            &targets,
        )
        .unwrap_err();
        assert_eq!(set_existing.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(set_existing.code, set_missing.code);
        assert_eq!(set_existing.kind, set_missing.kind);
        assert_eq!(set_existing.kind, FailureKind::Forbidden);
        check_relation_set_before_write(
            &relation(),
            &source_menu(),
            &target,
            &write_input(&["managers"]),
            &[source_record(None)],
            &targets,
        )
        .unwrap();
        let delete_existing = plan_relation_delete_for_command(
            &relation(),
            &source_menu(),
            &target,
            &delete_input(&["managers"], "editor-1"),
            &target_record("crew-1"),
            &[source_record(Some("crew-1"))],
        )
        .unwrap_err();
        let delete_orphan = plan_relation_delete_for_command(
            &relation(),
            &source_menu(),
            &target,
            &delete_input(&["managers"], "editor-1"),
            &target_record("crew-3"),
            &[source_record(Some("crew-1"))],
        )
        .unwrap_err();
        assert_eq!(delete_existing.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(delete_existing.code, delete_orphan.code);
        assert_eq!(delete_existing.kind, delete_orphan.kind);
        assert_eq!(delete_existing.kind, FailureKind::Forbidden);
        let mut labelled = target_menu();
        labelled.fields[0].audience = Vec::new();
        labelled.fields[0].read_audience = Vec::new();
        labelled.fields[1].audience = vec!["supervisors".to_owned()];
        labelled.fields[1].read_audience = Vec::new();
        let resolved = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &labelled,
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap();
        let visible = resolved.target.as_ref().unwrap();
        assert!(visible.values.contains_key("code"));
        assert!(visible.values.contains_key("level"));
        assert!(!visible.values.contains_key("display"));
    }

    #[test]
    fn read_and_write_hide_archived_stale_and_foreign_linked_rows() {
        let mut archived = target_menu();
        archived.state = MenuDefinitionState::Disabled;
        let unpublished = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &archived,
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &[target_record("crew-1")],
        )
        .unwrap_err();
        assert_eq!(unpublished.code, "WORKSPACE_RELATION_MENU_NOT_PUBLISHED");
        assert_eq!(unpublished.kind, FailureKind::Conflict);
        let mut stale = target_record("crew-1");
        stale.version = 2;
        let denied = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["staff"]),
            &source_record(Some("crew-1")),
            &[stale.clone()],
        )
        .unwrap_err();
        assert_eq!(denied.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let stale_read = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &[stale.clone()],
        )
        .unwrap_err();
        assert_eq!(stale_read.code, "WORKSPACE_COLLECTION_VERSION_MISMATCH");
        let stale_write = check_relation_before_write(
            &relation(),
            &source_menu(),
            &target_menu(),
            &write_input(&["staff"]),
            &source_record(Some("crew-1")),
            &[stale],
        )
        .unwrap_err();
        assert_eq!(stale_write.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let mut foreign_source = source_record(Some("crew-1"));
        foreign_source.company_id = "other".to_owned();
        let denied = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["staff"]),
            &foreign_source,
            &[target_record("crew-1")],
        )
        .unwrap_err();
        assert_eq!(denied.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let foreign = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["managers"]),
            &foreign_source,
            &[target_record("crew-1")],
        )
        .unwrap_err();
        assert_eq!(foreign.code, "WORKSPACE_COLLECTION_SCOPE_MISMATCH");
    }

    #[tokio::test]
    async fn async_submit_rejects_archived_target_without_saving() {
        let targets = vec![target_record("crew-1")];
        let input = write_input(&["managers"]);
        let mut ports = store();
        ports.menus[1].state = MenuDefinitionState::Disabled;
        let archived = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &submission_input(&input, "crew-1"),
            "editor-1",
            None,
            None,
            "relation-submit-archived",
            &targets,
        )
        .await
        .unwrap_err();
        assert_eq!(archived.code, "WORKSPACE_RELATION_MENU_NOT_PUBLISHED");
        assert_eq!(archived.kind, FailureKind::Conflict);
        assert!(ports.saved.is_empty());
    }

    #[test]
    fn batch_read_limits_fanout_and_rechecks_each_hop_without_disclosing_forbidden_records() {
        let targets = vec![target_record("crew-1")];
        let oversized: Vec<CollectionRecord> = (0..=1000).map(|_| source_record(None)).collect();
        let oversized_err = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["managers"]),
            &oversized,
            &targets,
        )
        .unwrap_err();
        assert_eq!(oversized_err.code, "WORKSPACE_RELATION_INVALID");
        assert_eq!(oversized_err.kind, FailureKind::InvalidInput);
        let forbidden_oversized = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["staff"]),
            &oversized,
            &targets,
        )
        .unwrap_err();
        assert_eq!(forbidden_oversized.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(forbidden_oversized.kind, FailureKind::Forbidden);
        let oversized_targets: Vec<CollectionRecord> =
            (0..=1000).map(|index| target_record(&format!("crew-{index}"))).collect();
        let targets_err = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["managers"]),
            &[source_record(Some("crew-1"))],
            &oversized_targets,
        )
        .unwrap_err();
        assert_eq!(targets_err.code, "WORKSPACE_RELATION_INVALID");
        let mut foreign_source = source_record(Some("crew-1"));
        foreign_source.company_id = "other".to_owned();
        let foreign_hop = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["managers"]),
            &[source_record(None), foreign_source],
            &targets,
        )
        .unwrap_err();
        assert_eq!(foreign_hop.code, "WORKSPACE_COLLECTION_SCOPE_MISMATCH");
        let mut foreign_target = target_record("crew-1");
        foreign_target.company_id = "other".to_owned();
        let missing = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["staff"]),
            &[source_record(Some("missing"))],
            &targets,
        )
        .unwrap_err();
        let foreign = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &read_input(&["staff"]),
            &[source_record(Some("crew-1"))],
            &[foreign_target],
        )
        .unwrap_err();
        assert_eq!(missing.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(foreign.code, missing.code);
        assert_eq!(foreign.kind, missing.kind);
    }
}
