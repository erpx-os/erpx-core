use crate::supplementary_menu::application_supplementary_menu::{
    MenuDraftRecord, MenuPublishGate, MenuSubmissionEditInput, MenuSubmissionEditRecord,
    MenuSubmissionInput, MenuSubmissionRecord, StoredMenuSubmission, SupplementaryMenuPorts,
    edit_menu_submission, submit_menu_submission, validate_menu_submission,
};
use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MAX_APPROVED_FIELDS, MenuDefinition, MenuDefinitionState, MenuField,
    MenuFieldKind, ValidatedMenuSubmission, identifier,
};
use crate::workspace::domain_workspace_collection::CollectionRecord;
use crate::workspace::domain_workspace_relation::{
    CollectionRelation, RelationCardinality, RelationDeletionPlan, ResolvedRelation,
    check_relation_set, check_relation_write_set_with_existing,
    check_relation_write_with_existing, plan_relation_delete, resolve_relation,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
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

fn relation_pair<'a>(
    relation: &CollectionRelation,
    source: &'a MenuDefinition,
    target: &'a MenuDefinition,
) -> Result<(&'a MenuField, &'a MenuField), BusinessError> {
    match (
        field_of(source, &relation.source_field),
        field_of(target, &relation.target_key_field),
    ) {
        (Some(source_field), Some(target_field)) => Ok((source_field, target_field)),
        _ => Err(field_not_permitted()),
    }
}

fn relation_type(source_field: &MenuField, target_field: &MenuField) -> Result<(), BusinessError> {
    if source_field.kind != target_field.kind
        || !matches!(source_field.kind, MenuFieldKind::Text | MenuFieldKind::Number)
    {
        return Err(type_mismatch());
    }
    Ok(())
}

fn materialized(definition: &MenuDefinition) -> MenuDefinition {
    let mut owned = definition.clone();
    owned.materialize_audiences();
    owned
}

fn visible_target(
    relation: &CollectionRelation,
    target: &MenuDefinition,
    actor_roles: &BTreeSet<String>,
    authorized_fields: &BTreeSet<String>,
    resolved: &mut ResolvedRelation,
) {
    let suppress = {
        let Some(record) = resolved.target.as_mut() else {
            return;
        };
        let visible: BTreeSet<&str> = target
            .fields
            .iter()
            .filter(|field| {
                field.kind != MenuFieldKind::Money
                    && field.read_permitted(actor_roles)
                    && authorized_fields.contains(&field.name)
            })
            .map(|field| field.name.as_str())
            .collect();
        record.values.retain(|name, _| visible.contains(name.as_str()));
        record.preserved.clear();
        record
            .values
            .keys()
            .all(|name| name == &relation.target_key_field)
    };
    if suppress {
        resolved.target = None;
        resolved.target_key = None;
    }
}

fn scope_check(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    company_id: &str,
    approved_fields: &BTreeSet<String>,
    strict: bool,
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
    let approved = ApprovedFields::new(approved_fields.iter().cloned());
    if strict && approved.len() != approved_fields.len() {
        return Err(invalid(
            "Provide only approved extension fields for the collection relation.",
        ));
    }
    Ok(approved)
}

fn write_precheck(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    input: &RelationWriteInput,
    linked: bool,
) -> Result<(MenuDefinition, MenuDefinition, ApprovedFields), BusinessError> {
    let (source, target) = (materialized(source), materialized(target));
    if !roles_valid(&input.actor_roles) {
        return Err(invalid("Provide bounded collection relation actor roles."));
    }
    if !authorized_valid(&input.authorized_fields) {
        return Err(invalid(
            "Provide bounded collection relation authorized fields.",
        ));
    }
    if !input.authorized_fields.contains(&relation.source_field) {
        return Err(field_not_permitted());
    }
    let (source_field, target_field) = relation_pair(relation, &source, &target)?;
    if !source_field.write_permitted(&input.actor_roles)
        || (linked
            && (!source_field.read_permitted(&input.actor_roles)
                || !target_field.read_permitted(&input.actor_roles)))
    {
        return Err(field_not_permitted());
    }
    relation_type(source_field, target_field)?;
    let approved = scope_check(
        relation,
        &source,
        &target,
        &input.company_id,
        &input.approved_extension_fields,
        true,
    )?;
    Ok((source, target, approved))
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
    pub authorized_fields: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RelationDeleteInput {
    pub company_id: String,
    pub approved_extension_fields: BTreeSet<String>,
    pub actor_roles: BTreeSet<String>,
    pub authorized_fields: BTreeSet<String>,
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

fn check_relation_before_write_with_existing(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    input: &RelationWriteInput,
    existing_record: Option<&CollectionRecord>,
    source_record: &CollectionRecord,
    targets: &[CollectionRecord],
) -> Result<(), BusinessError> {
    let linked = source_record.values.contains_key(&relation.source_field);
    let (source, target, approved) = write_precheck(relation, source, target, input, linked)?;
    check_relation_write_with_existing(
        relation,
        &source,
        &target,
        &approved,
        &input.actor_roles,
        &input.authorized_fields,
        existing_record,
        source_record,
        targets,
    )
}

pub fn check_relation_before_write(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    input: &RelationWriteInput,
    source_record: &CollectionRecord,
    targets: &[CollectionRecord],
) -> Result<(), BusinessError> {
    check_relation_before_write_with_existing(
        relation,
        source,
        target,
        input,
        None,
        source_record,
        targets,
    )
}

fn check_relation_submission_with_existing(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    input: &RelationWriteInput,
    existing_record: Option<&CollectionRecord>,
    submission: &ValidatedMenuSubmission,
    targets: &[CollectionRecord],
) -> Result<CollectionRecord, BusinessError> {
    let (source, target) = (materialized(source), materialized(target));
    let record = CollectionRecord {
        company_id: submission.company_id.clone(),
        menu_id: submission.menu_id.clone(),
        collection: submission.collection.clone(),
        version: submission.version,
        values: submission
            .values
            .iter()
            .map(|(name, value)| (name.clone(), value.as_json()))
            .collect(),
        preserved: BTreeMap::new(),
    };
    check_relation_before_write_with_existing(
        relation,
        &source,
        &target,
        input,
        existing_record,
        &record,
        targets,
    )?;
    Ok(record)
}

pub fn check_relation_submission(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    input: &RelationWriteInput,
    submission: &ValidatedMenuSubmission,
    targets: &[CollectionRecord],
) -> Result<CollectionRecord, BusinessError> {
    check_relation_submission_with_existing(
        relation,
        source,
        target,
        input,
        None,
        submission,
        targets,
    )
}

pub fn check_relation_set_before_write(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    input: &RelationWriteInput,
    sources: &[CollectionRecord],
    targets: &[CollectionRecord],
) -> Result<(), BusinessError> {
    let linked = sources
        .iter()
        .any(|record| record.values.contains_key(&relation.source_field));
    let (source, target, approved) = write_precheck(relation, source, target, input, linked)?;
    check_relation_set(relation, &source, &target, &approved, sources, targets)
}

fn check_relation_set_before_write_with_existing(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    input: &RelationWriteInput,
    existing_record: Option<&CollectionRecord>,
    source_record: &CollectionRecord,
    sources: &[CollectionRecord],
    targets: &[CollectionRecord],
) -> Result<(), BusinessError> {
    let linked = source_record.values.contains_key(&relation.source_field);
    let (source, target, approved) = write_precheck(relation, source, target, input, linked)?;
    check_relation_write_set_with_existing(
        relation,
        &source,
        &target,
        &approved,
        &input.actor_roles,
        &input.authorized_fields,
        existing_record,
        source_record,
        sources,
        targets,
    )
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
    if !roles_valid(&input.actor_roles) {
        return Err(invalid("Provide bounded collection relation actor roles."));
    }
    if !authorized_valid(&input.authorized_fields) {
        return Err(invalid(
            "Provide bounded collection relation authorized fields.",
        ));
    }
    if !input.authorized_fields.contains(&relation.source_field)
        || !input.authorized_fields.contains(&relation.target_key_field)
    {
        return Err(field_not_permitted());
    }
    let (source_field, target_field) = relation_pair(relation, &source, &target)?;
    if !source_field.read_permitted(&input.actor_roles)
        || !target_field.read_permitted(&input.actor_roles)
    {
        return Err(field_not_permitted());
    }
    relation_type(source_field, target_field)?;
    let approved = scope_check(
        relation,
        &source,
        &target,
        &input.company_id,
        &input.approved_extension_fields,
        false,
    )?;
    let mut resolved = resolve_relation(
        relation,
        &source,
        &target,
        &approved,
        &input.actor_roles,
        source_record,
        targets,
    )?;
    visible_target(
        relation,
        &target,
        &input.actor_roles,
        &input.authorized_fields,
        &mut resolved,
    );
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
    if !roles_valid(&input.actor_roles) {
        return Err(invalid("Provide bounded collection relation actor roles."));
    }
    if !authorized_valid(&input.authorized_fields) {
        return Err(invalid(
            "Provide bounded collection relation authorized fields.",
        ));
    }
    if !input.authorized_fields.contains(&relation.source_field)
        || !input.authorized_fields.contains(&relation.target_key_field)
    {
        return Err(field_not_permitted());
    }
    let (source_field, target_field) = relation_pair(relation, &source, &target)?;
    if !source_field.read_permitted(&input.actor_roles)
        || !target_field.read_permitted(&input.actor_roles)
    {
        return Err(field_not_permitted());
    }
    relation_type(source_field, target_field)?;
    let approved = scope_check(
        relation,
        &source,
        &target,
        &input.company_id,
        &input.approved_extension_fields,
        false,
    )?;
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
        visible_target(
            relation,
            &target,
            &input.actor_roles,
            &input.authorized_fields,
            &mut item,
        );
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
    if !authorized_valid(&input.authorized_fields) {
        return Err(invalid(
            "Provide bounded collection relation authorized fields.",
        ));
    }
    if !input.authorized_fields.contains(&relation.source_field)
        || !input.authorized_fields.contains(&relation.target_key_field)
    {
        return Err(field_not_permitted());
    }
    let (source_field, target_field) = relation_pair(relation, &source, &target)?;
    if !source_field.write_permitted(&input.actor_roles)
        || !source_field.read_permitted(&input.actor_roles)
        || !target_field.read_permitted(&input.actor_roles)
    {
        return Err(field_not_permitted());
    }
    relation_type(source_field, target_field)?;
    let approved = scope_check(
        relation,
        &source,
        &target,
        &input.company_id,
        &input.approved_extension_fields,
        true,
    )?;
    plan_relation_delete(relation, &source, &target, &approved, target_record, sources)
}

async fn relation_definitions<P: SupplementaryMenuPorts + Send>(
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

fn is_self_relation(relation: &CollectionRelation) -> bool {
    relation.source_menu_id == relation.target_menu_id
        && relation.source_collection == relation.target_collection
}

fn substitute(
    mut fresh: Vec<CollectionRecord>,
    existing: &CollectionRecord,
    edited: &CollectionRecord,
) -> Result<Vec<CollectionRecord>, BusinessError> {
    let Some(slot) = fresh
        .iter_mut()
        .find(|record| record.values == existing.values)
    else {
        return Err(stale_authority());
    };
    *slot = edited.clone();
    Ok(fresh)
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

async fn existing_for_edit<P: SupplementaryMenuPorts + Send>(
    ports: &mut P,
    definition: &MenuDefinition,
    edit_input: &MenuSubmissionEditInput,
    actor_id: &str,
) -> Result<Option<CollectionRecord>, P::Error> {
    if edit_input.submission_id < 1 {
        return Ok(None);
    }
    let row = ports
        .stored_submission_for_edit(
            &edit_input.menu_id,
            &edit_input.company_id,
            edit_input.expected_version,
            edit_input.submission_id,
            Some(actor_id.trim()),
            edit_input.write_all_records,
            edit_input.branch_id.as_deref(),
            edit_input.department_id.as_deref(),
        )
        .await?;
    let row = match row {
        Some(row) => Some(row),
        None => ports
            .stored_submissions_scoped(
                &edit_input.menu_id,
                &edit_input.company_id,
                edit_input.expected_version,
                FRESH_PAGE,
                Some(actor_id.trim()),
                edit_input.write_all_records,
                edit_input.branch_id.as_deref(),
                edit_input.department_id.as_deref(),
            )
            .await?
            .into_iter()
            .find(|row| {
                row.id == edit_input.submission_id && row.version == edit_input.expected_version
            }),
    };
    Ok(row.map(|row| stored_record(definition, row.version, row.values)))
}

async fn fresh_records<P: SupplementaryMenuPorts + Send>(
    ports: &mut P,
    menu_id: &str,
    definition: &MenuDefinition,
    company_id: &str,
    exceeds: &'static str,
) -> Result<Vec<CollectionRecord>, P::Error> {
    let rows = ports
        .stored_submissions(menu_id, company_id, definition.version, FRESH_PAGE)
        .await?;
    if rows.len() >= FRESH_PAGE {
        return Err(invalid(exceeds).into());
    }
    Ok(rows
        .into_iter()
        .map(|row| stored_record(definition, row.version, row.values))
        .collect())
}

async fn fresh_targets<P: SupplementaryMenuPorts + Send>(
    ports: &mut P,
    relation: &CollectionRelation,
    target: &MenuDefinition,
    company_id: &str,
) -> Result<Vec<CollectionRecord>, P::Error> {
    fresh_records(
        ports,
        &relation.target_menu_id,
        target,
        company_id,
        "A collection relation target collection exceeds the bounded fresh read.",
    )
    .await
}

async fn fresh_sources<P: SupplementaryMenuPorts + Send>(
    ports: &mut P,
    relation: &CollectionRelation,
    source: &MenuDefinition,
    company_id: &str,
) -> Result<Vec<CollectionRecord>, P::Error> {
    fresh_records(
        ports,
        &relation.source_menu_id,
        source,
        company_id,
        "A collection relation source collection exceeds the bounded fresh read.",
    )
    .await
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

pub async fn submit_menu_submission_with_relation<P: SupplementaryMenuPorts + Send>(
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
    let idempotency_key = CommandKey::new(idempotency_key)?;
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
    let linked = validated.values.contains_key(&relation.source_field);
    let (source, target) = relation_definitions(ports, relation, &input.company_id).await?;
    if !linked {
        check_relation_submission(relation, &source, &target, input, &validated, targets)?;
    }
    if linked {
        write_precheck(relation, &source, &target, input, true)?;
    }
    let (fresh_source, fresh_target) =
        relation_definitions(ports, relation, &input.company_id).await?;
    if fresh_source != source || fresh_target != target {
        return Err(stale_authority().into());
    }
    if linked || is_self_relation(relation) {
        let fresh = fresh_targets(ports, relation, &fresh_target, &input.company_id).await?;
        let record = check_relation_submission(
            relation,
            &fresh_source,
            &fresh_target,
            input,
            &validated,
            &fresh,
        )?;
        if is_self_relation(relation) {
            check_relation_set_before_write_with_existing(
                relation,
                &fresh_source,
                &fresh_target,
                input,
                None,
                &record,
                &fresh,
                &fresh,
            )?;
        } else if relation.cardinality == RelationCardinality::OneToOne {
            let mut sources =
                fresh_sources(ports, relation, &fresh_source, &input.company_id).await?;
            sources.push(record);
            check_relation_set_before_write(
                relation,
                &fresh_source,
                &fresh_target,
                input,
                &sources,
                &fresh,
            )?;
        }
    }
    submit_menu_submission(
        ports,
        submission_input,
        actor_id,
        branch_id,
        department_id,
        idempotency_key.as_str(),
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
    let linked = validated.values.contains_key(&relation.source_field);
    let (source, target) = relation_definitions(ports, relation, &input.company_id).await?;
    let self_relation = is_self_relation(relation);
    let needs_existing = self_relation
        || (linked && relation.cardinality == RelationCardinality::OneToOne);
    let existing = if needs_existing {
        existing_for_edit(ports, &source, edit_input, actor_id).await?
    } else {
        None
    };
    let new_key = validated
        .values
        .get(&relation.target_key_field)
        .map(|value| value.as_json());
    let key_changed = self_relation
        && existing.as_ref().is_none_or(|record| {
            record.values.get(&relation.target_key_field) != new_key.as_ref()
        });
    if !linked && !key_changed {
        check_relation_submission(relation, &source, &target, input, &validated, targets)?;
    }
    if linked || key_changed {
        write_precheck(relation, &source, &target, input, true)?;
    }
    let (fresh_source, fresh_target) =
        relation_definitions(ports, relation, &input.company_id).await?;
    if fresh_source != source || fresh_target != target {
        return Err(stale_authority().into());
    }
    if needs_existing && existing.is_none() {
        return Err(stale_authority().into());
    }
    if linked || key_changed {
        let fresh = fresh_targets(ports, relation, &fresh_target, &input.company_id).await?;
        let edited = check_relation_submission_with_existing(
            relation,
            &fresh_source,
            &fresh_target,
            input,
            existing.as_ref(),
            &validated,
            &fresh,
        )?;
        if key_changed {
            let Some(existing) = existing.as_ref() else {
                return Err(stale_authority().into());
            };
            let substituted = substitute(fresh, existing, &edited)?;
            check_relation_set_before_write(
                relation,
                &fresh_source,
                &fresh_target,
                input,
                &substituted,
                &substituted,
            )?;
        } else if linked
            && relation.cardinality == RelationCardinality::OneToOne
            && !self_relation
        {
            let stored_sources =
                fresh_sources(ports, relation, &fresh_source, &input.company_id).await?;
            let Some(existing) = existing.as_ref() else {
                return Err(stale_authority().into());
            };
            let sources = substitute(stored_sources, existing, &edited)?;
            check_relation_set_before_write(
                relation,
                &fresh_source,
                &fresh_target,
                input,
                &sources,
                &fresh,
            )?;
        }
    }
    let mut edit_ports = EditPorts(ports);
    edit_menu_submission(&mut edit_ports, edit_input, actor_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::application_supplementary_menu::{
        MenuDraftRecord, MenuPublishGate, MenuSubmissionEditRecord, MenuSubmissionRecord,
        StoredMenuSubmission,
    };
    use crate::supplementary_menu::domain_supplementary_menu::{MenuFieldKind, MenuStorageBinding, MenuSubmission};
    use crate::workspace::domain_workspace_relation::{RelationCardinality, RelationOnDelete};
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
            authorized_fields: BTreeSet::from([
                "lead".to_owned(),
                "code".to_owned(),
                "display".to_owned(),
                "level".to_owned(),
            ]),
        }
    }

    fn delete_input(tags: &[&str], actor_id: &str) -> RelationDeleteInput {
        RelationDeleteInput {
            company_id: "company".to_owned(),
            approved_extension_fields: approved(),
            actor_roles: roles(tags),
            authorized_fields: BTreeSet::from([
                "lead".to_owned(),
                "code".to_owned(),
                "display".to_owned(),
                "level".to_owned(),
            ]),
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
    fn write_guard_rejects_forged_approved_extension_fields() {
        let targets = vec![target_record("crew-1")];
        for forged in ["core.users", "BAD FIELD"] {
            let mut forged_input = write_input(&["managers"]);
            forged_input
                .approved_extension_fields
                .insert(forged.to_owned());
            let denied = check_relation_before_write(
                &relation(),
                &source_menu(),
                &target_menu(),
                &forged_input,
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err();
            assert_eq!(denied.code, "WORKSPACE_RELATION_INVALID");
            assert_eq!(denied.kind, FailureKind::InvalidInput);
            let denied_submission = check_relation_submission(
                &relation(),
                &source_menu(),
                &target_menu(),
                &forged_input,
                &validated(Some("crew-1")),
                &targets,
            )
            .unwrap_err();
            assert_eq!(denied_submission.code, "WORKSPACE_RELATION_INVALID");
            let denied_set = check_relation_set_before_write(
                &relation(),
                &source_menu(),
                &target_menu(),
                &forged_input,
                &[source_record(Some("crew-1"))],
                &targets,
            )
            .unwrap_err();
            assert_eq!(denied_set.code, "WORKSPACE_RELATION_INVALID");
            let mut forged_delete = delete_input(&["managers"], "editor-1");
            forged_delete
                .approved_extension_fields
                .insert(forged.to_owned());
            let denied_delete = plan_relation_delete_for_command(
                &relation(),
                &source_menu(),
                &target_menu(),
                &forged_delete,
                &target_record("crew-3"),
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err();
            assert_eq!(denied_delete.code, "WORKSPACE_RELATION_INVALID");
        }
    }

    #[test]
    fn read_guard_still_filters_forged_approved_extension_fields() {
        let targets = vec![target_record("crew-1")];
        let mut forged_input = read_input(&["managers"]);
        forged_input
            .approved_extension_fields
            .insert("core.users".to_owned());
        let resolved = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &forged_input,
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap();
        assert_eq!(resolved.target, Some(target_record("crew-1")));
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
    fn delete_command_hides_references_from_actor_denied_source_read() {
        let mut source = source_menu();
        source.fields[2].read_audience = vec!["supervisors".to_owned()];
        let denied = plan_relation_delete_for_command(
            &relation(),
            &source,
            &target_menu(),
            &delete_input(&["managers"], "editor-1"),
            &target_record("crew-1"),
            &[source_record(Some("crew-1"))],
        )
        .unwrap_err();
        let denied_unreferenced = plan_relation_delete_for_command(
            &relation(),
            &source,
            &target_menu(),
            &delete_input(&["managers"], "editor-1"),
            &target_record("crew-3"),
            &[source_record(Some("crew-2"))],
        )
        .unwrap_err();
        assert_eq!(denied.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        assert_eq!(denied_unreferenced.code, denied.code);
        assert_eq!(denied_unreferenced.kind, denied.kind);
        let mut clearing = relation();
        clearing.on_delete = RelationOnDelete::Clear;
        let denied_clear = plan_relation_delete_for_command(
            &clearing,
            &source,
            &target_menu(),
            &delete_input(&["managers"], "editor-1"),
            &target_record("crew-1"),
            &[source_record(Some("crew-1"))],
        )
        .unwrap_err();
        assert_eq!(denied_clear.code, denied.code);
        assert_eq!(denied_clear.kind, denied.kind);
        let plan = plan_relation_delete_for_command(
            &clearing,
            &source,
            &target_menu(),
            &delete_input(&["managers", "supervisors"], "editor-1"),
            &target_record("crew-1"),
            &[source_record(Some("crew-1")), source_record(Some("crew-2"))],
        )
        .unwrap();
        assert_eq!(plan.cleared.len(), 1);
    }

    #[test]
    fn delete_reverse_navigation_requires_both_record_grants_without_disclosing_references() {
        let mut no_source = delete_input(&["managers"], "editor-1");
        no_source.authorized_fields.remove("lead");
        let mut no_target = delete_input(&["managers"], "editor-1");
        no_target.authorized_fields.remove("code");
        let mut stale_target = target_record("crew-1");
        stale_target.version = 2;
        let mut stale_source = source_record(Some("crew-1"));
        stale_source.version = 2;
        let mut foreign_source = source_record(Some("crew-1"));
        foreign_source.company_id = "other".to_owned();
        let denied = [
            plan_relation_delete_for_command(
                &relation(),
                &source_menu(),
                &target_menu(),
                &no_source,
                &target_record("crew-1"),
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err(),
            plan_relation_delete_for_command(
                &relation(),
                &source_menu(),
                &target_menu(),
                &no_source,
                &target_record("crew-3"),
                &[source_record(Some("crew-2"))],
            )
            .unwrap_err(),
            plan_relation_delete_for_command(
                &relation(),
                &source_menu(),
                &target_menu(),
                &no_source,
                &stale_target,
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err(),
            plan_relation_delete_for_command(
                &relation(),
                &source_menu(),
                &target_menu(),
                &no_target,
                &target_record("crew-1"),
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err(),
            plan_relation_delete_for_command(
                &relation(),
                &source_menu(),
                &target_menu(),
                &no_target,
                &target_record("crew-3"),
                &[source_record(Some("crew-2"))],
            )
            .unwrap_err(),
            plan_relation_delete_for_command(
                &relation(),
                &source_menu(),
                &target_menu(),
                &no_target,
                &target_record("crew-1"),
                &[stale_source],
            )
            .unwrap_err(),
            plan_relation_delete_for_command(
                &relation(),
                &source_menu(),
                &target_menu(),
                &no_target,
                &target_record("crew-1"),
                &[foreign_source],
            )
            .unwrap_err(),
        ];
        assert!(
            denied.iter().all(|err| {
                err.code == "WORKSPACE_RELATION_FIELD_NOT_PERMITTED"
                    && err.kind == FailureKind::Forbidden
            })
        );
        let permitted = plan_relation_delete_for_command(
            &relation(),
            &source_menu(),
            &target_menu(),
            &delete_input(&["managers"], "editor-1"),
            &target_record("crew-1"),
            &[source_record(Some("crew-1"))],
        )
        .unwrap_err();
        assert_eq!(permitted.code, "WORKSPACE_RELATION_DELETE_RESTRICTED");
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
        targets_stored: Vec<StoredMenuSubmission>,
        hide_fresh_target: bool,
        mutate_fresh_self_row: bool,
        delete_fresh_self_row: bool,
        limit_edit_lookup: bool,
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
            menu_id: &str,
            _company_id: &str,
            version: i64,
            limit: usize,
        ) -> Result<Vec<StoredMenuSubmission>, BusinessError> {
            if !(1..=1001).contains(&limit) {
                return Err(BusinessError::invalid(
                    "SUPPLEMENTARY_MENU_INPUT_INVALID",
                    "Provide a bounded supplementary menu submission read.",
                ));
            }
            if menu_id == "menu-crew-record" {
                if self.hide_fresh_target {
                    return Ok(Vec::new());
                }
                let mut rows: Vec<StoredMenuSubmission> = self
                    .targets_stored
                    .iter()
                    .filter(|row| row.version == version)
                    .cloned()
                    .collect();
                rows.truncate(limit);
                return Ok(rows);
            }
            let mut rows: Vec<StoredMenuSubmission> = self
                .stored
                .iter()
                .filter(|row| row.version == version)
                .cloned()
                .collect();
            rows.truncate(limit);
            if self.mutate_fresh_self_row {
                self.mutate_fresh_self_row = false;
                if let Some(row) = self.stored.iter_mut().find(|row| row.id == 7) {
                    row.values.insert("hours".to_owned(), json!(9));
                }
            }
            if self.delete_fresh_self_row {
                self.delete_fresh_self_row = false;
                self.stored.retain(|row| row.id != 7);
            }
            Ok(rows)
        }

        async fn stored_submission_for_edit(
            &mut self,
            menu_id: &str,
            _company_id: &str,
            version: i64,
            submission_id: i64,
            actor_id: Option<&str>,
            write_all_records: bool,
            branch_id: Option<&str>,
            department_id: Option<&str>,
        ) -> Result<Option<StoredMenuSubmission>, BusinessError> {
            if submission_id < 1 {
                return Ok(None);
            }
            let rows = if menu_id == "menu-crew-record" {
                &self.targets_stored
            } else {
                &self.stored
            };
            let mut candidates: Vec<StoredMenuSubmission> = rows
                .iter()
                .filter(|row| row.version == version)
                .cloned()
                .collect();
            if self.limit_edit_lookup {
                candidates.truncate(100);
            }
            let actor = actor_id.map(str::trim).filter(|actor| !actor.is_empty());
            let branch = branch_id.map(str::trim).filter(|value| !value.is_empty());
            let department = department_id
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let found = candidates.into_iter().find(|row| {
                row.id == submission_id
                    && (write_all_records
                        || actor.is_some_and(|actor| actor == row.actor_id)
                    || (branch.is_some_and(|branch| Some(branch) == row.branch_id.as_deref())
                        && department.is_some_and(|department| {
                            Some(department) == row.department_id.as_deref()
                        })))
            });
            if self.mutate_fresh_self_row {
                self.mutate_fresh_self_row = false;
                if let Some(row) = self.stored.iter_mut().find(|row| row.id == 7) {
                    row.values.insert("hours".to_owned(), json!(9));
                }
            }
            if self.delete_fresh_self_row {
                self.delete_fresh_self_row = false;
                self.stored.retain(|row| row.id != submission_id);
            }
            Ok(found)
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
            hide_fresh_target: false,
            mutate_fresh_self_row: false,
            delete_fresh_self_row: false,
            limit_edit_lookup: false,
            targets_stored: vec![StoredMenuSubmission {
                id: 11,
                version: 1,
                actor_id: "editor-2".to_owned(),
                branch_id: None,
                department_id: None,
                values: target_record("crew-1").values,
            }],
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

    #[tokio::test]
    async fn async_relation_writes_recheck_fresh_targets_before_save() {
        let targets = vec![target_record("crew-1")];
        let input = write_input(&["managers"]);
        let mut ports = store();
        ports.hide_fresh_target = true;
        let dangling = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &submission_input(&input, "crew-1"),
            "editor-1",
            None,
            None,
            "relation-submit-toctou",
            &targets,
        )
        .await
        .unwrap_err();
        assert_eq!(dangling.code, "WORKSPACE_RELATION_DANGLING_REFERENCE");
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
        ports.hide_fresh_target = true;
        let dangling = edit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &edit_input,
            "editor-1",
            &targets,
        )
        .await
        .unwrap_err();
        assert_eq!(dangling.code, "WORKSPACE_RELATION_DANGLING_REFERENCE");
        assert!(ports.edits.is_empty());
        assert_eq!(ports.stored[0].values.get("lead"), Some(&json!("crew-1")));
    }

    #[tokio::test]
    async fn async_relation_write_fails_closed_only_above_fanout_bound() {
        let input = write_input(&["managers"]);
        let stored_rows = |count: i64| {
            (0..count)
                .map(|index| StoredMenuSubmission {
                    id: 100 + index,
                    version: 1,
                    actor_id: "editor-2".to_owned(),
                    branch_id: None,
                    department_id: None,
                    values: target_record(&format!("crew-{index}")).values,
                })
                .collect::<Vec<_>>()
        };
        for lead in ["crew-0", "crew-149"] {
            let mut ports = store();
            ports.targets_stored = stored_rows(150);
            let key = format!("relation-submit-fresh-page-{lead}");
            let validated = submit_menu_submission_with_relation(
                &mut ports,
                &relation(),
                &input,
                &submission_input(&input, lead),
                "editor-1",
                None,
                None,
                &key,
                &[],
            )
            .await
            .unwrap();
            assert_eq!(
                validated.values.get("lead").map(|value| value.as_json()),
                Some(json!(lead))
            );
            assert_eq!(ports.saved.len(), 1);
        }
        let mut ports = store();
        ports.targets_stored = stored_rows(150);
        let dangling = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &submission_input(&input, "crew-151"),
            "editor-1",
            None,
            None,
            "relation-submit-fresh-page-dangling",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(dangling.code, "WORKSPACE_RELATION_DANGLING_REFERENCE");
        assert!(ports.saved.is_empty());
        let mut ports = store();
        ports.targets_stored = stored_rows(150);
        let edit_input = MenuSubmissionEditInput {
            submission_id: 7,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "hello", "hours": 8, "lead": "crew-149"}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        edit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &edit_input,
            "editor-1",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(ports.edits.len(), 1);
        let mut ports = store();
        ports.targets_stored = stored_rows(1000);
        let validated = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &submission_input(&input, "crew-999"),
            "editor-1",
            None,
            None,
            "relation-submit-fresh-page-exact",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(
            validated.values.get("lead").map(|value| value.as_json()),
            Some(json!("crew-999"))
        );
        assert_eq!(ports.saved.len(), 1);
        let mut ports = store();
        ports.targets_stored = stored_rows(1001);
        let err = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &submission_input(&input, "crew-0"),
            "editor-1",
            None,
            None,
            "relation-submit-fresh-page",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_RELATION_INVALID");
        assert!(ports.saved.is_empty());
        let mut ports = store();
        ports.targets_stored = stored_rows(1001);
        let edit_input = MenuSubmissionEditInput {
            submission_id: 7,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "hello", "hours": 8, "lead": "crew-0"}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let err = edit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &edit_input,
            "editor-1",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_RELATION_INVALID");
        assert!(ports.edits.is_empty());
    }

    #[tokio::test]
    async fn async_relation_write_denies_target_read_before_fresh_fanout() {
        let input = write_input(&["managers"]);
        let stored_rows = |count: i64| {
            (0..count)
                .map(|index| StoredMenuSubmission {
                    id: 100 + index,
                    version: 1,
                    actor_id: "editor-2".to_owned(),
                    branch_id: None,
                    department_id: None,
                    values: target_record(&format!("crew-{index}")).values,
                })
                .collect::<Vec<_>>()
        };
        let denied_ports = |count: i64| {
            let mut ports = store();
            ports.menus[1].fields[0].read_audience = vec!["supervisors".to_owned()];
            ports.targets_stored = stored_rows(count);
            ports
        };
        let mut ports = denied_ports(1);
        let small = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &submission_input(&input, "crew-0"),
            "editor-1",
            None,
            None,
            "relation-submit-denied-small",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(small.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(small.kind, FailureKind::Forbidden);
        assert!(ports.saved.is_empty());
        let mut ports = denied_ports(1001);
        let large = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &submission_input(&input, "crew-0"),
            "editor-1",
            None,
            None,
            "relation-submit-denied-large",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(large.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(large.kind, FailureKind::Forbidden);
        assert!(ports.saved.is_empty());
        let mut ports = denied_ports(1001);
        let edit_input = MenuSubmissionEditInput {
            submission_id: 7,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "hello", "hours": 8, "lead": "crew-0"}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let large_edit = edit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &edit_input,
            "editor-1",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(large_edit.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(large_edit.kind, FailureKind::Forbidden);
        assert!(ports.edits.is_empty());
    }

    #[tokio::test]
    async fn edit_with_self_relation_rejects_renaming_a_referenced_target_key() {
        let mut rel = relation();
        rel.source_menu_id = "menu-shift-record".to_owned();
        rel.source_collection = "ext_shift_records".to_owned();
        rel.target_menu_id = "menu-shift-record".to_owned();
        rel.target_collection = "ext_shift_records".to_owned();
        rel.target_key_field = "note".to_owned();
        let input = write_input(&["managers"]);
        let edit_input = MenuSubmissionEditInput {
            submission_id: 7,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "e9", "hours": 8}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let edited_row = StoredMenuSubmission {
            id: 7,
            version: 1,
            actor_id: "editor-1".to_owned(),
            branch_id: None,
            department_id: None,
            values: BTreeMap::from([
                ("note".to_owned(), json!("e1")),
                ("hours".to_owned(), json!(8)),
            ]),
        };
        let child_row = StoredMenuSubmission {
            id: 8,
            version: 1,
            actor_id: "editor-1".to_owned(),
            branch_id: None,
            department_id: None,
            values: BTreeMap::from([
                ("note".to_owned(), json!("e2")),
                ("hours".to_owned(), json!(8)),
                ("lead".to_owned(), json!("e1")),
            ]),
        };
        let mut ports = store();
        ports.menus = vec![source_menu()];
        ports.stored = vec![edited_row.clone(), child_row];
        let orphaned = edit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &edit_input,
            "editor-1",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(orphaned.code, "WORKSPACE_RELATION_DANGLING_REFERENCE");
        assert!(ports.edits.is_empty());
        assert_eq!(ports.stored[0].values.get("note"), Some(&json!("e1")));
        let mut ports = store();
        ports.menus = vec![source_menu()];
        ports.stored = vec![edited_row];
        edit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &edit_input,
            "editor-1",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(ports.edits.len(), 1);
        assert_eq!(ports.stored[0].values.get("note"), Some(&json!("e9")));
    }

    #[tokio::test]
    async fn edit_with_self_relation_rejects_rename_when_fresh_row_changed_between_reads() {
        let mut rel = relation();
        rel.target_menu_id = "menu-shift-record".to_owned();
        rel.target_collection = "ext_shift_records".to_owned();
        rel.target_key_field = "note".to_owned();
        let input = write_input(&["managers"]);
        let edit_input = MenuSubmissionEditInput {
            submission_id: 7,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "e9", "hours": 8}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let mut ports = store();
        ports.menus = vec![source_menu()];
        ports.mutate_fresh_self_row = true;
        ports.stored = vec![
            StoredMenuSubmission {
                id: 7,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: BTreeMap::from([
                    ("note".to_owned(), json!("e1")),
                    ("hours".to_owned(), json!(8)),
                ]),
            },
            StoredMenuSubmission {
                id: 8,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: BTreeMap::from([
                    ("note".to_owned(), json!("e2")),
                    ("hours".to_owned(), json!(8)),
                    ("lead".to_owned(), json!("e1")),
                ]),
            },
        ];
        let stale = edit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &edit_input,
            "editor-1",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(stale.code, "WORKSPACE_RELATION_STALE_AUTHORITY");
        assert_eq!(stale.kind, FailureKind::Conflict);
        assert!(ports.edits.is_empty());
        assert_eq!(ports.stored[0].values.get("note"), Some(&json!("e1")));
        assert_eq!(ports.stored[0].values.get("hours"), Some(&json!(9)));
    }

    #[tokio::test]
    async fn edit_with_self_relation_unlinked_rename_onto_existing_key_beyond_first_page_is_rejected() {
        let mut rel = relation();
        rel.target_menu_id = "menu-shift-record".to_owned();
        rel.target_collection = "ext_shift_records".to_owned();
        rel.target_key_field = "note".to_owned();
        let input = write_input(&["managers"]);
        let row = |id: i64, note: &str, lead: Option<&str>| {
            let mut values = BTreeMap::from([
                ("note".to_owned(), json!(note)),
                ("hours".to_owned(), json!(8)),
            ]);
            if let Some(lead) = lead {
                values.insert("lead".to_owned(), json!(lead));
            }
            StoredMenuSubmission {
                id,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values,
            }
        };
        let mut stored: Vec<StoredMenuSubmission> = (0..150)
            .map(|index| row(100 + index, &format!("filler-{index}"), None))
            .collect();
        stored.push(row(7, "e1", None));
        stored.push(row(8, "e2", None));
        stored.push(row(9, "e3", Some("e1")));
        let edit_input = MenuSubmissionEditInput {
            submission_id: 7,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "e2", "hours": 8}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let mut ports = store();
        ports.menus = vec![source_menu()];
        ports.stored = stored;
        let err = edit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &edit_input,
            "editor-1",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE");
        assert!(ports.edits.is_empty());
        let edited = ports.stored.iter().find(|row| row.id == 7).unwrap();
        assert_eq!(edited.values.get("note"), Some(&json!("e1")));
    }

    #[tokio::test]
    async fn edit_with_self_relation_unresolvable_existing_row_fails_closed_stale() {
        let mut rel = relation();
        rel.target_menu_id = "menu-shift-record".to_owned();
        rel.target_collection = "ext_shift_records".to_owned();
        rel.target_key_field = "note".to_owned();
        let input = write_input(&["managers"]);
        let edit_input = MenuSubmissionEditInput {
            submission_id: 999,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "e9", "hours": 8}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let mut ports = store();
        ports.menus = vec![source_menu()];
        ports.stored = vec![
            StoredMenuSubmission {
                id: 7,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: BTreeMap::from([
                    ("note".to_owned(), json!("e1")),
                    ("hours".to_owned(), json!(8)),
                ]),
            },
            StoredMenuSubmission {
                id: 8,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: BTreeMap::from([
                    ("note".to_owned(), json!("e2")),
                    ("hours".to_owned(), json!(8)),
                    ("lead".to_owned(), json!("e1")),
                ]),
            },
        ];
        let err = edit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &edit_input,
            "editor-1",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_RELATION_STALE_AUTHORITY");
        assert_eq!(err.kind, FailureKind::Conflict);
        assert!(ports.edits.is_empty());
        assert_eq!(ports.stored[0].values.get("note"), Some(&json!("e1")));
    }

    #[tokio::test]
    async fn edit_with_self_relation_keeping_key_and_parent_beyond_first_page_succeeds() {
        let mut rel = relation();
        rel.target_menu_id = "menu-shift-record".to_owned();
        rel.target_collection = "ext_shift_records".to_owned();
        rel.target_key_field = "note".to_owned();
        let input = write_input(&["managers"]);
        let row = |id: i64, note: &str, lead: Option<&str>| {
            let mut values = BTreeMap::from([
                ("note".to_owned(), json!(note)),
                ("hours".to_owned(), json!(8)),
            ]);
            if let Some(lead) = lead {
                values.insert("lead".to_owned(), json!(lead));
            }
            StoredMenuSubmission {
                id,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values,
            }
        };
        let mut stored: Vec<StoredMenuSubmission> = (0..150)
            .map(|index| row(100 + index, &format!("filler-{index}"), None))
            .collect();
        stored.push(row(8, "root", None));
        stored.push(row(7, "alpha", Some("root")));
        let edit_input = MenuSubmissionEditInput {
            submission_id: 7,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "alpha", "hours": 9, "lead": "root"}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let mut ports = store();
        ports.menus = vec![source_menu()];
        ports.stored = stored;
        ports.limit_edit_lookup = true;
        edit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &edit_input,
            "editor-1",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(ports.edits.len(), 1);
        let edited = ports.stored.iter().find(|row| row.id == 7).unwrap();
        assert_eq!(edited.values.get("note"), Some(&json!("alpha")));
        assert_eq!(edited.values.get("hours"), Some(&json!(9)));
    }

    #[tokio::test]
    async fn edit_with_self_relation_rejects_rename_when_fresh_row_deleted_between_reads() {
        let mut rel = relation();
        rel.target_menu_id = "menu-shift-record".to_owned();
        rel.target_collection = "ext_shift_records".to_owned();
        rel.target_key_field = "note".to_owned();
        let input = write_input(&["managers"]);
        let edit_input = MenuSubmissionEditInput {
            submission_id: 7,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "e9", "hours": 8}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let mut ports = store();
        ports.menus = vec![source_menu()];
        ports.delete_fresh_self_row = true;
        ports.stored = vec![
            StoredMenuSubmission {
                id: 7,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: BTreeMap::from([
                    ("note".to_owned(), json!("e1")),
                    ("hours".to_owned(), json!(8)),
                ]),
            },
            StoredMenuSubmission {
                id: 8,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: BTreeMap::from([
                    ("note".to_owned(), json!("e2")),
                    ("hours".to_owned(), json!(8)),
                    ("lead".to_owned(), json!("e1")),
                ]),
            },
        ];
        let err = edit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &edit_input,
            "editor-1",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_RELATION_STALE_AUTHORITY");
        assert_eq!(err.kind, FailureKind::Conflict);
        assert!(ports.edits.is_empty());
        assert_eq!(ports.stored.len(), 1);
        assert_eq!(ports.stored[0].id, 8);
    }

    #[tokio::test]
    async fn existing_lookup_finds_row_beyond_first_page_through_fallback() {
        let row = |id: i64, note: &str| StoredMenuSubmission {
            id,
            version: 1,
            actor_id: "editor-1".to_owned(),
            branch_id: None,
            department_id: None,
            values: BTreeMap::from([
                ("note".to_owned(), json!(note)),
                ("hours".to_owned(), json!(8)),
            ]),
        };
        let mut stored: Vec<StoredMenuSubmission> = (0..150)
            .map(|index| row(100 + index, &format!("filler-{index}")))
            .collect();
        stored.push(row(7, "e1"));
        let mut ports = store();
        ports.stored = stored;
        ports.limit_edit_lookup = true;
        let input = write_input(&["managers"]);
        let edit_input = MenuSubmissionEditInput {
            submission_id: 7,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "e1", "hours": 8}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let existing = existing_for_edit(&mut ports, &source_menu(), &edit_input, "editor-1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(existing.values.get("note"), Some(&json!("e1")));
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
        managers.authorized_fields.insert("bonus".to_owned());
        let resolved = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target,
            &managers,
            &source_record(Some("crew-1")),
            &[linked.clone()],
        )
        .unwrap();
        assert_eq!(resolved.target_key, None);
        assert_eq!(resolved.target, None);
        let mut supervisors = read_input(&["managers", "supervisors"]);
        supervisors
            .approved_extension_fields
            .insert("crew.bonus".to_owned());
        supervisors.authorized_fields.insert("bonus".to_owned());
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
    fn read_traversal_withholds_target_fields_outside_caller_authorization() {
        let targets = vec![target_record("crew-1")];
        let mut code_only = read_input(&["managers"]);
        code_only.authorized_fields =
            BTreeSet::from(["lead".to_owned(), "code".to_owned()]);
        let resolved = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &code_only,
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap();
        assert_eq!(resolved.target_key, None);
        assert_eq!(resolved.target, None);
        let batch = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &code_only,
            &[source_record(Some("crew-1"))],
            &targets,
        )
        .unwrap();
        assert_eq!(batch[0].target_key, None);
        assert_eq!(batch[0].target, None);
        let mut key_unauthorized = read_input(&["managers"]);
        key_unauthorized.authorized_fields = BTreeSet::from(["display".to_owned()]);
        let existing = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &key_unauthorized,
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        let missing = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &key_unauthorized,
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(existing.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(existing.code, missing.code);
        assert_eq!(existing.kind, missing.kind);
    }

    #[test]
    fn read_expansion_denies_source_join_field_without_authorization() {
        let targets = vec![target_record("crew-1")];
        let mut source_unauthorized = read_input(&["managers"]);
        source_unauthorized.authorized_fields = BTreeSet::from([
            "code".to_owned(),
            "display".to_owned(),
            "level".to_owned(),
        ]);
        let existing = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &source_unauthorized,
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        let missing = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &source_unauthorized,
            &source_record(Some("missing")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(existing.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(existing.kind, FailureKind::Forbidden);
        assert_eq!(existing.code, missing.code);
        assert_eq!(existing.kind, missing.kind);
        let batch_existing = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &source_unauthorized,
            &[source_record(Some("crew-1"))],
            &targets,
        )
        .unwrap_err();
        let batch_missing = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &target_menu(),
            &source_unauthorized,
            &[source_record(Some("missing"))],
            &targets,
        )
        .unwrap_err();
        assert_eq!(batch_existing.code, existing.code);
        assert_eq!(batch_existing.kind, existing.kind);
        assert_eq!(batch_missing.code, existing.code);
        assert_eq!(batch_missing.kind, existing.kind);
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

    #[test]
    fn denied_actor_results_hide_archived_endpoints() {
        let mut archived = target_menu();
        archived.state = MenuDefinitionState::Disabled;
        let targets = vec![target_record("crew-1")];
        let denied_read = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &archived,
            &read_input(&["staff"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(denied_read.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(denied_read.kind, FailureKind::Forbidden);
        let denied_batch = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &archived,
            &read_input(&["staff"]),
            &[source_record(Some("crew-1"))],
            &targets,
        )
        .unwrap_err();
        assert_eq!(denied_batch.code, denied_read.code);
        let denied_write = check_relation_before_write(
            &relation(),
            &source_menu(),
            &archived,
            &write_input(&["staff"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(denied_write.code, denied_read.code);
        let denied_delete = plan_relation_delete_for_command(
            &relation(),
            &source_menu(),
            &archived,
            &delete_input(&["staff"], "editor-1"),
            &target_record("crew-1"),
            &[source_record(Some("crew-1"))],
        )
        .unwrap_err();
        assert_eq!(denied_delete.code, denied_read.code);
        let permitted = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &archived,
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(permitted.code, "WORKSPACE_RELATION_MENU_NOT_PUBLISHED");
        assert_eq!(permitted.kind, FailureKind::Conflict);
    }

    #[test]
    fn denied_actor_hides_mistyped_and_removed_relation_fields() {
        let targets = vec![target_record("crew-1")];
        let mut mistyped = target_menu();
        mistyped.fields[0].kind = MenuFieldKind::Number;
        let mut no_lead = source_menu();
        no_lead.fields.retain(|field| field.name != "lead");
        let mut no_code = target_menu();
        no_code.fields.retain(|field| field.name != "code");
        let denied = [
            check_relation_before_write(
                &relation(),
                &source_menu(),
                &mistyped,
                &write_input(&["staff"]),
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err(),
            check_relation_submission(
                &relation(),
                &source_menu(),
                &mistyped,
                &write_input(&["staff"]),
                &validated(Some("crew-1")),
                &targets,
            )
            .unwrap_err(),
            check_relation_set_before_write(
                &relation(),
                &source_menu(),
                &mistyped,
                &write_input(&["staff"]),
                &[source_record(Some("crew-1"))],
                &targets,
            )
            .unwrap_err(),
            resolve_relation_for_read(
                &relation(),
                &source_menu(),
                &mistyped,
                &read_input(&["staff"]),
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err(),
            resolve_relations_for_read(
                &relation(),
                &source_menu(),
                &mistyped,
                &read_input(&["staff"]),
                &[source_record(Some("crew-1"))],
                &targets,
            )
            .unwrap_err(),
            plan_relation_delete_for_command(
                &relation(),
                &source_menu(),
                &mistyped,
                &delete_input(&["staff"], "editor-1"),
                &target_record("crew-1"),
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err(),
            check_relation_before_write(
                &relation(),
                &no_lead,
                &target_menu(),
                &write_input(&["staff"]),
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err(),
            resolve_relation_for_read(
                &relation(),
                &source_menu(),
                &no_code,
                &read_input(&["staff"]),
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err(),
            resolve_relations_for_read(
                &relation(),
                &no_lead,
                &target_menu(),
                &read_input(&["staff"]),
                &[source_record(Some("crew-1"))],
                &targets,
            )
            .unwrap_err(),
            check_relation_set_before_write(
                &relation(),
                &source_menu(),
                &no_code,
                &write_input(&["staff"]),
                &[source_record(Some("crew-1"))],
                &targets,
            )
            .unwrap_err(),
            plan_relation_delete_for_command(
                &relation(),
                &no_lead,
                &target_menu(),
                &delete_input(&["staff"], "editor-1"),
                &target_record("crew-1"),
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err(),
            check_relation_submission(
                &relation(),
                &no_lead,
                &target_menu(),
                &write_input(&["staff"]),
                &validated(Some("crew-1")),
                &targets,
            )
            .unwrap_err(),
        ];
        assert!(
            denied
                .iter()
                .all(|err| err.code == "WORKSPACE_RELATION_FIELD_NOT_PERMITTED"
                    && err.kind == FailureKind::Forbidden)
        );
        let removed_fields = [
            check_relation_before_write(
                &relation(),
                &no_lead,
                &target_menu(),
                &write_input(&["managers"]),
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err(),
            check_relation_before_write(
                &relation(),
                &source_menu(),
                &no_code,
                &write_input(&["managers"]),
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err(),
            check_relation_submission(
                &relation(),
                &no_lead,
                &target_menu(),
                &write_input(&["managers"]),
                &validated(Some("crew-1")),
                &targets,
            )
            .unwrap_err(),
            check_relation_set_before_write(
                &relation(),
                &no_lead,
                &target_menu(),
                &write_input(&["managers"]),
                &[source_record(Some("crew-1"))],
                &targets,
            )
            .unwrap_err(),
            check_relation_set_before_write(
                &relation(),
                &source_menu(),
                &no_code,
                &write_input(&["managers"]),
                &[source_record(Some("crew-1"))],
                &targets,
            )
            .unwrap_err(),
            resolve_relation_for_read(
                &relation(),
                &no_lead,
                &target_menu(),
                &read_input(&["managers"]),
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err(),
            resolve_relation_for_read(
                &relation(),
                &source_menu(),
                &no_code,
                &read_input(&["managers"]),
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err(),
            resolve_relations_for_read(
                &relation(),
                &no_lead,
                &target_menu(),
                &read_input(&["managers"]),
                &[source_record(Some("crew-1"))],
                &targets,
            )
            .unwrap_err(),
            resolve_relations_for_read(
                &relation(),
                &source_menu(),
                &no_code,
                &read_input(&["managers"]),
                &[source_record(Some("crew-1"))],
                &targets,
            )
            .unwrap_err(),
            plan_relation_delete_for_command(
                &relation(),
                &no_lead,
                &target_menu(),
                &delete_input(&["managers"], "editor-1"),
                &target_record("crew-1"),
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err(),
            plan_relation_delete_for_command(
                &relation(),
                &source_menu(),
                &no_code,
                &delete_input(&["managers"], "editor-1"),
                &target_record("crew-1"),
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err(),
        ];
        assert!(
            removed_fields
                .iter()
                .all(|err| err.code == "WORKSPACE_RELATION_FIELD_NOT_PERMITTED"
                    && err.kind == FailureKind::Forbidden)
        );
        let permitted_write = check_relation_before_write(
            &relation(),
            &source_menu(),
            &mistyped,
            &write_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(permitted_write.code, "WORKSPACE_RELATION_TYPE_MISMATCH");
        assert_eq!(permitted_write.kind, FailureKind::InvalidInput);
        let permitted_read = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &mistyped,
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(permitted_read.code, "WORKSPACE_RELATION_TYPE_MISMATCH");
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

    #[test]
    fn visible_source_actor_gets_same_label_for_removed_and_denied_target_field() {
        let targets = vec![target_record("crew-1")];
        let mut denied_target = target_menu();
        denied_target.fields[0].read_audience = vec!["supervisors".to_owned()];
        let mut removed_target = target_menu();
        removed_target.fields.retain(|field| field.name != "code");
        let read_denied = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &denied_target,
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        let read_removed = resolve_relation_for_read(
            &relation(),
            &source_menu(),
            &removed_target,
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(read_removed.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(read_removed.code, read_denied.code);
        assert_eq!(read_removed.kind, read_denied.kind);
        let write_denied = check_relation_before_write(
            &relation(),
            &source_menu(),
            &denied_target,
            &write_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        let write_removed = check_relation_before_write(
            &relation(),
            &source_menu(),
            &removed_target,
            &write_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(write_removed.code, write_denied.code);
        assert_eq!(write_removed.kind, write_denied.kind);
        let batch_removed = resolve_relations_for_read(
            &relation(),
            &source_menu(),
            &removed_target,
            &read_input(&["managers"]),
            &[source_record(Some("crew-1"))],
            &targets,
        )
        .unwrap_err();
        assert_eq!(batch_removed.code, read_denied.code);
        assert_eq!(batch_removed.kind, read_denied.kind);
        let delete_denied = plan_relation_delete_for_command(
            &relation(),
            &source_menu(),
            &denied_target,
            &delete_input(&["managers"], "editor-1"),
            &target_record("crew-1"),
            &[source_record(Some("crew-1"))],
        )
        .unwrap_err();
        let delete_removed = plan_relation_delete_for_command(
            &relation(),
            &source_menu(),
            &removed_target,
            &delete_input(&["managers"], "editor-1"),
            &target_record("crew-1"),
            &[source_record(Some("crew-1"))],
        )
        .unwrap_err();
        assert_eq!(delete_removed.code, delete_denied.code);
        assert_eq!(delete_removed.kind, delete_denied.kind);
        let mut denied_source = source_menu();
        denied_source.fields[2].read_audience = vec!["supervisors".to_owned()];
        let mut removed_source = source_menu();
        removed_source.fields.retain(|field| field.name != "lead");
        let source_denied = resolve_relation_for_read(
            &relation(),
            &denied_source,
            &target_menu(),
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        let source_removed = resolve_relation_for_read(
            &relation(),
            &removed_source,
            &target_menu(),
            &read_input(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(source_removed.code, source_denied.code);
        assert_eq!(source_removed.kind, source_denied.kind);
    }

    #[tokio::test]
    async fn async_submit_rejects_missing_key_before_relation_reads_or_save() {
        let targets = vec![target_record("crew-1")];
        let input = write_input(&["managers"]);
        let mut ports = store();
        let err = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &submission_input(&input, "missing"),
            "editor-1",
            None,
            None,
            "",
            &targets,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "COMMAND_KEY_REQUIRED");
        assert_eq!(err.kind, FailureKind::InvalidInput);
        assert_eq!(ports.target_reads, 0);
        assert!(ports.saved.is_empty());
        let mut ports = store();
        let err = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &submission_input(&input, "crew-1"),
            "editor-1",
            None,
            None,
            "short",
            &targets,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "COMMAND_KEY_REQUIRED");
        assert_eq!(ports.target_reads, 0);
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn async_submit_rejects_cross_tenant_snapshot_without_saving() {
        let input = write_input(&["managers"]);
        let mut foreign = target_record("crew-1");
        foreign.company_id = "other".to_owned();
        let unlinked = MenuSubmissionInput {
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "hello", "hours": 8}),
        };
        let mut ports = store();
        let err = submit_menu_submission_with_relation(
            &mut ports,
            &relation(),
            &input,
            &unlinked,
            "editor-1",
            None,
            None,
            "relation-submit-foreign",
            &[foreign],
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_COLLECTION_SCOPE_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn edit_with_self_relation_rechecks_when_existing_row_had_no_target_key() {
        let mut menu = source_menu();
        menu.fields[0].required = false;
        let mut rel = relation();
        rel.target_menu_id = "menu-shift-record".to_owned();
        rel.target_collection = "ext_shift_records".to_owned();
        rel.target_key_field = "note".to_owned();
        let input = write_input(&["managers"]);
        let edit_input = MenuSubmissionEditInput {
            submission_id: 7,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "e2", "hours": 8}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let mut ports = store();
        ports.menus = vec![menu];
        ports.stored = vec![
            StoredMenuSubmission {
                id: 7,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: BTreeMap::from([("hours".to_owned(), json!(8))]),
            },
            StoredMenuSubmission {
                id: 8,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: BTreeMap::from([
                    ("note".to_owned(), json!("e2")),
                    ("hours".to_owned(), json!(8)),
                    ("lead".to_owned(), json!("e1")),
                ]),
            },
        ];
        let err = edit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &edit_input,
            "editor-1",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE");
        assert_eq!(err.kind, FailureKind::InvalidInput);
        assert!(ports.edits.is_empty());
        assert!(!ports.stored[0].values.contains_key("note"));
    }

    #[tokio::test]
    async fn edit_with_self_relation_one_to_one_allows_rename_keeping_parent() {
        let mut rel = relation();
        rel.target_menu_id = "menu-shift-record".to_owned();
        rel.target_collection = "ext_shift_records".to_owned();
        rel.target_key_field = "note".to_owned();
        rel.cardinality = RelationCardinality::OneToOne;
        let input = write_input(&["managers"]);
        let edit_input = |submission_id: i64| MenuSubmissionEditInput {
            submission_id,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "alpha2", "hours": 8, "lead": "root"}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let row = |id: i64, note: &str, lead: Option<&str>| {
            let mut values = BTreeMap::from([
                ("note".to_owned(), json!(note)),
                ("hours".to_owned(), json!(8)),
            ]);
            if let Some(lead) = lead {
                values.insert("lead".to_owned(), json!(lead));
            }
            StoredMenuSubmission {
                id,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values,
            }
        };
        let mut ports = store();
        ports.menus = vec![source_menu()];
        ports.stored = vec![row(7, "root", None), row(8, "alpha", Some("root"))];
        edit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &edit_input(8),
            "editor-1",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(ports.edits.len(), 1);
        assert_eq!(ports.stored[1].values.get("note"), Some(&json!("alpha2")));
        let mut ports = store();
        ports.menus = vec![source_menu()];
        ports.stored = vec![
            row(7, "root", None),
            row(8, "alpha", Some("root")),
            row(9, "beta", Some("root")),
        ];
        let err = edit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &edit_input(8),
            "editor-1",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_RELATION_CARDINALITY");
        assert!(ports.edits.is_empty());
    }

    #[tokio::test]
    async fn one_to_one_non_self_relation_rejects_duplicate_on_submit_and_edit() {
        let mut rel = relation();
        rel.cardinality = RelationCardinality::OneToOne;
        let input = write_input(&["managers"]);
        let crew_row = |code: &str| StoredMenuSubmission {
            id: 12,
            version: 1,
            actor_id: "editor-2".to_owned(),
            branch_id: None,
            department_id: None,
            values: target_record(code).values,
        };
        let mut ports = store();
        ports.targets_stored.push(crew_row("crew-2"));
        let err = submit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &submission_input(&input, "crew-1"),
            "editor-1",
            None,
            None,
            "relation-submit-one-to-one-dup",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_RELATION_CARDINALITY");
        assert!(ports.saved.is_empty());
        let mut ports = store();
        ports.targets_stored.push(crew_row("crew-2"));
        submit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &submission_input(&input, "crew-2"),
            "editor-1",
            None,
            None,
            "relation-submit-one-to-one-ok",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(ports.saved.len(), 1);
        let shift_row = |lead: &str| StoredMenuSubmission {
            id: 8,
            version: 1,
            actor_id: "editor-1".to_owned(),
            branch_id: None,
            department_id: None,
            values: BTreeMap::from([
                ("note".to_owned(), json!("hello")),
                ("hours".to_owned(), json!(8)),
                ("lead".to_owned(), json!(lead)),
            ]),
        };
        let edit_input = |lead: &str| MenuSubmissionEditInput {
            submission_id: 8,
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission: json!({"note": "hello", "hours": 9, "lead": lead}),
            write_all_records: false,
            branch_id: None,
            department_id: None,
        };
        let mut ports = store();
        ports.targets_stored.push(crew_row("crew-2"));
        ports.stored.push(shift_row("crew-2"));
        let err = edit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &edit_input("crew-1"),
            "editor-1",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_RELATION_CARDINALITY");
        assert!(ports.edits.is_empty());
        let mut ports = store();
        ports.targets_stored.push(crew_row("crew-2"));
        ports.stored.push(shift_row("crew-2"));
        edit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &edit_input("crew-2"),
            "editor-1",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(ports.edits.len(), 1);
    }

    #[tokio::test]
    async fn submit_with_self_relation_rejects_duplicate_target_key() {
        let mut rel = relation();
        rel.target_menu_id = "menu-shift-record".to_owned();
        rel.target_collection = "ext_shift_records".to_owned();
        rel.target_key_field = "note".to_owned();
        let input = write_input(&["managers"]);
        let row = |id: i64, note: &str, hours: i64, lead: Option<&str>| {
            let mut values = BTreeMap::from([
                ("note".to_owned(), json!(note)),
                ("hours".to_owned(), json!(hours)),
            ]);
            if let Some(lead) = lead {
                values.insert("lead".to_owned(), json!(lead));
            }
            StoredMenuSubmission {
                id,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values,
            }
        };
        let submit_input = |submission: Value| MenuSubmissionInput {
            menu_id: "menu-shift-record".to_owned(),
            company_id: input.company_id.clone(),
            expected_version: 1,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: true,
            submission,
        };
        let mut ports = store();
        ports.stored = vec![row(7, "root", 8, None), row(8, "alpha", 8, Some("root"))];
        submit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &submit_input(json!({"note": "beta", "hours": 8, "lead": "alpha"})),
            "editor-1",
            None,
            None,
            "relation-submit-self-ok",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(ports.saved.len(), 1);
        let mut ports = store();
        ports.stored = vec![row(7, "root", 8, None), row(8, "alpha", 8, Some("root"))];
        let duplicate = submit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &submit_input(json!({"note": "alpha", "hours": 9, "lead": "root"})),
            "editor-1",
            None,
            None,
            "relation-submit-self-dup",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(duplicate.code, "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE");
        assert!(ports.saved.is_empty());
        let mut ports = store();
        ports.stored = vec![row(7, "root", 8, None), row(8, "alpha", 8, Some("root"))];
        let unlinked = submit_menu_submission_with_relation(
            &mut ports,
            &rel,
            &input,
            &submit_input(json!({"note": "alpha", "hours": 9})),
            "editor-1",
            None,
            None,
            "relation-submit-self-dup-unlinked",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(unlinked.code, "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE");
        assert!(ports.saved.is_empty());
    }
}
