use crate::supplementary_menu::application_supplementary_menu::{
    MenuDraftRecord, MenuPublishGate, MenuPublishGateReason, MenuPublishOutcome,
    MenuSubmissionEditRecord, MenuSubmissionRecord, StoredMenuSubmission, SupplementaryMenuPorts,
};
use crate::workspace::application_workspace_collection::{
    CollectionMigrationInput, migrate_collection_jsons, require_collection_forward,
    require_collection_rollback, rollback_collection_jsons,
};
use crate::supplementary_menu::menu_impact::{MenuHumanDecision, MenuImpactAssessment};
use crate::supplementary_menu::domain_supplementary_menu::{
    MAX_APPROVED_FIELDS, MenuDefinition, MenuDefinitionState, MenuField, ValidatedMenuSubmission,
    identifier,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

pub type SupplementaryMenuError = PgTransactionError<BusinessError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CollectionDirection {
    Forward,
    Rollback,
}

const MIGRATION_BATCH: i64 = 200;

const SUBMISSION_PAGE: i64 = 100;
const SUBMISSION_MAX: usize = 1001;
const SUBMISSIONS_SQL: &str = "SELECT id,menu_version,actor_id,branch_id,department_id,values_json FROM public.erpx_menu_form_submissions WHERE company_id=$1 AND menu_id=$2 AND menu_version=$3 AND ($4::bigint IS NULL OR id>$4) AND ($6 OR actor_id=$7 OR ($8::text IS NOT NULL AND $9::text IS NOT NULL AND branch_id=$8 AND department_id=$9)) ORDER BY id LIMIT $5";

const PUBLISHED_LOCKED_SQL: &str = "SELECT definition_json FROM public.supplementary_menu_published WHERE company_id=$1 AND menu_id=$2 FOR UPDATE";
const PENDING_LOCKED_SQL: &str = "SELECT draft_version,actor_id,decision,definition_json,gate_json FROM public.supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2 FOR UPDATE";

pub struct PgSupplementaryMenu<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgSupplementaryMenu<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn require_transaction(
        connection: &mut PgConnection,
    ) -> Result<(), SupplementaryMenuError> {
        if !connection.is_in_transaction() {
            return Err(PersistenceError::new("SUPPLEMENTARY_MENU_TRANSACTION_REQUIRED").into());
        }
        Ok(())
    }

    fn lock_key(company_id: &str, menu_id: &str) -> String {
        format!("supplementary-menu:{company_id}:{menu_id}")
    }

    async fn lock(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<(), SupplementaryMenuError> {
        let key = Self::lock_key(company_id, menu_id);
        sqlx::query("SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    fn submission_pages(limit: usize) -> Vec<i64> {
        let mut pages = Vec::new();
        let mut remaining = limit;
        while remaining > 0 {
            let page = remaining.min(SUBMISSION_PAGE as usize) as i64;
            pages.push(page);
            remaining -= page as usize;
        }
        pages
    }

    async fn fetch_submissions(
        connection: &mut PgConnection,
        menu_id: &str,
        company_id: &str,
        version: i64,
        limit: usize,
        read_all_records: bool,
        actor_id: Option<&str>,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> Result<Vec<StoredMenuSubmission>, SupplementaryMenuError> {
        Self::require_transaction(connection).await?;
        let bounded = |value: &str, max: usize| {
            !value.trim().is_empty()
                && value.chars().count() <= max
                && !value.chars().any(char::is_control)
        };
        if !bounded(menu_id, 180)
            || !bounded(company_id, 180)
            || version < 1
            || !(1..=SUBMISSION_MAX).contains(&limit)
        {
            return Err(BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a bounded supplementary menu submission read.",
            )
            .into());
        }
        let mut submissions = Vec::with_capacity(limit);
        let mut after_id: Option<i64> = None;
        for page in Self::submission_pages(limit) {
            let rows = sqlx::query(SUBMISSIONS_SQL)
                .bind(company_id)
                .bind(menu_id)
                .bind(version)
                .bind(after_id)
                .bind(page)
                .bind(read_all_records)
                .bind(actor_id.unwrap_or(""))
                .bind(branch_id)
                .bind(department_id)
                .fetch_all(&mut *connection)
                .await?;
            let fetched = rows.len();
            for row in rows {
                let submission = Self::stored_submission(row)?;
                after_id = Some(submission.id);
                submissions.push(submission);
            }
            if (fetched as i64) < page {
                break;
            }
        }
        Ok(submissions)
    }

    fn stored_submission(
        row: sqlx::postgres::PgRow,
    ) -> Result<StoredMenuSubmission, SupplementaryMenuError> {
        let value: Value = row.try_get("values_json")?;
        let object = value.as_object().ok_or_else(|| {
            BusinessError::new(
                FailureKind::Unavailable,
                "SUPPLEMENTARY_MENU_STORED_INVALID",
                "The stored supplementary menu record is unavailable.",
            )
        })?;
        Ok(StoredMenuSubmission {
            id: row.try_get("id")?,
            version: row.try_get("menu_version")?,
            actor_id: row.try_get("actor_id")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            values: object
                .iter()
                .map(|(name, item)| (name.clone(), item.clone()))
                .collect(),
        })
    }

    async fn fetch_submission(
        connection: &mut PgConnection,
        menu_id: &str,
        company_id: &str,
        version: i64,
        submission_id: i64,
        write_all_records: bool,
        actor_id: Option<&str>,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> Result<Option<StoredMenuSubmission>, SupplementaryMenuError> {
        Self::require_transaction(connection).await?;
        let bounded = |value: &str, max: usize| {
            !value.trim().is_empty()
                && value.chars().count() <= max
                && !value.chars().any(char::is_control)
        };
        if !bounded(menu_id, 180) || !bounded(company_id, 180) || version < 1 || submission_id < 1 {
            return Err(BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a bounded supplementary menu submission read.",
            )
            .into());
        }
        let row = sqlx::query(
            "SELECT id,menu_version,actor_id,branch_id,department_id,values_json FROM public.erpx_menu_form_submissions WHERE company_id=$1 AND menu_id=$2 AND menu_version=$3 AND id=$4 AND ($5 OR actor_id=$6 OR ($7::text IS NOT NULL AND $8::text IS NOT NULL AND branch_id=$7 AND department_id=$8))",
        )
        .bind(company_id)
        .bind(menu_id)
        .bind(version)
        .bind(submission_id)
        .bind(write_all_records)
        .bind(actor_id.unwrap_or(""))
        .bind(branch_id)
        .bind(department_id)
        .fetch_optional(&mut *connection)
        .await?;
        match row {
            Some(row) => Ok(Some(Self::stored_submission(row)?)),
            None => Ok(None),
        }
    }

    async fn append_assessment(
        connection: &mut PgConnection,
        gate: &MenuPublishGate,
    ) -> Result<(), SupplementaryMenuError> {
        let gate_json = serde_json::to_value(gate).map_err(|_| {
            BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a valid supplementary menu publish record.",
            )
        })?;
        let reason_codes = gate
            .assessment
            .impact
            .reasons
            .iter()
            .map(|reason| reason.as_str())
            .collect::<Vec<_>>()
            .join(",");
        sqlx::query(
            "INSERT INTO public.supplementary_menu_assessments(company_id,menu_id,published_version,draft_version,impact_level,reason_codes,decision,actor_id,version_in_use,gate_json,created_at) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10::jsonb,floor(extract(epoch from clock_timestamp())*1000)::bigint)",
        )
        .bind(&gate.assessment.company_id)
        .bind(&gate.assessment.menu_id)
        .bind(gate.assessment.published_version)
        .bind(gate.assessment.draft_version)
        .bind(gate.assessment.impact.level.as_str())
        .bind(reason_codes)
        .bind(gate.decision.as_str())
        .bind(gate.actor_id.as_deref())
        .bind(gate.version_in_use)
        .bind(serde_json::to_string(&gate_json).map_err(|_| {
            BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a valid supplementary menu publish record.",
            )
        })?)
        .execute(&mut *connection)
        .await?;
        Ok(())
    }

    async fn require_serializable(
        connection: &mut PgConnection,
    ) -> Result<(), SupplementaryMenuError> {
        let level: String = sqlx::query_scalar("SHOW transaction_isolation")
            .fetch_one(&mut *connection)
            .await?;
        if level != "serializable" {
            return Err(PersistenceError::new("SUPPLEMENTARY_MENU_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    async fn checked_submission_jsons(
        connection: &mut PgConnection,
        submission: &ValidatedMenuSubmission,
    ) -> Result<(Value, Value), SupplementaryMenuError> {
        let Some(definition) =
            Self::fetch_published(connection, &submission.company_id, &submission.menu_id).await?
        else {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "MENU_SUBMISSION_NOT_FOUND",
                "No published supplementary menu exists for this menu.",
            )
            .into());
        };
        if definition.id != submission.menu_id
            || definition.company_id != submission.company_id
            || definition.state != MenuDefinitionState::Published
            || definition.version != submission.version
            || definition.storage.collection != submission.collection
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "MENU_SUBMISSION_VERSION_MISMATCH",
                "Submit only against the current published supplementary menu version.",
            )
            .into());
        }
        let fields: std::collections::BTreeMap<
            &str,
            &crate::supplementary_menu::domain_supplementary_menu::MenuField,
        > = definition
            .fields
            .iter()
            .map(|field| (field.name.as_str(), field))
            .collect();
        let mut expected_ext: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
        for (name, value) in &submission.values {
            let field = match fields.get(name.as_str()) {
                Some(field) => field,
                None => {
                    return Err(BusinessError::invalid(
                        "MENU_SUBMISSION_UNKNOWN_FIELD",
                        "The submission includes a field that is not in the published supplementary menu.",
                    )
                    .into())
                }
            };
            if value.kind() != field.kind {
                return Err(BusinessError::invalid(
                    "MENU_SUBMISSION_TYPE_MISMATCH",
                    "A submission value does not match the published field type.",
                )
                .into());
            }
            expected_ext.insert(field.extension_field.as_str());
        }
        let actual_ext: std::collections::BTreeSet<&str> = submission
            .extension_values
            .keys()
            .map(String::as_str)
            .collect();
        if actual_ext != expected_ext {
            return Err(BusinessError::invalid(
                "MENU_SUBMISSION_INVALID",
                "Provide supplementary menu extension values matching the submitted fields.",
            )
            .into());
        }
        for (name, value) in &submission.values {
            let field = fields[name.as_str()];
            match submission.extension_values.get(&field.extension_field) {
                Some(stored) if stored.as_json() == value.as_json() => {}
                _ => return Err(BusinessError::invalid(
                    "MENU_SUBMISSION_INVALID",
                    "Provide supplementary menu extension values matching the submitted fields.",
                )
                .into()),
            }
        }
        let values_json = Value::Object(
            submission
                .values
                .iter()
                .map(|(name, value)| (name.clone(), value.as_json()))
                .collect(),
        );
        let ext_json = Value::Object(
            submission
                .extension_values
                .iter()
                .map(|(name, value)| (name.clone(), value.as_json()))
                .collect(),
        );
        Ok((values_json, ext_json))
    }

    pub async fn submit_form(
        &mut self,
        submission: &ValidatedMenuSubmission,
        actor_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        idempotency_key: &str,
    ) -> Result<i64, SupplementaryMenuError> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::require_serializable(&mut *self.connection).await?;
        let bounded = |value: &str, max: usize| {
            !value.trim().is_empty()
                && value.chars().count() <= max
                && !value.chars().any(char::is_control)
        };
        if !bounded(actor_id, 180) || !bounded(idempotency_key, 200) {
            return Err(BusinessError::invalid(
                "MENU_SUBMISSION_INVALID",
                "Provide a bounded supplementary menu submission actor and idempotency key.",
            )
            .into());
        }
        Self::lock(
            &mut *self.connection,
            &submission.company_id,
            &submission.menu_id,
        )
        .await?;
        let incoming_values = Value::Object(
            submission
                .values
                .iter()
                .map(|(name, value)| (name.clone(), value.as_json()))
                .collect(),
        );
        let incoming_extension = Value::Object(
            submission
                .extension_values
                .iter()
                .map(|(name, value)| (name.clone(), value.as_json()))
                .collect(),
        );
        if let Some(row) = Self::fetch_idempotency_row(
            &mut *self.connection,
            &submission.company_id,
            &submission.menu_id,
            idempotency_key,
        )
        .await?
        {
            return Self::replay_id(
                &row,
                submission,
                actor_id,
                branch_id,
                department_id,
                &incoming_values,
                &incoming_extension,
            )?
            .ok_or_else(|| Self::idempotency_conflict());
        }
        let (values_json, ext_json) =
            Self::checked_submission_jsons(&mut *self.connection, submission).await?;
        let invalid = || {
            BusinessError::invalid(
                "MENU_SUBMISSION_INVALID",
                "Provide a valid supplementary menu submission.",
            )
        };
        let values_text = serde_json::to_string(&values_json).map_err(|_| invalid())?;
        let ext_text = serde_json::to_string(&ext_json).map_err(|_| invalid())?;
        let inserted: Option<i64> = sqlx::query_scalar(
            "INSERT INTO public.erpx_menu_form_submissions(company_id,menu_id,menu_version,idempotency_key,actor_id,branch_id,department_id,collection,values_json,extension_values_json,preserved_json,created_at) VALUES ($1,$2,$3,$4,$5,$9,$10,$6,$7::jsonb,$8::jsonb,'{}'::jsonb,floor(extract(epoch from clock_timestamp())*1000)::bigint) ON CONFLICT(company_id,menu_id,idempotency_key) DO NOTHING RETURNING id",
        )
        .bind(&submission.company_id)
        .bind(&submission.menu_id)
        .bind(submission.version)
        .bind(idempotency_key)
        .bind(actor_id)
        .bind(&submission.collection)
        .bind(values_text)
        .bind(ext_text)
        .bind(branch_id)
        .bind(department_id)
        .fetch_optional(&mut *self.connection)
        .await?;
        if let Some(id) = inserted {
            return Ok(id);
        }
        let Some(row) = Self::fetch_idempotency_row(
            &mut *self.connection,
            &submission.company_id,
            &submission.menu_id,
            idempotency_key,
        )
        .await?
        else {
            return Err(Self::idempotency_conflict());
        };
        Self::replay_id(
            &row,
            submission,
            actor_id,
            branch_id,
            department_id,
            &values_json,
            &ext_json,
        )?
        .ok_or_else(|| Self::idempotency_conflict())
    }

    pub async fn update_form(
        &mut self,
        record: &MenuSubmissionEditRecord,
    ) -> Result<(), SupplementaryMenuError> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::require_serializable(&mut *self.connection).await?;
        let bounded = |value: &str, max: usize| {
            !value.trim().is_empty()
                && value.chars().count() <= max
                && !value.chars().any(char::is_control)
        };
        if !bounded(&record.editor_id, 180) || record.submission_id < 1 {
            return Err(BusinessError::invalid(
                "MENU_SUBMISSION_INVALID",
                "Provide a bounded supplementary menu submission edit.",
            )
            .into());
        }
        let submission = &record.submission;
        Self::lock(
            &mut *self.connection,
            &submission.company_id,
            &submission.menu_id,
        )
        .await?;
        let (values_json, ext_json) =
            Self::checked_submission_jsons(&mut *self.connection, submission).await?;
        let invalid = || {
            BusinessError::invalid(
                "MENU_SUBMISSION_INVALID",
                "Provide a valid supplementary menu submission.",
            )
        };
        let values_text = serde_json::to_string(&values_json).map_err(|_| invalid())?;
        let ext_text = serde_json::to_string(&ext_json).map_err(|_| invalid())?;
        let preserved_row: Option<Value> = sqlx::query_scalar(
            "SELECT COALESCE(preserved_json,'{}'::jsonb) FROM public.erpx_menu_form_submissions WHERE company_id=$1 AND menu_id=$2 AND menu_version=$3 AND id=$4 AND ($5 OR actor_id=$6) AND ($5 OR actor_id=$6 OR ($7::text IS NOT NULL AND $8::text IS NOT NULL AND branch_id=$7 AND department_id=$8))",
        )
        .bind(&submission.company_id)
        .bind(&submission.menu_id)
        .bind(submission.version)
        .bind(record.submission_id)
        .bind(record.write_all_records)
        .bind(&record.editor_id)
        .bind(record.branch_id.as_deref())
        .bind(record.department_id.as_deref())
        .fetch_optional(&mut *self.connection)
        .await?;
        if let Some(preserved) = preserved_row {
            Self::require_preserved_disjoint(&preserved, &values_json)?;
        }
        let updated: Option<i64> = sqlx::query_scalar(
            "UPDATE public.erpx_menu_form_submissions SET values_json=$7::jsonb,extension_values_json=$8::jsonb WHERE company_id=$1 AND menu_id=$2 AND menu_version=$3 AND id=$4 AND ($5 OR actor_id=$6) AND ($5 OR actor_id=$6 OR ($9::text IS NOT NULL AND $10::text IS NOT NULL AND branch_id=$9 AND department_id=$10)) RETURNING id",
        )
        .bind(&submission.company_id)
        .bind(&submission.menu_id)
        .bind(submission.version)
        .bind(record.submission_id)
        .bind(record.write_all_records)
        .bind(&record.editor_id)
        .bind(values_text)
        .bind(ext_text)
        .bind(record.branch_id.as_deref())
        .bind(record.department_id.as_deref())
        .fetch_optional(&mut *self.connection)
        .await?;
        if updated.is_none() {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "MENU_SUBMISSION_NOT_FOUND",
                "No editable supplementary menu submission exists for this menu.",
            )
            .into());
        }
        Ok(())
    }

    fn stored_unavailable() -> SupplementaryMenuError {
        BusinessError::new(
            FailureKind::Unavailable,
            "SUPPLEMENTARY_MENU_STORED_INVALID",
            "The stored supplementary menu record is unavailable.",
        )
        .into()
    }

    fn collection_input(
        company_id: &str,
        stored: &MenuDefinition,
        target: &MenuDefinition,
    ) -> Result<CollectionMigrationInput, SupplementaryMenuError> {
        let mut approved_extension_fields: BTreeSet<String> = BTreeSet::new();
        for field in stored.fields.iter().chain(target.fields.iter()) {
            approved_extension_fields.insert(field.extension_field.clone());
        }
        if approved_extension_fields.len() > MAX_APPROVED_FIELDS {
            return Err(BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a valid supplementary menu definition.",
            )
            .into());
        }
        Ok(CollectionMigrationInput {
            company_id: company_id.to_owned(),
            approved_extension_fields,
        })
    }

    fn collection_direction(stored_version: i64, target_version: i64) -> CollectionDirection {
        if target_version < stored_version {
            CollectionDirection::Rollback
        } else {
            CollectionDirection::Forward
        }
    }

    fn extension_json(
        target: &MenuDefinition,
        values: &Value,
    ) -> Result<Value, SupplementaryMenuError> {
        let Some(values) = values.as_object() else {
            return Err(Self::stored_unavailable());
        };
        let by_name: BTreeMap<&str, &MenuField> = target
            .fields
            .iter()
            .map(|field| (field.name.as_str(), field))
            .collect();
        let mut extension: BTreeMap<String, Value> = BTreeMap::new();
        for (name, value) in values {
            let Some(field) = by_name.get(name.as_str()).copied() else {
                return Err(Self::stored_unavailable());
            };
            match extension.get(&field.extension_field) {
                Some(existing) if existing == value => {}
                Some(_) => return Err(Self::stored_unavailable()),
                None => {
                    extension.insert(field.extension_field.clone(), value.clone());
                }
            }
        }
        Ok(Value::Object(extension.into_iter().collect()))
    }

    fn preserved_binding(value: &Value) -> Option<(&str, &Value)> {
        let object = value.as_object()?;
        if object.len() != 2 {
            return None;
        }
        Some((
            object.get("extension_field")?.as_str()?,
            object.get("value")?,
        ))
    }

    fn require_preserved_disjoint(
        preserved: &Value,
        values: &Value,
    ) -> Result<(), SupplementaryMenuError> {
        let (Some(preserved), Some(values)) = (preserved.as_object(), values.as_object()) else {
            return Err(BusinessError::invalid(
                "WORKSPACE_COLLECTION_INVALID",
                "Provide a supplementary collection value object.",
            )
            .into());
        };
        for (name, value) in preserved {
            if !identifier(name) {
                return Err(BusinessError::invalid(
                    "WORKSPACE_COLLECTION_INVALID",
                    "Provide snake_case supplementary collection preserved field names.",
                )
                .into());
            }
            if matches!(
                name.as_str(),
                "id" | "company_id" | "menu_id" | "collection" | "version"
            ) {
                return Err(BusinessError::invalid(
                    "WORKSPACE_COLLECTION_INVALID",
                    "Provide supplementary collection preserved values without reserved identity names.",
                )
                .into());
            }
            if value.is_null() {
                return Err(BusinessError::invalid(
                    "WORKSPACE_COLLECTION_INVALID",
                    "Provide supplementary collection preserved values without nulls.",
                )
                .into());
            }
            if value
                .as_object()
                .is_some_and(|object| object.contains_key("extension_field"))
                && !Self::preserved_binding(value).is_some_and(|(extension, inner)| {
                    !extension.trim().is_empty()
                        && extension.chars().count() <= 180
                        && !extension.chars().any(char::is_control)
                        && !inner.is_null()
                })
            {
                return Err(BusinessError::invalid(
                    "WORKSPACE_COLLECTION_INVALID",
                    "Provide valid supplementary collection preserved values.",
                )
                .into());
            }
            if values.contains_key(name) {
                return Err(BusinessError::invalid(
                    "WORKSPACE_COLLECTION_PRESERVED_COLLISION",
                    "A preserved supplementary collection value collides with an edited supplementary menu field.",
                )
                .into());
            }
        }
        Ok(())
    }

    fn idempotency_conflict() -> SupplementaryMenuError {
        BusinessError::new(
            FailureKind::Conflict,
            "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT",
            "This submission was already recorded with different content.",
        )
        .into()
    }

    async fn fetch_idempotency_row(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
        idempotency_key: &str,
    ) -> Result<Option<sqlx::postgres::PgRow>, SupplementaryMenuError> {
        let row = sqlx::query(
            "SELECT id,menu_version,actor_id,branch_id,department_id,collection,values_json,extension_values_json,COALESCE(preserved_json,'{}'::jsonb) AS preserved_json FROM public.erpx_menu_form_submissions WHERE company_id=$1 AND menu_id=$2 AND idempotency_key=$3",
        )
        .bind(company_id)
        .bind(menu_id)
        .bind(idempotency_key)
        .fetch_optional(&mut *connection)
        .await?;
        Ok(row)
    }

    fn submission_replay_matches(
        stored_version: i64,
        stored_values: &Value,
        stored_extension: &Value,
        stored_preserved: &Value,
        submission_version: i64,
        incoming_values: &Value,
        incoming_extension: &Value,
    ) -> bool {
        let (Some(stored), Some(stored_ext), Some(incoming), Some(incoming_ext)) = (
            stored_values.as_object(),
            stored_extension.as_object(),
            incoming_values.as_object(),
            incoming_extension.as_object(),
        ) else {
            return false;
        };
        if !Self::require_preserved_disjoint(stored_preserved, stored_values).is_ok() {
            return false;
        }
        let Some(preserved) = stored_preserved.as_object() else {
            return false;
        };
        if stored_version == submission_version {
            return stored == incoming && stored_ext == incoming_ext;
        }
        if incoming.is_empty() {
            return false;
        }
        for (name, value) in incoming {
            if stored.get(name) != Some(value)
                && !preserved.get(name).is_some_and(|entry| {
                    Self::preserved_binding(entry).map_or(entry, |(_, inner)| inner) == value
                })
            {
                return false;
            }
        }
        for (name, value) in incoming_ext {
            if let Some(stored) = stored_ext.get(name) {
                if stored != value {
                    return false;
                }
            }
        }
        true
    }

    fn replay_id(
        row: &sqlx::postgres::PgRow,
        submission: &ValidatedMenuSubmission,
        actor_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        incoming_values: &Value,
        incoming_extension: &Value,
    ) -> Result<Option<i64>, SupplementaryMenuError> {
        let scope = row.try_get::<String, _>("actor_id")? == actor_id
            && row.try_get::<Option<String>, _>("branch_id")?.as_deref() == branch_id
            && row.try_get::<Option<String>, _>("department_id")?.as_deref() == department_id
            && row.try_get::<String, _>("collection")? == submission.collection;
        if !scope {
            return Ok(None);
        }
        let stored_version: i64 = row.try_get("menu_version")?;
        let stored_values: Value = row.try_get("values_json")?;
        let stored_extension: Value = row.try_get("extension_values_json")?;
        let stored_preserved: Value = row.try_get("preserved_json")?;
        if !Self::submission_replay_matches(
            stored_version,
            &stored_values,
            &stored_extension,
            &stored_preserved,
            submission.version,
            incoming_values,
            incoming_extension,
        ) {
            return Ok(None);
        }
        Ok(Some(row.try_get("id")?))
    }

    async fn fetch_published(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<Option<MenuDefinition>, SupplementaryMenuError> {
        let row = sqlx::query(PUBLISHED_LOCKED_SQL)
        .bind(company_id)
        .bind(menu_id)
        .fetch_optional(&mut *connection)
        .await?;
        match row {
            Some(row) => Ok(Some(Self::stored(row.try_get("definition_json")?)?)),
            None => Ok(None),
        }
    }

    fn projection_definition(
        definition: MenuDefinition,
        company_id: &str,
        menu_id: &str,
    ) -> Option<MenuDefinition> {
        (definition.id == menu_id
            && definition.company_id == company_id
            && definition.state == MenuDefinitionState::Published
            && definition.version >= 1)
            .then_some(definition)
    }

    pub async fn published_for_projection(
        &mut self,
        company_id: &str,
        menu_id: &str,
        actor_id: &str,
    ) -> Result<Option<MenuDefinition>, SupplementaryMenuError> {
        Self::require_transaction(&mut *self.connection).await?;
        let bounded = |value: &str, max: usize| {
            !value.trim().is_empty()
                && value.chars().count() <= max
                && !value.chars().any(char::is_control)
        };
        if !bounded(company_id, 180) || !bounded(menu_id, 180) || !bounded(actor_id, 180) {
            return Err(BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a bounded supplementary menu projection read.",
            )
            .into());
        }
        Self::lock(&mut *self.connection, company_id, menu_id).await?;
        let definition =
            Self::fetch_published(&mut *self.connection, company_id, menu_id).await?;
        Ok(definition
            .and_then(|definition| Self::projection_definition(definition, company_id, menu_id)))
    }

    async fn fetch_pending(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, SupplementaryMenuError> {
        let row = sqlx::query(PENDING_LOCKED_SQL)
        .bind(company_id)
        .bind(menu_id)
        .fetch_optional(&mut *connection)
        .await?;
        match row {
            Some(row) => {
                let definition: MenuDefinition = Self::stored(row.try_get("definition_json")?)?;
                let gate: MenuPublishGate = Self::stored(row.try_get("gate_json")?)?;
                let draft_version: i64 = row.try_get("draft_version")?;
                let actor_id: Option<String> = row.try_get("actor_id")?;
                let decision: String = row.try_get("decision")?;
                if definition.company_id != company_id
                    || definition.id != menu_id
                    || draft_version != definition.version
                    || actor_id != gate.actor_id
                    || decision != gate.decision.as_str()
                    || !Self::pending_binding_valid(&definition, &gate)
                {
                    return Err(Self::stored_unavailable());
                }
                Ok(Some((definition, gate)))
            }
            None => Ok(None),
        }
    }

    fn require_publish_approval(
        definition: &MenuDefinition,
        gate: &MenuPublishGate,
        persisted_version: i64,
        pending: Option<&(MenuDefinition, MenuPublishGate)>,
    ) -> Result<(), SupplementaryMenuError> {
        let stale = || Self::approval_stale();
        let actor_valid = gate.actor_id.as_deref().is_some_and(|actor| {
            !actor.trim().is_empty()
                && actor.chars().count() <= 180
                && !actor.chars().any(char::is_control)
        });
        let assessment = &gate.assessment;
        let base_valid = gate.outcome == MenuPublishOutcome::Allowed
            && gate.reason == MenuPublishGateReason::ApprovedToPublish
            && gate.decision == MenuHumanDecision::PublishApproved
            && gate.has_publish_permission
            && actor_valid
            && definition.version >= 1
            && assessment.company_id == definition.company_id
            && assessment.menu_id == definition.id
            && assessment.draft_version == definition.version
            && assessment.published_version == persisted_version
            && gate.version_in_use == persisted_version;
        if !base_valid {
            return Err(stale().into());
        }
        if let Some((stored, stored_gate)) = pending {
            let stored_assessment = &stored_gate.assessment;
            let mut candidate = definition.clone();
            candidate.state = stored.state;
            candidate.materialize_audiences();
            let mut expected = stored.clone();
            expected.materialize_audiences();
            let stored_hash = stored.content_hash();
            let stored_approval_valid = stored_gate.decision
                != MenuHumanDecision::PublishDenied
                && (stored_gate.decision != MenuHumanDecision::PublishApproved
                    || (((stored_gate.outcome == MenuPublishOutcome::Allowed
                        && stored_gate.reason == MenuPublishGateReason::ApprovedToPublish)
                        || (stored_gate.outcome == MenuPublishOutcome::RequiresReview
                            && stored_gate.reason == MenuPublishGateReason::UnknownImpact))
                        && stored_gate.has_publish_permission
                        && stored_gate.actor_id == gate.actor_id));
            let pending_valid = stored_approval_valid
                && stored.company_id == definition.company_id
                && stored.id == definition.id
                && stored_gate.version_in_use == persisted_version
                && candidate == expected
                && stored_assessment.company_id == assessment.company_id
                && stored_assessment.menu_id == assessment.menu_id
                && stored_assessment.draft_version == assessment.draft_version
                && stored_assessment.published_version == assessment.published_version
                && stored_assessment.impact == assessment.impact
                && stored_assessment.routes == assessment.routes
                && stored_assessment.requires_reapproval == assessment.requires_reapproval
                && (stored_assessment.content_hash.is_empty()
                    || stored_assessment.content_hash == stored_hash)
                && (assessment.content_hash.is_empty()
                    || assessment.content_hash == stored_hash);
            if !pending_valid {
                return Err(stale().into());
            }
        }
        Ok(())
    }

    fn same_schema(left: &MenuDefinition, right: &MenuDefinition) -> bool {
        let mut left = left.clone();
        let mut right = right.clone();
        right.state = left.state;
        left.materialize_audiences();
        right.materialize_audiences();
        left == right
    }

    fn edit_invalidates_approval(
        pending: Option<&(MenuDefinition, MenuPublishGate)>,
        edited: &MenuDefinition,
    ) -> bool {
        pending.is_some_and(|(stored, gate)| {
            gate.decision == MenuHumanDecision::PublishApproved
                && !Self::same_schema(stored, edited)
        })
    }

    fn same_assessment(left: &MenuImpactAssessment, right: &MenuImpactAssessment) -> bool {
        left.menu_id == right.menu_id
            && left.company_id == right.company_id
            && left.published_version == right.published_version
            && left.draft_version == right.draft_version
            && left.impact == right.impact
            && left.routes == right.routes
            && left.requires_reapproval == right.requires_reapproval
            && (left.content_hash.is_empty()
                || right.content_hash.is_empty()
                || left.content_hash == right.content_hash)
    }

    fn pending_binding_valid(definition: &MenuDefinition, gate: &MenuPublishGate) -> bool {
        let assessment = &gate.assessment;
        if definition.version < 1
            || assessment.company_id != definition.company_id
            || assessment.menu_id != definition.id
            || assessment.draft_version != definition.version
            || gate.version_in_use < 0
            || gate.version_in_use != assessment.published_version
            || !(assessment.content_hash.is_empty()
                || assessment.content_hash == definition.content_hash())
        {
            return false;
        }
        if assessment.published_version == 0 {
            let initial = MenuImpactAssessment::initial(definition);
            if assessment.impact != initial.impact
                || assessment.routes != initial.routes
                || assessment.requires_reapproval != initial.requires_reapproval
            {
                return false;
            }
        }
        true
    }

    fn preserved_pending_gate(
        existing: Option<&(MenuDefinition, MenuPublishGate)>,
        draft: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> MenuPublishGate {
        let mut stored_gate = gate.clone();
        let Some((existing_definition, existing_gate)) = existing else {
            return stored_gate;
        };
        let Some(author) = existing_gate
            .actor_id
            .as_deref()
            .filter(|actor| !actor.trim().is_empty())
        else {
            return stored_gate;
        };
        if Self::same_schema(existing_definition, draft)
            && Self::same_assessment(&existing_gate.assessment, &gate.assessment)
        {
            stored_gate.actor_id = Some(author.to_owned());
        }
        stored_gate
    }

    fn approval_stale() -> BusinessError {
        BusinessError::new(
            FailureKind::Conflict,
            "MENU_PUBLISH_APPROVAL_STALE",
            "Publish only the exact supplementary menu definition under an approved, current gate.",
        )
    }

    fn require_published_written(written: Option<i64>) -> Result<(), SupplementaryMenuError> {
        match written {
            Some(_) => Ok(()),
            None => Err(Self::approval_stale().into()),
        }
    }

    fn require_pending_deleted(
        deleted: u64,
        had_pending: bool,
    ) -> Result<(), SupplementaryMenuError> {
        if !had_pending || deleted == 1 {
            Ok(())
        } else {
            Err(Self::approval_stale().into())
        }
    }

    async fn migrate_collection_rows(
        connection: &mut PgConnection,
        stored: &MenuDefinition,
        target: &MenuDefinition,
        input: &CollectionMigrationInput,
        direction: CollectionDirection,
    ) -> Result<(), SupplementaryMenuError> {
        let mut last_id: i64 = 0;
        loop {
            let rows = sqlx::query(
                "SELECT id,values_json,extension_values_json,COALESCE(preserved_json,'{}'::jsonb) AS preserved_json FROM public.erpx_menu_form_submissions WHERE company_id=$1 AND menu_id=$2 AND menu_version=$3 AND id>$4 ORDER BY id LIMIT $5",
            )
            .bind(&stored.company_id)
            .bind(&stored.id)
            .bind(stored.version)
            .bind(last_id)
            .bind(MIGRATION_BATCH)
            .fetch_all(&mut *connection)
            .await?;
            let page_len = rows.len();
            for row in rows {
                let id: i64 = row.try_get("id")?;
                last_id = id;
                let values: Value = row.try_get("values_json")?;
                let preserved: Value = row.try_get("preserved_json")?;
                let (next_values, next_preserved) = match direction {
                    CollectionDirection::Forward => {
                        migrate_collection_jsons(stored, target, input, &values, Some(&preserved))?
                    }
                    CollectionDirection::Rollback => {
                        rollback_collection_jsons(stored, target, input, &values, Some(&preserved))?
                    }
                };
                let next_extension = Self::extension_json(target, &next_values)?;
                let stored_extension: Value = row.try_get("extension_values_json")?;
                if target.version == stored.version
                    && next_values == values
                    && next_preserved == preserved
                    && next_extension == stored_extension
                {
                    continue;
                }
                let values_text =
                    serde_json::to_string(&next_values).map_err(|_| Self::stored_unavailable())?;
                let extension_text = serde_json::to_string(&next_extension)
                    .map_err(|_| Self::stored_unavailable())?;
                let preserved_text = serde_json::to_string(&next_preserved)
                    .map_err(|_| Self::stored_unavailable())?;
                let updated: Option<i64> = sqlx::query_scalar(
                    "UPDATE public.erpx_menu_form_submissions SET menu_version=$4,values_json=$5::jsonb,extension_values_json=$6::jsonb,preserved_json=$7::jsonb WHERE company_id=$1 AND menu_id=$2 AND menu_version=$3 AND id=$8 RETURNING id",
                )
                .bind(&target.company_id)
                .bind(&target.id)
                .bind(stored.version)
                .bind(target.version)
                .bind(values_text)
                .bind(extension_text)
                .bind(preserved_text)
                .bind(id)
                .fetch_optional(&mut *connection)
                .await?;
                if updated.is_none() {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "WORKSPACE_COLLECTION_VERSION_MISMATCH",
                        "Use the exact supplementary menu version a supplementary collection record was stored against.",
                    )
                    .into());
                }
            }
            if (page_len as i64) < MIGRATION_BATCH {
                break;
            }
        }
        Ok(())
    }

    fn stored<T>(value: Value) -> Result<T, SupplementaryMenuError>
    where
        T: serde::de::DeserializeOwned,
    {
        serde_json::from_value(value).map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "SUPPLEMENTARY_MENU_STORED_INVALID",
                "The stored supplementary menu record is unavailable.",
            )
            .into()
        })
    }
}

impl SupplementaryMenuPorts for PgSupplementaryMenu<'_> {
    type Error = SupplementaryMenuError;

    async fn published(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<MenuDefinition>, Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::lock(&mut *self.connection, company_id, menu_id).await?;
        Self::fetch_published(&mut *self.connection, company_id, menu_id).await
    }

    async fn list_published(
        &mut self,
        company_id: &str,
        after_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MenuDefinition>, Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        let bounded = |value: &str, max: usize| {
            !value.trim().is_empty()
                && value.chars().count() <= max
                && !value.chars().any(char::is_control)
        };
        if !bounded(company_id, 180)
            || !(1..=100).contains(&limit)
            || after_id.is_some_and(|id| !bounded(id, 180))
        {
            return Err(BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a bounded supplementary menu list request.",
            )
            .into());
        }
        let rows = sqlx::query(
            "SELECT definition_json FROM public.supplementary_menu_published WHERE company_id=$1 AND state='published' AND definition_json->>'state'='published' AND ($2::text IS NULL OR menu_id > $2) ORDER BY menu_id LIMIT $3",
        )
        .bind(company_id)
        .bind(after_id)
        .bind(limit as i64)
        .fetch_all(&mut *self.connection)
        .await?;
        let mut definitions = Vec::with_capacity(rows.len());
        for row in rows {
            definitions.push(Self::stored(row.try_get("definition_json")?)?);
        }
        Ok(definitions)
    }

    async fn pending_review(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::lock(&mut *self.connection, company_id, menu_id).await?;
        Self::fetch_pending(&mut *self.connection, company_id, menu_id).await
    }

    async fn save_pending_review(
        &mut self,
        draft: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> Result<(), Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::lock(&mut *self.connection, &draft.company_id, &draft.id).await?;
        let existing = Self::fetch_pending(
            &mut *self.connection,
            &draft.company_id,
            &draft.id,
        )
        .await?;
        if Self::edit_invalidates_approval(existing.as_ref(), draft)
            && existing
                .as_ref()
                .is_some_and(|(_, stored_gate)| stored_gate == gate)
        {
            sqlx::query(
                "DELETE FROM public.supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2",
            )
            .bind(&draft.company_id)
            .bind(&draft.id)
            .execute(&mut *self.connection)
            .await?;
            Self::append_assessment(&mut *self.connection, gate).await?;
            return Ok(());
        }
        if !Self::pending_binding_valid(draft, gate) {
            return Err(BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a valid supplementary menu publish record.",
            )
            .into());
        }
        let stored_gate = Self::preserved_pending_gate(existing.as_ref(), draft, gate);
        let definition_json = serde_json::to_string(draft).map_err(|_| {
            BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a valid supplementary menu definition.",
            )
        })?;
        let gate_json = serde_json::to_string(&stored_gate).map_err(|_| {
            BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a valid supplementary menu publish record.",
            )
        })?;
        let expected_actor = existing
            .as_ref()
            .and_then(|(_, existing_gate)| existing_gate.actor_id.as_deref());
        let written = sqlx::query(
            "INSERT INTO public.supplementary_menu_pending_review(company_id,menu_id,draft_version,definition_json,gate_json,actor_id,decision,created_at,updated_at) \
             VALUES ($1,$2,$3,$4::jsonb,$5::jsonb,$6,$7,floor(extract(epoch from clock_timestamp())*1000)::bigint,floor(extract(epoch from clock_timestamp())*1000)::bigint) \
             ON CONFLICT(company_id,menu_id) DO UPDATE SET draft_version=EXCLUDED.draft_version,definition_json=EXCLUDED.definition_json,gate_json=EXCLUDED.gate_json,actor_id=EXCLUDED.actor_id,decision=EXCLUDED.decision,updated_at=EXCLUDED.updated_at \
             WHERE supplementary_menu_pending_review.actor_id IS NOT DISTINCT FROM $8::text",
        )
        .bind(&draft.company_id)
        .bind(&draft.id)
        .bind(draft.version)
        .bind(definition_json)
        .bind(gate_json)
        .bind(stored_gate.actor_id.as_deref())
        .bind(stored_gate.decision.as_str())
        .bind(expected_actor)
        .execute(&mut *self.connection)
        .await?
        .rows_affected();
        if written != 1 {
            return Err(Self::approval_stale().into());
        }
        Self::append_assessment(&mut *self.connection, gate).await?;
        Ok(())
    }

    async fn save_published(
        &mut self,
        definition: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> Result<(), Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::lock(
            &mut *self.connection,
            &definition.company_id,
            &definition.id,
        )
        .await?;
        let pending = Self::fetch_pending(
            &mut *self.connection,
            &definition.company_id,
            &definition.id,
        )
        .await?;
        let stored_published = Self::fetch_published(
            &mut *self.connection,
            &definition.company_id,
            &definition.id,
        )
        .await?;
        let expected_version = stored_published
            .as_ref()
            .map_or(0, |stored| stored.version);
        Self::require_publish_approval(
            definition,
            gate,
            expected_version,
            pending.as_ref(),
        )?;
        if let Some(stored) = stored_published {
            let input = Self::collection_input(&definition.company_id, &stored, definition)?;
            let direction = Self::collection_direction(stored.version, definition.version);
            match direction {
                CollectionDirection::Forward => {
                    require_collection_forward(&stored, definition, &input)?;
                }
                CollectionDirection::Rollback => {
                    require_collection_rollback(&stored, definition, &input)?;
                }
            }
            Self::migrate_collection_rows(
                &mut *self.connection,
                &stored,
                definition,
                &input,
                direction,
            )
            .await?;
        }
        let definition_json = serde_json::to_string(definition).map_err(|_| {
            BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a valid supplementary menu definition.",
            )
        })?;
        let written: Option<i64> = sqlx::query_scalar(
            "INSERT INTO public.supplementary_menu_published(company_id,menu_id,version,state,definition_json,created_at,updated_at) \
             VALUES ($1,$2,$3,'published',$4::jsonb,floor(extract(epoch from clock_timestamp())*1000)::bigint,floor(extract(epoch from clock_timestamp())*1000)::bigint) \
             ON CONFLICT(company_id,menu_id) DO UPDATE SET version=EXCLUDED.version,state=EXCLUDED.state,definition_json=EXCLUDED.definition_json,updated_at=EXCLUDED.updated_at \
             WHERE supplementary_menu_published.version=$5 RETURNING version",
        )
        .bind(&definition.company_id)
        .bind(&definition.id)
        .bind(definition.version)
        .bind(definition_json)
        .bind(expected_version)
        .fetch_optional(&mut *self.connection)
        .await?;
        Self::require_published_written(written)?;
        if let Some((pending_definition, pending_gate)) = pending.as_ref() {
            let pending_definition_json =
                serde_json::to_string(pending_definition).map_err(|_| {
                    BusinessError::invalid(
                        "SUPPLEMENTARY_MENU_INPUT_INVALID",
                        "Provide a valid supplementary menu definition.",
                    )
                })?;
            let pending_gate_json = serde_json::to_string(pending_gate).map_err(|_| {
                BusinessError::invalid(
                    "SUPPLEMENTARY_MENU_INPUT_INVALID",
                    "Provide a valid supplementary menu publish record.",
                )
            })?;
            let deleted = sqlx::query(
                "DELETE FROM public.supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2 AND draft_version=$3 AND definition_json=$4::jsonb AND gate_json=$5::jsonb AND actor_id IS NOT DISTINCT FROM $6::text AND decision=$7",
            )
            .bind(&definition.company_id)
            .bind(&definition.id)
            .bind(pending_definition.version)
            .bind(pending_definition_json)
            .bind(pending_gate_json)
            .bind(pending_gate.actor_id.as_deref())
            .bind(pending_gate.decision.as_str())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Self::require_pending_deleted(deleted, true)?;
        }
        Self::append_assessment(&mut *self.connection, gate).await?;
        Ok(())
    }

    async fn disable_published(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<MenuDefinition>, Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::lock(&mut *self.connection, company_id, menu_id).await?;
        let row = sqlx::query(PUBLISHED_LOCKED_SQL)
        .bind(company_id)
        .bind(menu_id)
        .fetch_optional(&mut *self.connection)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let mut definition: MenuDefinition = Self::stored(row.try_get("definition_json")?)?;
        if definition.id != menu_id || definition.company_id != company_id {
            return Ok(None);
        }
        if definition.state == MenuDefinitionState::Disabled {
            return Ok(Some(definition));
        }
        definition.state = MenuDefinitionState::Disabled;
        let definition_json = serde_json::to_string(&definition).map_err(|_| {
            BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a valid supplementary menu definition.",
            )
        })?;
        sqlx::query(
            "UPDATE public.supplementary_menu_published SET definition_json=$3::jsonb,updated_at=floor(extract(epoch from clock_timestamp())*1000)::bigint WHERE company_id=$1 AND menu_id=$2",
        )
        .bind(company_id)
        .bind(menu_id)
        .bind(definition_json)
        .execute(&mut *self.connection)
        .await?;
        Ok(Some(definition))
    }

    async fn uninstall_published(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<bool, Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::lock(&mut *self.connection, company_id, menu_id).await?;
        let removed = sqlx::query(
            "DELETE FROM public.supplementary_menu_published WHERE company_id=$1 AND menu_id=$2",
        )
        .bind(company_id)
        .bind(menu_id)
        .execute(&mut *self.connection)
        .await?;
        sqlx::query(
            "DELETE FROM public.supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2",
        )
        .bind(company_id)
        .bind(menu_id)
        .execute(&mut *self.connection)
        .await?;
        sqlx::query(
            "DELETE FROM public.supplementary_menu_generation_drafts WHERE company_id=$1 AND menu_id=$2",
        )
        .bind(company_id)
        .bind(menu_id)
        .execute(&mut *self.connection)
        .await?;
        Ok(removed.rows_affected() > 0)
    }

    async fn record_denied_gate(&mut self, gate: &MenuPublishGate) -> Result<(), Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::lock(
            &mut *self.connection,
            &gate.assessment.company_id,
            &gate.assessment.menu_id,
        )
        .await?;
        Self::append_assessment(&mut *self.connection, gate).await
    }

    async fn stored_assessments(
        &mut self,
        company_id: &str,
        menu_id: &str,
        limit: usize,
    ) -> Result<Vec<MenuPublishGate>, Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        let bounded = |value: &str, max: usize| {
            !value.trim().is_empty()
                && value.chars().count() <= max
                && !value.chars().any(char::is_control)
        };
        if !bounded(menu_id, 180) || !bounded(company_id, 180) || !(1..=100).contains(&limit) {
            return Err(BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a bounded supplementary menu assessment read.",
            )
            .into());
        }
        let rows = sqlx::query(
            "SELECT gate_json FROM public.supplementary_menu_assessments WHERE company_id=$1 AND menu_id=$2 ORDER BY id DESC LIMIT $3",
        )
        .bind(company_id)
        .bind(menu_id)
        .bind(limit as i64)
        .fetch_all(&mut *self.connection)
        .await?;
        let mut gates: Vec<MenuPublishGate> = Vec::with_capacity(rows.len());
        for row in rows {
            gates.push(Self::stored(row.try_get("gate_json")?)?);
        }
        Ok(gates)
    }

    async fn save_draft(&mut self, draft: &MenuDraftRecord) -> Result<(), Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::lock(
            &mut *self.connection,
            &draft.definition.company_id,
            &draft.definition.id,
        )
        .await?;
        let pending = Self::fetch_pending(
            &mut *self.connection,
            &draft.definition.company_id,
            &draft.definition.id,
        )
        .await?;
        if Self::edit_invalidates_approval(pending.as_ref(), &draft.definition) {
            sqlx::query(
                "DELETE FROM public.supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2",
            )
            .bind(&draft.definition.company_id)
            .bind(&draft.definition.id)
            .execute(&mut *self.connection)
            .await?;
        }
        let definition_json = serde_json::to_string(&draft.definition).map_err(|_| {
            BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a valid supplementary menu definition.",
            )
        })?;
        let provenance_json = serde_json::to_string(&draft.provenance).map_err(|_| {
            BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a valid supplementary menu generation draft.",
            )
        })?;
        sqlx::query(
            "INSERT INTO public.supplementary_menu_generation_drafts(company_id,menu_id,draft_version,definition_json,provenance_json,snapshot_id,funding,provider,model,feature,created_at) \
             VALUES ($1,$2,$3,$4::jsonb,$5::jsonb,$6,$7,$8,$9,$10,floor(extract(epoch from clock_timestamp())*1000)::bigint)",
        )
        .bind(&draft.definition.company_id)
        .bind(&draft.definition.id)
        .bind(draft.definition.version)
        .bind(definition_json)
        .bind(provenance_json)
        .bind(&draft.provenance.snapshot_id)
        .bind(draft.provenance.funding.as_str())
        .bind(&draft.provenance.provider)
        .bind(&draft.provenance.model)
        .bind(&draft.provenance.feature)
        .execute(&mut *self.connection)
        .await?;
        Ok(())
    }

    async fn load_draft(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<MenuDraftRecord>, Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        let row = sqlx::query(
            "SELECT definition_json,provenance_json FROM public.supplementary_menu_generation_drafts WHERE company_id=$1 AND menu_id=$2 ORDER BY id DESC LIMIT 1",
        )
        .bind(company_id)
        .bind(menu_id)
        .fetch_optional(&mut *self.connection)
        .await?;
        match row {
            Some(row) => Ok(Some(MenuDraftRecord {
                definition: Self::stored(row.try_get("definition_json")?)?,
                provenance: Self::stored(row.try_get("provenance_json")?)?,
            })),
            None => Ok(None),
        }
    }

    async fn save_submission(&mut self, record: &MenuSubmissionRecord) -> Result<(), Self::Error> {
        self.submit_form(
            &record.submission,
            &record.actor_id,
            record.branch_id.as_deref(),
            record.department_id.as_deref(),
            &record.idempotency_key,
        )
        .await?;
        Ok(())
    }

    async fn stored_submissions(
        &mut self,
        menu_id: &str,
        company_id: &str,
        version: i64,
        limit: usize,
    ) -> Result<Vec<StoredMenuSubmission>, Self::Error> {
        Self::fetch_submissions(
            &mut *self.connection,
            menu_id,
            company_id,
            version,
            limit,
            true,
            None,
            None,
            None,
        )
        .await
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
        Self::fetch_submissions(
            &mut *self.connection,
            menu_id,
            company_id,
            version,
            limit,
            read_all_records,
            actor_id,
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
        Self::fetch_submission(
            &mut *self.connection,
            menu_id,
            company_id,
            version,
            submission_id,
            write_all_records,
            actor_id,
            branch_id,
            department_id,
        )
        .await
    }

    async fn update_submission(
        &mut self,
        record: &MenuSubmissionEditRecord,
    ) -> Result<(), Self::Error> {
        self.update_form(record).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::domain_supplementary_menu::{MenuFieldKind, MenuStorageBinding};
    use serde_json::json;

    fn field(name: &str, kind: MenuFieldKind, extension: &str) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: extension.to_owned(),
        }
    }

    fn base() -> MenuDefinition {
        let mut note = field("note", MenuFieldKind::Text, "shift.note");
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
                field("hours", MenuFieldKind::Number, "shift.hours"),
                field("reviewed", MenuFieldKind::Boolean, "shift.reviewed"),
            ],
        }
    }

    fn rev(version: i64) -> MenuDefinition {
        let mut definition = base();
        definition.version = version;
        definition.state = MenuDefinitionState::Draft;
        definition
    }

    fn code(error: &SupplementaryMenuError) -> &str {
        match error {
            SupplementaryMenuError::Business(error) => &error.code,
            SupplementaryMenuError::Persistence(_) => "persistence",
        }
    }

    #[test]
    fn collection_input_unions_both_definitions_and_rejects_overflow() {
        let stored = base();
        let mut candidate = rev(2);
        candidate
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let input = PgSupplementaryMenu::collection_input("company", &stored, &candidate).unwrap();
        assert_eq!(input.company_id, "company");
        assert_eq!(
            input.approved_extension_fields,
            BTreeSet::from([
                "shift.extra".to_owned(),
                "shift.hours".to_owned(),
                "shift.note".to_owned(),
                "shift.reviewed".to_owned(),
            ])
        );
        let mut overflow = rev(2);
        overflow.fields = (0..=MAX_APPROVED_FIELDS)
            .map(|index| {
                field(
                    &format!("field{index}"),
                    MenuFieldKind::Text,
                    &format!("shift.field{index}"),
                )
            })
            .collect();
        let error =
            PgSupplementaryMenu::collection_input("company", &stored, &overflow).unwrap_err();
        assert_eq!(code(&error), "SUPPLEMENTARY_MENU_INPUT_INVALID");
    }

    #[test]
    fn collection_direction_picks_forward_rollback_and_republish() {
        assert_eq!(
            PgSupplementaryMenu::collection_direction(1, 2),
            CollectionDirection::Forward
        );
        assert_eq!(
            PgSupplementaryMenu::collection_direction(2, 1),
            CollectionDirection::Rollback
        );
        assert_eq!(
            PgSupplementaryMenu::collection_direction(2, 2),
            CollectionDirection::Forward
        );
    }

    #[test]
    fn extension_json_rebuilds_only_surviving_bindings() {
        let mut target = rev(2);
        target.fields.retain(|item| item.name != "reviewed");
        target
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let values = json!({"note": "hello", "hours": 8});
        assert_eq!(
            PgSupplementaryMenu::extension_json(&target, &values).unwrap(),
            json!({"shift.hours": 8, "shift.note": "hello"})
        );
        let restored = json!({"note": "hello", "extra": "kept"});
        assert_eq!(
            PgSupplementaryMenu::extension_json(&target, &restored).unwrap(),
            json!({"shift.extra": "kept", "shift.note": "hello"})
        );
    }

    #[test]
    fn extension_json_rejects_conflicting_duplicate_binding_and_unknown_field() {
        let mut target = rev(2);
        target
            .fields
            .push(field("memo", MenuFieldKind::Text, "shift.note"));
        let conflict = json!({"note": "one", "memo": "two"});
        let error = PgSupplementaryMenu::extension_json(&target, &conflict).unwrap_err();
        assert_eq!(code(&error), "SUPPLEMENTARY_MENU_STORED_INVALID");
        let shared = json!({"note": "one", "memo": "one"});
        assert_eq!(
            PgSupplementaryMenu::extension_json(&target, &shared).unwrap(),
            json!({"shift.note": "one"})
        );
        let unknown = json!({"reviewed": true, "ghost": 1});
        let error = PgSupplementaryMenu::extension_json(&rev(2), &unknown).unwrap_err();
        assert_eq!(code(&error), "SUPPLEMENTARY_MENU_STORED_INVALID");
        let error = PgSupplementaryMenu::extension_json(&rev(2), &json!(["x"])).unwrap_err();
        assert_eq!(code(&error), "SUPPLEMENTARY_MENU_STORED_INVALID");
    }

    #[test]
    fn preserved_disjoint_accepts_clean_and_rejects_leaks() {
        let values = json!({"note": "hello"});
        assert!(
            PgSupplementaryMenu::require_preserved_disjoint(&json!({"reviewed": true}), &values)
                .is_ok()
        );
        assert!(PgSupplementaryMenu::require_preserved_disjoint(&json!({}), &values).is_ok());
        assert!(PgSupplementaryMenu::require_preserved_disjoint(
            &json!({"reviewed": {"extension_field": "shift.reviewed", "value": true}}),
            &values
        )
        .is_ok());
        for preserved in [
            json!({"reviewed": {"extension_field": "shift.reviewed", "value": null}}),
            json!({"reviewed": {"extension_field": "shift.reviewed", "value": true, "extra": 1}}),
            json!({"reviewed": {"extension_field": "", "value": true}}),
        ] {
            let error =
                PgSupplementaryMenu::require_preserved_disjoint(&preserved, &values).unwrap_err();
            assert_eq!(code(&error), "WORKSPACE_COLLECTION_INVALID");
        }
        let long = format!("shift.{}", "x".repeat(180));
        let error = PgSupplementaryMenu::require_preserved_disjoint(
            &json!({"reviewed": {"extension_field": long, "value": true}}),
            &values,
        )
        .unwrap_err();
        assert_eq!(code(&error), "WORKSPACE_COLLECTION_INVALID");
        let error =
            PgSupplementaryMenu::require_preserved_disjoint(&json!({"note": "old"}), &values)
                .unwrap_err();
        assert_eq!(code(&error), "WORKSPACE_COLLECTION_PRESERVED_COLLISION");
        let error =
            PgSupplementaryMenu::require_preserved_disjoint(&json!({"reviewed": null}), &values)
                .unwrap_err();
        assert_eq!(code(&error), "WORKSPACE_COLLECTION_INVALID");
        let error =
            PgSupplementaryMenu::require_preserved_disjoint(&json!({"Bad Name": 1}), &values)
                .unwrap_err();
        assert_eq!(code(&error), "WORKSPACE_COLLECTION_INVALID");
        let error =
            PgSupplementaryMenu::require_preserved_disjoint(&json!(["x"]), &values).unwrap_err();
        assert_eq!(code(&error), "WORKSPACE_COLLECTION_INVALID");
    }

    #[test]
    fn replay_matches_migrated_preserved_and_rejects_stale_drift() {
        let stored_values = json!({"hours": 8, "note": "hello"});
        let stored_extension = json!({"shift.hours": 8, "shift.note": "hello"});
        let stored_preserved =
            json!({"reviewed": {"extension_field": "shift.reviewed", "value": true}});
        assert!(PgSupplementaryMenu::submission_replay_matches(
            2,
            &stored_values,
            &stored_extension,
            &stored_preserved,
            2,
            &stored_values,
            &stored_extension,
        ));
        let stale_values = json!({"hours": 8, "note": "hello", "reviewed": true});
        let stale_extension =
            json!({"shift.hours": 8, "shift.note": "hello", "shift.reviewed": true});
        assert!(PgSupplementaryMenu::submission_replay_matches(
            2,
            &stored_values,
            &stored_extension,
            &stored_preserved,
            1,
            &stale_values,
            &stale_extension,
        ));
        assert!(!PgSupplementaryMenu::submission_replay_matches(
            2,
            &stored_values,
            &stored_extension,
            &stored_preserved,
            1,
            &json!({"hours": 8, "note": "hello", "reviewed": false}),
            &stale_extension,
        ));
        assert!(!PgSupplementaryMenu::submission_replay_matches(
            2,
            &stored_values,
            &stored_extension,
            &stored_preserved,
            1,
            &json!({"hours": 9, "note": "hello", "reviewed": true}),
            &stale_extension,
        ));
        let legacy_preserved = json!({"reviewed": true});
        assert!(PgSupplementaryMenu::submission_replay_matches(
            2,
            &stored_values,
            &stored_extension,
            &legacy_preserved,
            1,
            &stale_values,
            &stale_extension,
        ));
        assert!(!PgSupplementaryMenu::submission_replay_matches(
            2,
            &stored_values,
            &stored_extension,
            &json!({"reviewed": {"extension_field": "shift.reviewed", "value": null}}),
            1,
            &stale_values,
            &stale_extension,
        ));
        assert!(!PgSupplementaryMenu::submission_replay_matches(
            2,
            &stored_values,
            &stored_extension,
            &stored_preserved,
            2,
            &stale_values,
            &stale_extension,
        ));
        assert!(!PgSupplementaryMenu::submission_replay_matches(
            2,
            &stored_values,
            &stored_extension,
            &stored_preserved,
            1,
            &json!({}),
            &json!({}),
        ));
        assert!(!PgSupplementaryMenu::submission_replay_matches(
            2,
            &stored_values,
            &stored_extension,
            &json!({"note": "ghost"}),
            2,
            &stored_values,
            &stored_extension,
        ));
        assert!(!PgSupplementaryMenu::submission_replay_matches(
            2,
            &stored_values,
            &stored_extension,
            &json!({"reviewed": null}),
            1,
            &stale_values,
            &stale_extension,
        ));
        assert!(!PgSupplementaryMenu::submission_replay_matches(
            2,
            &stored_values,
            &json!({"shift.hours": 7, "shift.note": "hello"}),
            &stored_preserved,
            1,
            &stale_values,
            &stale_extension,
        ));
        let error = PgSupplementaryMenu::require_preserved_disjoint(
            &json!({"version": 3}),
            &stored_values,
        )
        .unwrap_err();
        assert_eq!(code(&error), "WORKSPACE_COLLECTION_INVALID");
    }

    #[test]
    fn publish_helpers_gate_forward_and_rollback_before_any_write() {
        let stored = base();
        let mut candidate = rev(2);
        candidate.fields.retain(|item| item.name != "reviewed");
        candidate
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let input = PgSupplementaryMenu::collection_input("company", &stored, &candidate).unwrap();
        assert_eq!(
            PgSupplementaryMenu::collection_direction(stored.version, candidate.version),
            CollectionDirection::Forward
        );
        let check = require_collection_forward(&stored, &candidate, &input).unwrap();
        assert!(check.compatible());
        assert_eq!(check.orphans, vec!["reviewed".to_owned()]);
        let mut blocked = rev(2);
        let mut required = field("must", MenuFieldKind::Text, "shift.extra");
        required.required = true;
        blocked.fields.push(required);
        let input = PgSupplementaryMenu::collection_input("company", &stored, &blocked).unwrap();
        assert_eq!(
            require_collection_forward(&stored, &blocked, &input)
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_REQUIRED_MISSING"
        );
        assert_eq!(
            PgSupplementaryMenu::collection_direction(candidate.version, stored.version),
            CollectionDirection::Rollback
        );
        let mut current = rev(2);
        current.state = MenuDefinitionState::Published;
        current
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let input = PgSupplementaryMenu::collection_input("company", &current, &stored).unwrap();
        let check = require_collection_rollback(&current, &stored, &input).unwrap();
        assert!(check.compatible());
        assert_eq!(check.orphans, vec!["extra".to_owned()]);
    }

    fn approved_gate(
        definition: &MenuDefinition,
        persisted_version: i64,
        content_hash: String,
    ) -> MenuPublishGate {
        use crate::supplementary_menu::menu_impact::{
            MenuImpact, MenuImpactAssessment, MenuImpactLevel,
        };
        MenuPublishGate {
            assessment: MenuImpactAssessment {
                menu_id: definition.id.clone(),
                company_id: definition.company_id.clone(),
                published_version: persisted_version,
                draft_version: definition.version,
                impact: MenuImpact {
                    level: MenuImpactLevel::Low,
                    reasons: Vec::new(),
                },
                content_hash,
                routes: Vec::new(),
                requires_reapproval: false,
            },
            decision: MenuHumanDecision::PublishApproved,
            actor_id: Some("approver-1".to_owned()),
            has_publish_permission: true,
            version_in_use: persisted_version,
            outcome: MenuPublishOutcome::Allowed,
            reason: MenuPublishGateReason::ApprovedToPublish,
        }
    }

    #[test]
    fn publish_approval_accepts_exact_pending_but_rejects_revised_definition() {
        let stored = rev(2);
        let stored_gate = approved_gate(&stored, 1, stored.content_hash());
        let pending = (stored.clone(), stored_gate.clone());
        let mut candidate = stored.clone();
        candidate.state = MenuDefinitionState::Published;
        candidate.materialize_audiences();
        assert!(PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &stored_gate,
            1,
            Some(&pending),
        )
        .is_ok());
        let mut revised = candidate.clone();
        revised.title = "Revised title".to_owned();
        revised
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let error = PgSupplementaryMenu::require_publish_approval(
            &revised,
            &stored_gate,
            1,
            Some(&pending),
        )
        .unwrap_err();
        assert_eq!(code(&error), "MENU_PUBLISH_APPROVAL_STALE");
        let mut tampered_gate = stored_gate.clone();
        tampered_gate.assessment.content_hash = "0".repeat(64);
        let error = PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &tampered_gate,
            1,
            Some(&pending),
        )
        .unwrap_err();
        assert_eq!(code(&error), "MENU_PUBLISH_APPROVAL_STALE");
    }

    #[test]
    fn publish_approval_accepts_unknown_impact_pending_redeemed_by_same_actor() {
        let stored = rev(2);
        let mut stored_gate = approved_gate(&stored, 1, stored.content_hash());
        stored_gate.outcome = MenuPublishOutcome::RequiresReview;
        stored_gate.reason = MenuPublishGateReason::UnknownImpact;
        let pending = (stored.clone(), stored_gate);
        let mut candidate = stored.clone();
        candidate.state = MenuDefinitionState::Published;
        candidate.materialize_audiences();
        let gate = approved_gate(&stored, 1, stored.content_hash());
        assert!(PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &gate,
            1,
            Some(&pending),
        )
        .is_ok());
        let mut wrong_actor = pending.1.clone();
        wrong_actor.actor_id = Some("approver-2".to_owned());
        assert_eq!(
            code(
                &PgSupplementaryMenu::require_publish_approval(
                    &candidate,
                    &gate,
                    1,
                    Some(&(stored.clone(), wrong_actor)),
                )
                .unwrap_err()
            ),
            "MENU_PUBLISH_APPROVAL_STALE"
        );
        let mut unpermitted = pending.1.clone();
        unpermitted.has_publish_permission = false;
        assert_eq!(
            code(
                &PgSupplementaryMenu::require_publish_approval(
                    &candidate,
                    &gate,
                    1,
                    Some(&(stored.clone(), unpermitted)),
                )
                .unwrap_err()
            ),
            "MENU_PUBLISH_APPROVAL_STALE"
        );
        for (outcome, reason) in [
            (
                MenuPublishOutcome::RequiresReview,
                MenuPublishGateReason::AwaitingDecision,
            ),
            (
                MenuPublishOutcome::Allowed,
                MenuPublishGateReason::UnknownImpact,
            ),
            (
                MenuPublishOutcome::RequiresReview,
                MenuPublishGateReason::ApprovedToPublish,
            ),
            (
                MenuPublishOutcome::Denied,
                MenuPublishGateReason::UnknownImpact,
            ),
        ] {
            let mut mismatched = pending.1.clone();
            mismatched.outcome = outcome;
            mismatched.reason = reason;
            assert_eq!(
                code(
                    &PgSupplementaryMenu::require_publish_approval(
                        &candidate,
                        &gate,
                        1,
                        Some(&(stored.clone(), mismatched)),
                    )
                    .unwrap_err()
                ),
                "MENU_PUBLISH_APPROVAL_STALE"
            );
        }
    }

    #[test]
    fn publish_approval_requires_current_scope_version_and_actor() {
        let candidate = base();
        assert!(PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &approved_gate(&candidate, 1, candidate.content_hash()),
            1,
            None,
        )
        .is_ok());
        assert!(PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &approved_gate(&candidate, 0, candidate.content_hash()),
            0,
            None,
        )
        .is_ok());
        let stale_version = approved_gate(&candidate, 1, candidate.content_hash());
        assert_eq!(
            code(
                &PgSupplementaryMenu::require_publish_approval(&candidate, &stale_version, 2, None)
                    .unwrap_err()
            ),
            "MENU_PUBLISH_APPROVAL_STALE"
        );
        let mut wrong_scope = approved_gate(&candidate, 1, candidate.content_hash());
        wrong_scope.assessment.company_id = "other-company".to_owned();
        assert_eq!(
            code(
                &PgSupplementaryMenu::require_publish_approval(&candidate, &wrong_scope, 1, None)
                    .unwrap_err()
            ),
            "MENU_PUBLISH_APPROVAL_STALE"
        );
        let mut wrong_draft = approved_gate(&candidate, 1, candidate.content_hash());
        wrong_draft.assessment.draft_version = 99;
        assert_eq!(
            code(
                &PgSupplementaryMenu::require_publish_approval(&candidate, &wrong_draft, 1, None)
                    .unwrap_err()
            ),
            "MENU_PUBLISH_APPROVAL_STALE"
        );
        let mutations: [fn(&mut MenuPublishGate); 7] = [
            |gate| gate.actor_id = Some("  ".to_owned()),
            |gate| gate.actor_id = None,
            |gate| gate.decision = MenuHumanDecision::Pending,
            |gate| gate.outcome = MenuPublishOutcome::RequiresReview,
            |gate| gate.reason = MenuPublishGateReason::AwaitingDecision,
            |gate| gate.has_publish_permission = false,
            |gate| gate.version_in_use = 99,
        ];
        for mutate in mutations {
            let mut gate = approved_gate(&candidate, 1, candidate.content_hash());
            mutate(&mut gate);
            assert_eq!(
                code(
                    &PgSupplementaryMenu::require_publish_approval(&candidate, &gate, 1, None)
                        .unwrap_err()
                ),
                "MENU_PUBLISH_APPROVAL_STALE"
            );
        }
    }

    #[test]
    fn publish_approval_rejects_gate_against_reapproved_pending() {
        let stored = rev(2);
        let gate = approved_gate(&stored, 1, stored.content_hash());
        let mut candidate = stored.clone();
        candidate.state = MenuDefinitionState::Published;
        candidate.materialize_audiences();
        let newer = rev(3);
        let newer_gate = approved_gate(&newer, 1, newer.content_hash());
        let error = PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &gate,
            1,
            Some(&(newer, newer_gate)),
        )
        .unwrap_err();
        assert_eq!(code(&error), "MENU_PUBLISH_APPROVAL_STALE");
        let reapproved_gate = approved_gate(&stored, 2, stored.content_hash());
        let pending = (stored.clone(), reapproved_gate);
        let error = PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &gate,
            1,
            Some(&pending),
        )
        .unwrap_err();
        assert_eq!(code(&error), "MENU_PUBLISH_APPROVAL_STALE");
    }

    #[test]
    fn publish_approval_rejects_stale_pending_decision_baseline() {
        let stored = rev(3);
        let mut stored_gate = approved_gate(&stored, 2, stored.content_hash());
        stored_gate.version_in_use = 1;
        let pending = (stored.clone(), stored_gate);
        let mut candidate = stored.clone();
        candidate.state = MenuDefinitionState::Published;
        candidate.materialize_audiences();
        let gate = approved_gate(&stored, 2, stored.content_hash());
        let error = PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &gate,
            2,
            Some(&pending),
        )
        .unwrap_err();
        assert_eq!(code(&error), "MENU_PUBLISH_APPROVAL_STALE");
        let current_pending = (stored.clone(), approved_gate(&stored, 2, stored.content_hash()));
        assert!(PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &gate,
            2,
            Some(&current_pending),
        )
        .is_ok());
    }

    #[test]
    fn pending_binding_binds_initial_route_and_version_zero() {
        let draft = rev(1);
        let gate = MenuPublishGate {
            assessment: MenuImpactAssessment::initial(&draft),
            decision: MenuHumanDecision::Pending,
            actor_id: Some("author-1".to_owned()),
            has_publish_permission: true,
            version_in_use: 0,
            outcome: MenuPublishOutcome::RequiresReview,
            reason: MenuPublishGateReason::AwaitingDecision,
        };
        assert!(PgSupplementaryMenu::pending_binding_valid(&draft, &gate));
        let mut routes_cleared = gate.clone();
        routes_cleared.assessment.routes.clear();
        assert!(!PgSupplementaryMenu::pending_binding_valid(
            &draft,
            &routes_cleared
        ));
        let mut stale_version = gate.clone();
        stale_version.version_in_use = 1;
        assert!(!PgSupplementaryMenu::pending_binding_valid(
            &draft,
            &stale_version
        ));
        let mut wrong_company = gate.clone();
        wrong_company.assessment.company_id = "other-company".to_owned();
        assert!(!PgSupplementaryMenu::pending_binding_valid(
            &draft,
            &wrong_company
        ));
        let mut wrong_draft_version = gate.clone();
        wrong_draft_version.assessment.draft_version = 99;
        assert!(!PgSupplementaryMenu::pending_binding_valid(
            &draft,
            &wrong_draft_version
        ));
        let mut wrong_hash = gate.clone();
        wrong_hash.assessment.content_hash = "0".repeat(64);
        assert!(!PgSupplementaryMenu::pending_binding_valid(
            &draft,
            &wrong_hash
        ));
        let mut empty_hash = gate.clone();
        empty_hash.assessment.content_hash = String::new();
        assert!(PgSupplementaryMenu::pending_binding_valid(&draft, &empty_hash));
    }

    #[test]
    fn preserved_pending_gate_keeps_server_author_for_same_body() {
        let draft = rev(1);
        let existing = (draft.clone(), approved_gate(&draft, 0, draft.content_hash()));
        let mut resubmitted = existing.1.clone();
        resubmitted.actor_id = Some("editor-2".to_owned());
        resubmitted.decision = MenuHumanDecision::PublishDenied;
        let preserved =
            PgSupplementaryMenu::preserved_pending_gate(Some(&existing), &draft, &resubmitted);
        assert_eq!(preserved.actor_id.as_deref(), Some("approver-1"));
        assert_eq!(preserved.decision, MenuHumanDecision::PublishDenied);
        let mut edited = draft.clone();
        edited
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let mut edited_gate = approved_gate(&edited, 0, edited.content_hash());
        edited_gate.actor_id = Some("editor-2".to_owned());
        assert_eq!(
            PgSupplementaryMenu::preserved_pending_gate(Some(&existing), &edited, &edited_gate)
                .actor_id
                .as_deref(),
            Some("editor-2")
        );
        let mut no_author = existing.clone();
        no_author.1.actor_id = None;
        assert_eq!(
            PgSupplementaryMenu::preserved_pending_gate(
                Some(&no_author),
                &draft,
                &resubmitted
            )
            .actor_id
            .as_deref(),
            Some("editor-2")
        );
        let mut empty_hash = resubmitted.clone();
        empty_hash.assessment.content_hash = String::new();
        assert_eq!(
            PgSupplementaryMenu::preserved_pending_gate(Some(&existing), &draft, &empty_hash)
                .actor_id
                .as_deref(),
            Some("approver-1")
        );
    }

    #[test]
    fn publish_approval_rejects_pending_route_downgrade() {
        let stored = rev(1);
        let pending_gate = MenuPublishGate {
            assessment: MenuImpactAssessment::initial(&stored),
            decision: MenuHumanDecision::Pending,
            actor_id: Some("author-1".to_owned()),
            has_publish_permission: true,
            version_in_use: 0,
            outcome: MenuPublishOutcome::RequiresReview,
            reason: MenuPublishGateReason::AwaitingDecision,
        };
        let pending = (stored.clone(), pending_gate.clone());
        let mut candidate = stored.clone();
        candidate.state = MenuDefinitionState::Published;
        candidate.materialize_audiences();
        let mut gate = MenuPublishGate {
            assessment: pending_gate.assessment.clone(),
            decision: MenuHumanDecision::PublishApproved,
            actor_id: Some("approver-1".to_owned()),
            has_publish_permission: true,
            version_in_use: 0,
            outcome: MenuPublishOutcome::Allowed,
            reason: MenuPublishGateReason::ApprovedToPublish,
        };
        assert!(PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &gate,
            0,
            Some(&pending),
        )
        .is_ok());
        gate.assessment.routes.clear();
        let error =
            PgSupplementaryMenu::require_publish_approval(&candidate, &gate, 0, Some(&pending))
                .unwrap_err();
        assert_eq!(code(&error), "MENU_PUBLISH_APPROVAL_STALE");
    }

    #[test]
    fn publish_approval_rejects_substituted_approver_and_denied_pending() {
        let stored = rev(2);
        let stored_gate = approved_gate(&stored, 1, stored.content_hash());
        let pending = (stored.clone(), stored_gate.clone());
        let mut candidate = stored.clone();
        candidate.state = MenuDefinitionState::Published;
        candidate.materialize_audiences();
        assert!(PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &stored_gate,
            1,
            Some(&pending),
        )
        .is_ok());
        let mut substituted = stored_gate.clone();
        substituted.actor_id = Some("approver-2".to_owned());
        let error = PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &substituted,
            1,
            Some(&pending),
        )
        .unwrap_err();
        assert_eq!(code(&error), "MENU_PUBLISH_APPROVAL_STALE");
        let mut unpermitted = stored_gate.clone();
        unpermitted.has_publish_permission = false;
        let error = PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &stored_gate,
            1,
            Some(&(stored.clone(), unpermitted)),
        )
        .unwrap_err();
        assert_eq!(code(&error), "MENU_PUBLISH_APPROVAL_STALE");
        let mut denied_gate = stored_gate.clone();
        denied_gate.decision = MenuHumanDecision::PublishDenied;
        denied_gate.outcome = MenuPublishOutcome::Denied;
        denied_gate.reason = MenuPublishGateReason::PublishDenied;
        let denied_pending = (stored.clone(), denied_gate);
        let error = PgSupplementaryMenu::require_publish_approval(
            &candidate,
            &stored_gate,
            1,
            Some(&denied_pending),
        )
        .unwrap_err();
        assert_eq!(code(&error), "MENU_PUBLISH_APPROVAL_STALE");
    }

    #[test]
    fn edit_invalidates_approval_only_for_approved_pending_schema_change() {
        let stored = rev(2);
        let approved = (stored.clone(), approved_gate(&stored, 1, stored.content_hash()));
        let mut state_only = stored.clone();
        state_only.state = MenuDefinitionState::Published;
        assert!(!PgSupplementaryMenu::edit_invalidates_approval(
            Some(&approved),
            &state_only
        ));
        let mut materialized = stored.clone();
        materialized.fields[0].audience = vec!["managers".to_owned()];
        let unmaterialized = materialized.clone();
        materialized.materialize_audiences();
        let materialized_pending = (
            unmaterialized.clone(),
            approved_gate(&unmaterialized, 1, unmaterialized.content_hash()),
        );
        assert!(!PgSupplementaryMenu::edit_invalidates_approval(
            Some(&materialized_pending),
            &materialized
        ));
        let mut edited = stored.clone();
        edited
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        assert!(PgSupplementaryMenu::edit_invalidates_approval(
            Some(&approved),
            &edited
        ));
        assert!(PgSupplementaryMenu::edit_invalidates_approval(
            Some(&approved),
            &rev(3)
        ));
        let mut pending_gate = approved_gate(&stored, 1, stored.content_hash());
        pending_gate.decision = MenuHumanDecision::Pending;
        let pending = (stored.clone(), pending_gate);
        assert!(!PgSupplementaryMenu::edit_invalidates_approval(
            Some(&pending),
            &edited
        ));
        assert!(!PgSupplementaryMenu::edit_invalidates_approval(
            None,
            &edited
        ));
    }

    #[test]
    fn publish_write_guards_fail_closed_on_changed_revision() {
        assert!(PgSupplementaryMenu::require_published_written(Some(2)).is_ok());
        assert_eq!(
            code(&PgSupplementaryMenu::require_published_written(None).unwrap_err()),
            "MENU_PUBLISH_APPROVAL_STALE"
        );
        assert!(PgSupplementaryMenu::require_pending_deleted(1, true).is_ok());
        assert!(PgSupplementaryMenu::require_pending_deleted(0, false).is_ok());
        assert_eq!(
            code(&PgSupplementaryMenu::require_pending_deleted(0, true).unwrap_err()),
            "MENU_PUBLISH_APPROVAL_STALE"
        );
    }

    #[test]
    fn published_for_projection_requires_published_company_scope() {
        let found =
            PgSupplementaryMenu::projection_definition(base(), "company", "menu-shift-record")
                .unwrap();
        assert_eq!(found.version, 1);
        assert!(
            PgSupplementaryMenu::projection_definition(rev(2), "company", "menu-shift-record")
                .is_none()
        );
        let mut disabled = base();
        disabled.state = MenuDefinitionState::Disabled;
        assert!(
            PgSupplementaryMenu::projection_definition(disabled, "company", "menu-shift-record")
                .is_none()
        );
        assert!(
            PgSupplementaryMenu::projection_definition(base(), "other-company", "menu-shift-record")
                .is_none()
        );
        assert!(
            PgSupplementaryMenu::projection_definition(base(), "company", "other-menu").is_none()
        );
        let mut version_zero = base();
        version_zero.version = 0;
        assert!(
            PgSupplementaryMenu::projection_definition(version_zero, "company", "menu-shift-record")
                .is_none()
        );
    }

    #[test]
    fn menu_lock_key_is_company_scoped() {
        assert_eq!(
            PgSupplementaryMenu::lock_key("company", "menu-shift-record"),
            "supplementary-menu:company:menu-shift-record"
        );
        assert_ne!(
            PgSupplementaryMenu::lock_key("company", "menu-shift-record"),
            PgSupplementaryMenu::lock_key("other-company", "menu-shift-record")
        );
        assert_ne!(
            PgSupplementaryMenu::lock_key("company", "menu-shift-record"),
            PgSupplementaryMenu::lock_key("company", "menu-other")
        );
    }

    #[test]
    fn published_and_pending_reads_lock_rows_for_update() {
        assert!(PUBLISHED_LOCKED_SQL.ends_with("FOR UPDATE"));
        assert!(PUBLISHED_LOCKED_SQL.contains("company_id=$1 AND menu_id=$2"));
        assert!(PENDING_LOCKED_SQL.ends_with("FOR UPDATE"));
        assert!(PENDING_LOCKED_SQL.contains("company_id=$1 AND menu_id=$2"));
    }

    #[test]
    fn submission_pages_bound_each_query_and_sum_to_request() {
        assert_eq!(SUBMISSION_PAGE, 100);
        assert_eq!(SUBMISSION_MAX, 1001);
        assert!(PgSupplementaryMenu::submission_pages(0).is_empty());
        assert_eq!(
            PgSupplementaryMenu::submission_pages(250),
            vec![100, 100, 50]
        );
        for limit in [1usize, 50, 100, 101, 250, 1000, 1001] {
            let pages = PgSupplementaryMenu::submission_pages(limit);
            assert!(pages.iter().all(|page| (1..=SUBMISSION_PAGE).contains(page)));
            assert_eq!(pages.iter().sum::<i64>(), limit as i64);
        }
        assert_eq!(PgSupplementaryMenu::submission_pages(1001).len(), 11);
        assert_eq!(*PgSupplementaryMenu::submission_pages(1001).last().unwrap(), 1);
    }

    #[test]
    fn submission_page_sql_is_keyset_bounded_and_grant_scoped() {
        assert!(SUBMISSIONS_SQL.contains("company_id=$1 AND menu_id=$2 AND menu_version=$3"));
        assert!(SUBMISSIONS_SQL.contains("($4::bigint IS NULL OR id>$4)"));
        assert!(SUBMISSIONS_SQL.contains("actor_id=$7"));
        assert!(SUBMISSIONS_SQL.contains("branch_id=$8 AND department_id=$9"));
        assert!(SUBMISSIONS_SQL.contains("ORDER BY id LIMIT $5"));
    }
}
