use crate::application::supplementary_menu::{
    MenuDraftRecord, MenuPublishGate, SupplementaryMenuPorts,
};
use crate::domain::supplementary_menu::MenuDefinition;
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
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        Ok(())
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
            "INSERT INTO supplementary_menu_assessments(company_id,menu_id,published_version,draft_version,impact_level,reason_codes,decision,actor_id,version_in_use,gate_json,created_at) \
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
        let row = sqlx::query(
            "SELECT definition_json FROM supplementary_menu_published WHERE company_id=$1 AND menu_id=$2",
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

    async fn pending_review(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        let row = sqlx::query(
            "SELECT definition_json,gate_json FROM supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2",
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
            "INSERT INTO supplementary_menu_pending_review(company_id,menu_id,draft_version,definition_json,gate_json,actor_id,decision,created_at,updated_at) \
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
            "INSERT INTO supplementary_menu_published(company_id,menu_id,version,state,definition_json,created_at,updated_at) \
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
            "DELETE FROM supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2",
        )
        .bind(&definition.company_id)
        .bind(&definition.id)
        .execute(&mut *self.connection)
        .await?;
        Self::append_assessment(&mut *self.connection, gate).await?;
        Ok(())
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
            "INSERT INTO supplementary_menu_generation_drafts(company_id,menu_id,draft_version,definition_json,provenance_json,snapshot_id,funding,provider,model,feature,created_at) \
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
            "SELECT definition_json,provenance_json FROM supplementary_menu_generation_drafts WHERE company_id=$1 AND menu_id=$2 ORDER BY id DESC LIMIT 1",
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
}
