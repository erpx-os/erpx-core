use crate::application::supplementary_menu::{
    MenuDraftRecord, MenuPublishGate, MenuSubmissionEditRecord, MenuSubmissionRecord,
    StoredMenuSubmission, SupplementaryMenuPorts,
};
use crate::domain::supplementary_menu::{
    MenuDefinition, MenuDefinitionState, ValidatedMenuSubmission,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};

pub type SupplementaryMenuError = PgTransactionError<BusinessError>;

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

    async fn lock(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<(), SupplementaryMenuError> {
        let key = format!("supplementary-menu:{company_id}:{menu_id}");
        sqlx::query("SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        Ok(())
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
            !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
        };
        if !bounded(menu_id, 180) || !bounded(company_id, 180) || version < 1 || !(1..=100).contains(&limit) {
            return Err(BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a bounded supplementary menu submission read.",
            )
            .into());
        }
        let rows = sqlx::query(
            "SELECT id,menu_version,actor_id,branch_id,department_id,values_json FROM public.erpx_menu_form_submissions WHERE company_id=$1 AND menu_id=$2 AND menu_version=$3 AND ($5 OR actor_id=$6 OR ($7::text IS NOT NULL AND $8::text IS NOT NULL AND branch_id=$7 AND department_id=$8)) ORDER BY id LIMIT $4",
        )
        .bind(company_id)
        .bind(menu_id)
        .bind(version)
        .bind(limit as i64)
        .bind(read_all_records)
        .bind(actor_id.unwrap_or(""))
        .bind(branch_id)
        .bind(department_id)
        .fetch_all(&mut *connection)
        .await?;
        let mut submissions = Vec::with_capacity(rows.len());
        for row in rows {
            submissions.push(Self::stored_submission(row)?);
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
            !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
        };
        if !bounded(menu_id, 180)
            || !bounded(company_id, 180)
            || version < 1
            || submission_id < 1
        {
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
            return Err(
                PersistenceError::new("SUPPLEMENTARY_MENU_SERIALIZABLE_REQUIRED").into(),
            );
        }
        Ok(())
    }

    async fn checked_submission_jsons(
        connection: &mut PgConnection,
        submission: &ValidatedMenuSubmission,
    ) -> Result<(Value, Value), SupplementaryMenuError> {
        let row = sqlx::query(
            "SELECT definition_json FROM public.supplementary_menu_published WHERE company_id=$1 AND menu_id=$2",
        )
        .bind(&submission.company_id)
        .bind(&submission.menu_id)
        .fetch_optional(&mut *connection)
        .await?;
        let definition: MenuDefinition = match row {
            Some(row) => Self::stored(row.try_get("definition_json")?)?,
            None => {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "MENU_SUBMISSION_NOT_FOUND",
                    "No published supplementary menu exists for this menu.",
                )
                .into())
            }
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
        let fields: std::collections::BTreeMap<&str, &crate::domain::supplementary_menu::MenuField> =
            definition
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
        let actual_ext: std::collections::BTreeSet<&str> =
            submission.extension_values.keys().map(String::as_str).collect();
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
                _ => {
                    return Err(BusinessError::invalid(
                        "MENU_SUBMISSION_INVALID",
                        "Provide supplementary menu extension values matching the submitted fields.",
                    )
                    .into())
                }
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
            !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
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
            "INSERT INTO public.erpx_menu_form_submissions(company_id,menu_id,menu_version,idempotency_key,actor_id,branch_id,department_id,collection,values_json,extension_values_json,created_at)              VALUES ($1,$2,$3,$4,$5,$9,$10,$6,$7::jsonb,$8::jsonb,floor(extract(epoch from clock_timestamp())*1000)::bigint)              ON CONFLICT(company_id,menu_id,idempotency_key) DO NOTHING RETURNING id",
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
        let row = sqlx::query(
            "SELECT id,menu_version,actor_id,branch_id,department_id,collection,values_json,extension_values_json FROM public.erpx_menu_form_submissions WHERE company_id=$1 AND menu_id=$2 AND idempotency_key=$3",
        )
        .bind(&submission.company_id)
        .bind(&submission.menu_id)
        .bind(idempotency_key)
        .fetch_one(&mut *self.connection)
        .await?;
        let same = row.try_get::<i64, _>("menu_version")? == submission.version
            && row.try_get::<String, _>("actor_id")? == actor_id
            && row.try_get::<Option<String>, _>("branch_id")?.as_deref() == branch_id
            && row.try_get::<Option<String>, _>("department_id")?.as_deref() == department_id
            && row.try_get::<String, _>("collection")? == submission.collection
            && row.try_get::<Value, _>("values_json")? == values_json
            && row.try_get::<Value, _>("extension_values_json")? == ext_json;
        if !same {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT",
                "This submission was already recorded with different content.",
            )
            .into());
        }
        Ok(row.try_get("id")?)
    }

    pub async fn update_form(
        &mut self,
        record: &MenuSubmissionEditRecord,
    ) -> Result<(), SupplementaryMenuError> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::require_serializable(&mut *self.connection).await?;
        let bounded = |value: &str, max: usize| {
            !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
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
        let row = sqlx::query(
            "SELECT definition_json FROM public.supplementary_menu_published WHERE company_id=$1 AND menu_id=$2",
        )
        .bind(company_id)
        .bind(menu_id)
        .fetch_optional(&mut *self.connection)
        .await?;
        match row {
            Some(row) => Ok(Some(Self::stored(row.try_get("definition_json")?)?)),
            None => Ok(None),
        }
    }

    async fn list_published(
        &mut self,
        company_id: &str,
        after_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MenuDefinition>, Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        let bounded = |value: &str, max: usize| {
            !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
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
        let row = sqlx::query(
            "SELECT definition_json,gate_json FROM public.supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2",
        )
        .bind(company_id)
        .bind(menu_id)
        .fetch_optional(&mut *self.connection)
        .await?;
        match row {
            Some(row) => {
                let definition: MenuDefinition = Self::stored(row.try_get("definition_json")?)?;
                let gate: MenuPublishGate = Self::stored(row.try_get("gate_json")?)?;
                Ok(Some((definition, gate)))
            }
            None => Ok(None),
        }
    }

    async fn save_pending_review(
        &mut self,
        draft: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> Result<(), Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::lock(&mut *self.connection, &draft.company_id, &draft.id).await?;
        let definition_json = serde_json::to_string(draft).map_err(|_| {
            BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a valid supplementary menu definition.",
            )
        })?;
        let gate_json = serde_json::to_string(gate).map_err(|_| {
            BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a valid supplementary menu publish record.",
            )
        })?;
        sqlx::query(
            "INSERT INTO public.supplementary_menu_pending_review(company_id,menu_id,draft_version,definition_json,gate_json,actor_id,decision,created_at,updated_at) \
             VALUES ($1,$2,$3,$4::jsonb,$5::jsonb,$6,$7,floor(extract(epoch from clock_timestamp())*1000)::bigint,floor(extract(epoch from clock_timestamp())*1000)::bigint) \
             ON CONFLICT(company_id,menu_id) DO UPDATE SET draft_version=EXCLUDED.draft_version,definition_json=EXCLUDED.definition_json,gate_json=EXCLUDED.gate_json,actor_id=EXCLUDED.actor_id,decision=EXCLUDED.decision,updated_at=EXCLUDED.updated_at",
        )
        .bind(&draft.company_id)
        .bind(&draft.id)
        .bind(draft.version)
        .bind(definition_json)
        .bind(gate_json)
        .bind(gate.actor_id.as_deref())
        .bind(gate.decision.as_str())
        .execute(&mut *self.connection)
        .await?;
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
        let definition_json = serde_json::to_string(definition).map_err(|_| {
            BusinessError::invalid(
                "SUPPLEMENTARY_MENU_INPUT_INVALID",
                "Provide a valid supplementary menu definition.",
            )
        })?;
        sqlx::query(
            "INSERT INTO public.supplementary_menu_published(company_id,menu_id,version,state,definition_json,created_at,updated_at) \
             VALUES ($1,$2,$3,'published',$4::jsonb,floor(extract(epoch from clock_timestamp())*1000)::bigint,floor(extract(epoch from clock_timestamp())*1000)::bigint) \
             ON CONFLICT(company_id,menu_id) DO UPDATE SET version=EXCLUDED.version,state=EXCLUDED.state,definition_json=EXCLUDED.definition_json,updated_at=EXCLUDED.updated_at",
        )
        .bind(&definition.company_id)
        .bind(&definition.id)
        .bind(definition.version)
        .bind(definition_json)
        .execute(&mut *self.connection)
        .await?;
        sqlx::query(
            "DELETE FROM public.supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2",
        )
        .bind(&definition.company_id)
        .bind(&definition.id)
        .execute(&mut *self.connection)
        .await?;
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
        let row = sqlx::query(
            "SELECT definition_json FROM public.supplementary_menu_published WHERE company_id=$1 AND menu_id=$2",
        )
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

    async fn record_denied_gate(
        &mut self,
        gate: &MenuPublishGate,
    ) -> Result<(), Self::Error> {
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

    async fn save_draft(
        &mut self,
        draft: &MenuDraftRecord,
    ) -> Result<(), Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        Self::lock(
            &mut *self.connection,
            &draft.definition.company_id,
            &draft.definition.id,
        )
        .await?;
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

    async fn save_submission(
        &mut self,
        record: &MenuSubmissionRecord,
    ) -> Result<(), Self::Error> {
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
