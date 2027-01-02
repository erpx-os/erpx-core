//! PostgreSQL AI provider settings. Settings and receipts are native; key
//! sealing/opening use the deployment AES-GCM ring when configured via
//! [`PgAiProvider::new_with_credential_keys`] and fail closed otherwise.
//! Provider HTTP transport still fails closed until the composition
//! transport is bound. No plaintext credential is ever written.
use crate::providers::adapters_credential::{CredentialKeys, open_ai_key, seal_ai_key_random};
use crate::providers::application_providers::{
    AiActor, AiProviderMutation, AiProviderMutationAction, AiProviderPorts, AiUsage, GenerateKind,
    SealedCredential,
};
use crate::providers::domain_providers::{
    AiConnection, AiGeneration, AiProtocol, AiRevision, AiSelection, AuthMode, ImageMode,
    ProviderPreset, SelectionMode, ai_base_url, credential_unavailable, local_base_url,
    transport_unavailable,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::commands::{CommandEventScope, CommandJson, command_fingerprint};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};

const KEEP_CREDENTIAL_SQL: &str = "SELECT r.credential_json FROM ai_connection_revisions r \
     JOIN ai_connections c ON c.id=r.connection_id \
     WHERE r.connection_id=$1 AND r.revision=$2 AND c.company_id=$3 AND c.deleted_at IS NULL";
const OPEN_KEY_SQL: &str = "SELECT r.credential_json FROM ai_connections c \
     JOIN ai_connection_revisions r ON r.connection_id=c.id AND r.revision=c.draft_revision \
     WHERE c.id=$1 AND c.company_id=$2 AND c.deleted_at IS NULL AND c.disabled=0";
const REVISION_SQL: &str = "SELECT r.connection_id,r.revision,r.base_url,r.auth_mode,r.provider_preset,\
     r.text_protocol,r.image_protocol,r.text_model,r.image_model,r.text_verified,r.image_verified,\
     r.tested_at,r.test_error,r.credential_json IS NOT NULL has_credential \
     FROM ai_connection_revisions r JOIN ai_connections c ON c.id=r.connection_id \
     WHERE r.connection_id=$1 AND r.revision=$2 AND c.company_id=$3 AND c.deleted_at IS NULL";
const TEST_REVISION_SQL: &str = "UPDATE ai_connection_revisions SET tested_at=$1,text_verified=$2,image_verified=$3,test_error=$4 \
     WHERE connection_id=$5 AND revision=$6 \
     AND EXISTS(SELECT 1 FROM ai_connections c WHERE c.id=ai_connection_revisions.connection_id AND c.company_id=$7 AND c.deleted_at IS NULL)";
const OWNED_CONNECTION_SQL: &str = "SELECT EXISTS(SELECT 1 FROM ai_connections \
     WHERE id=$1 AND company_id=$2 AND deleted_at IS NULL AND disabled=0)";

pub type AiProviderError = PgTransactionError<BusinessError>;

fn conflict() -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "CONFLICT", "The record changed.")
}

fn authority_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "AI_AUTHORITY_CHANGED",
        "Your current AI administration authority is unavailable.",
    )
}

fn statement_error(error: sqlx::Error) -> AiProviderError {
    match error
        .as_database_error()
        .and_then(|error| error.code())
        .as_deref()
    {
        Some("23502" | "23503" | "23505" | "23514") => conflict().into(),
        _ => PgTransactionError::Persistence(PersistenceError::from(error)),
    }
}

fn parse_auth(value: &str) -> AuthMode {
    if value == "none" {
        AuthMode::None
    } else {
        AuthMode::Bearer
    }
}

fn parse_preset(value: &str) -> ProviderPreset {
    ProviderPreset::parse(value).unwrap_or(ProviderPreset::Custom)
}

fn canonical_base_url(preset: ProviderPreset, value: &str) -> String {
    let result = if preset == ProviderPreset::Local {
        local_base_url(value)
    } else {
        ai_base_url(value)
    };
    result.unwrap_or_else(|_| value.to_owned())
}

fn parse_protocol(value: &str) -> AiProtocol {
    match value {
        "responses" => AiProtocol::Responses,
        "messages" => AiProtocol::Messages,
        _ => AiProtocol::ChatCompletions,
    }
}

fn parse_selection(value: &str) -> SelectionMode {
    SelectionMode::parse(value).unwrap_or(SelectionMode::Disabled)
}

fn parse_image_mode(value: &str) -> ImageMode {
    ImageMode::parse(value).unwrap_or(ImageMode::Default)
}

pub struct PgAiProvider<'c> {
    connection: &'c mut PgConnection,
    actor: &'c AiActor,
    now: i64,
    credential_keys: Option<CredentialKeys>,
}

impl<'c> PgAiProvider<'c> {
    pub fn new(connection: &'c mut PgConnection, actor: &'c AiActor, now: i64) -> Self {
        Self {
            connection,
            actor,
            now,
            credential_keys: None,
        }
    }

    /// Credential-capable constructor: seal/open use the deployment ring
    /// with AAD `{companyId}:{connectionId}`, as retained.
    pub fn new_with_credential_keys(
        connection: &'c mut PgConnection,
        actor: &'c AiActor,
        now: i64,
        credential_keys: CredentialKeys,
    ) -> Self {
        Self {
            connection,
            actor,
            now,
            credential_keys: Some(credential_keys),
        }
    }

    async fn require_transaction(connection: &mut PgConnection) -> Result<(), AiProviderError> {
        if !connection.is_in_transaction() {
            return Err(PersistenceError::new("AI_COMMAND_TRANSACTION_REQUIRED").into());
        }
        Ok(())
    }

    async fn lock_connection(&mut self, id: &str) -> Result<AiConnection, AiProviderError> {
        let row = sqlx::query(
            "SELECT id,company_id,name,version,draft_revision,active_revision,disabled \
             FROM ai_connections WHERE id=$1 AND company_id=$2 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(id)
        .bind(self.actor.company_id())
        .fetch_optional(&mut *self.connection)
        .await?;
        let Some(row) = row else {
            return Err(crate::providers::domain_providers::connection_not_found().into());
        };
        Ok(AiConnection {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            name: row.try_get("name")?,
            version: row.try_get("version")?,
            draft_revision: row.try_get("draft_revision")?,
            active_revision: row.try_get("active_revision")?,
            disabled: row.try_get::<i64, _>("disabled")? != 0,
        })
    }

    async fn insert_receipt(
        &mut self,
        mutation: &AiProviderMutation,
        result: &Value,
    ) -> Result<(), AiProviderError> {
        let digest = command_fingerprint(
            &self.actor.command,
            mutation.common.operation,
            &mutation.common.record_id,
            &mutation.common.input,
        )?;
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(&mutation.common.key)
        .bind(mutation.common.operation)
        .bind(self.actor.user_id())
        .bind(digest)
        .bind(&mutation.common.record_id)
        .bind(result.to_string())
        .bind(mutation.common.now)
        .bind(self.actor.command.receipt_authority()?.as_str())
        .execute(&mut *self.connection)
        .await
        .map_err(statement_error)?;
        Ok(())
    }
}

impl AiProviderPorts for PgAiProvider<'_> {
    type Error = AiProviderError;

    fn actor(&self) -> &AiActor {
        self.actor
    }

    fn now(&self) -> i64 {
        self.now
    }

    async fn authorize(&mut self, owner_only: bool) -> Result<(), Self::Error> {
        if owner_only {
            self.actor.require_owner()?;
        } else {
            self.actor.require_admin()?;
        }
        let current: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.company_id=$3 \
             AND iam_assignment_active(g.id,$4) AND iam_principal_active(g.user_id,g.company_id,$4))",
        )
        .bind(self.actor.command.assignment_id.as_str())
        .bind(self.actor.user_id())
        .bind(self.actor.company_id())
        .bind(self.now)
        .fetch_one(&mut *self.connection)
        .await?;
        if !current {
            return Err(authority_changed().into());
        }
        Ok(())
    }

    async fn replay(
        &mut self,
        key: &str,
        operation: &str,
        record_id: &str,
        input: &CommandJson,
    ) -> Result<Option<Value>, Self::Error> {
        let row = sqlx::query(
            "SELECT operation,request_hash,result_json FROM command_receipts WHERE command_id=$1 AND actor_id=$2",
        )
        .bind(key)
        .bind(self.actor.user_id())
        .fetch_optional(&mut *self.connection)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let saved_operation: String = row.try_get("operation")?;
        let saved_hash: String = row.try_get("request_hash")?;
        let digest = command_fingerprint(&self.actor.command, operation, record_id, input)?;
        if saved_operation != operation || saved_hash != digest {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "This command key belongs to a different request.",
            )
            .into());
        }
        let result: Option<String> = row.try_get("result_json")?;
        let Some(result) = result else {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "AI_COMMAND_RESULT_UNAVAILABLE",
                "The retained AI command result is unavailable.",
            )
            .into());
        };
        Ok(Some(serde_json::from_str::<Value>(&result).map_err(
            |_| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "AI_COMMAND_RESULT_UNAVAILABLE",
                    "The retained AI command result is unavailable.",
                )
            },
        )?))
    }

    async fn connections(&mut self) -> Result<Vec<AiConnection>, Self::Error> {
        let rows = sqlx::query(
            "SELECT id,company_id,name,version,draft_revision,active_revision,disabled \
             FROM ai_connections WHERE company_id=$1 AND deleted_at IS NULL ORDER BY created_at,id",
        )
        .bind(self.actor.company_id())
        .fetch_all(&mut *self.connection)
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok(AiConnection {
                    id: row.try_get("id")?,
                    company_id: row.try_get("company_id")?,
                    name: row.try_get("name")?,
                    version: row.try_get("version")?,
                    draft_revision: row.try_get("draft_revision")?,
                    active_revision: row.try_get("active_revision")?,
                    disabled: row.try_get::<i64, _>("disabled")? != 0,
                })
            })
            .collect()
    }

    async fn connection(&mut self, id: &str) -> Result<Option<AiConnection>, Self::Error> {
        let row = sqlx::query(
            "SELECT id,company_id,name,version,draft_revision,active_revision,disabled \
             FROM ai_connections WHERE id=$1 AND company_id=$2 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(self.actor.company_id())
        .fetch_optional(&mut *self.connection)
        .await?;
        match row {
            Some(row) => Ok(Some(AiConnection {
                id: row.try_get("id")?,
                company_id: row.try_get("company_id")?,
                name: row.try_get("name")?,
                version: row.try_get("version")?,
                draft_revision: row.try_get("draft_revision")?,
                active_revision: row.try_get("active_revision")?,
                disabled: row.try_get::<i64, _>("disabled")? != 0,
            })),
            None => Ok(None),
        }
    }

    async fn revision(
        &mut self,
        connection: &AiConnection,
        active: bool,
    ) -> Result<Option<AiRevision>, Self::Error> {
        let revision = if active {
            connection.active_revision
        } else {
            Some(connection.draft_revision)
        };
        let Some(revision) = revision else {
            return Ok(None);
        };
        if connection.company_id.as_str() != self.actor.company_id() {
            return Ok(None);
        }
        let row = sqlx::query(REVISION_SQL)
            .bind(&connection.id)
            .bind(revision)
            .bind(self.actor.company_id())
        .fetch_optional(&mut *self.connection)
        .await?;
        match row {
            Some(row) => {
                let provider_preset = parse_preset(
                    row.try_get::<String, _>("provider_preset")?.as_str(),
                );
                let base_url = canonical_base_url(
                    provider_preset,
                    &row.try_get::<String, _>("base_url")?,
                );
                Ok(Some(AiRevision {
                    connection_id: row.try_get("connection_id")?,
                    revision: row.try_get("revision")?,
                    base_url,
                    auth_mode: parse_auth(row.try_get::<String, _>("auth_mode")?.as_str()),
                    provider_preset,
                    text_protocol: parse_protocol(
                        row.try_get::<String, _>("text_protocol")?.as_str(),
                    ),
                    image_protocol: parse_protocol(
                        row.try_get::<String, _>("image_protocol")?.as_str(),
                    ),
                    text_model: row.try_get("text_model")?,
                    image_model: row.try_get("image_model")?,
                    text_verified: row.try_get::<i64, _>("text_verified")? != 0,
                    image_verified: row.try_get::<i64, _>("image_verified")? != 0,
                    tested_at: row.try_get("tested_at")?,
                    test_error: row.try_get("test_error")?,
                    has_credential: row.try_get("has_credential")?,
                }))
            }
            None => Ok(None),
        }
    }

    async fn selection(&mut self) -> Result<Option<AiSelection>, Self::Error> {
        let row = sqlx::query(
            "SELECT company_id,version,mode,text_connection_id,image_connection_id,image_mode,home_ai_name \
             FROM ai_company_settings WHERE company_id=$1",
        )
        .bind(self.actor.company_id())
        .fetch_optional(&mut *self.connection)
        .await?;
        match row {
            Some(row) => Ok(Some(AiSelection {
                company_id: row.try_get("company_id")?,
                version: row.try_get("version")?,
                mode: parse_selection(row.try_get::<String, _>("mode")?.as_str()),
                text_connection_id: row.try_get("text_connection_id")?,
                image_connection_id: row.try_get("image_connection_id")?,
                image_mode: parse_image_mode(row.try_get::<String, _>("image_mode")?.as_str()),
                home_ai_name: row.try_get("home_ai_name")?,
            })),
            None => Ok(None),
        }
    }

    async fn usage(&mut self, since: i64) -> Result<Vec<AiUsage>, Self::Error> {
        let rows = sqlx::query(
            "SELECT connection_id,model,COUNT(*) requests,SUM(input_tokens)::bigint input_tokens,\
             SUM(output_tokens)::bigint output_tokens,\
             SUM(CASE WHEN status='failed' THEN 1 ELSE 0 END)::bigint failures \
             FROM ai_provider_usage WHERE company_id=$1 AND created_at>=$2 \
             GROUP BY connection_id,model",
        )
        .bind(self.actor.company_id())
        .bind(since)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok(AiUsage {
                    connection_id: row.try_get("connection_id")?,
                    model: row.try_get("model")?,
                    requests: row.try_get("requests")?,
                    input_tokens: row.try_get("input_tokens")?,
                    output_tokens: row.try_get("output_tokens")?,
                    failures: row.try_get("failures")?,
                })
            })
            .collect()
    }

    async fn seal_key(&mut self, connection_id: &str, key: &str) -> Result<String, Self::Error> {
        let Some(keys) = self.credential_keys.as_ref() else {
            return Err(credential_unavailable().into());
        };
        seal_ai_key_random(keys, self.actor.company_id(), connection_id, key)
            .map_err(Into::into)
    }

    async fn open_key(&mut self, connection_id: &str) -> Result<Option<String>, Self::Error> {
        let Some(keys) = self.credential_keys.clone() else {
            return Err(credential_unavailable().into());
        };
        let sealed: Option<Option<String>> = sqlx::query_scalar(OPEN_KEY_SQL)
        .bind(connection_id)
        .bind(self.actor.company_id())
        .fetch_optional(&mut *self.connection)
        .await
        .map_err(statement_error)?;
        let Some(Some(sealed)) = sealed else {
            return Ok(None);
        };
        open_ai_key(&keys, self.actor.company_id(), connection_id, &sealed)
            .map(Some)
            .map_err(Into::into)
    }

    async fn generate(
        &mut self,
        _connection: &AiConnection,
        _revision: &AiRevision,
        _kind: GenerateKind,
    ) -> Result<AiGeneration, Self::Error> {
        Err(transport_unavailable().into())
    }

    async fn request_models(
        &mut self,
        _base_url: &str,
        _api_key: Option<&str>,
    ) -> Result<Vec<String>, Self::Error> {
        Err(transport_unavailable().into())
    }

    async fn commit(
        &mut self,
        mutation: &AiProviderMutation,
        result: &Value,
    ) -> Result<(), Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        sqlx::query(
            "SELECT id FROM organization_nodes WHERE id=$1 AND kind='company' AND status='active' FOR UPDATE",
        )
        .bind(self.actor.company_id())
        .execute(&mut *self.connection)
        .await?;
        self.insert_receipt(mutation, result).await?;
        let company = self.actor.company_id().to_owned();
        let now = mutation.common.now;
        match &mutation.action {
            AiProviderMutationAction::Save {
                input,
                previous,
                existing,
                sealed_credential,
            } => {
                let record_id = &mutation.common.record_id;
                let draft_revision = match existing {
                    Some(row) => {
                        let locked = self.lock_connection(&row.id).await?;
                        if locked.version != input.expected_version {
                            return Err(conflict().into());
                        }
                        locked.draft_revision + 1
                    }
                    None => 1,
                };
                let credential = match sealed_credential {
                    SealedCredential::Replace(value) => Some(value.clone()),
                    SealedCredential::Clear => None,
                    SealedCredential::Keep => {
                        let from_revision: Option<String> = sqlx::query_scalar(KEEP_CREDENTIAL_SQL)
                            .bind(record_id)
                            .bind(previous.as_ref().map(|revision| revision.revision))
                            .bind(&company)
                        .fetch_optional(&mut *self.connection)
                        .await?
                        .flatten();
                        from_revision
                    }
                };
                match existing {
                    Some(row) => {
                        sqlx::query(
                            "UPDATE ai_connections SET name=$1,version=version+1,draft_revision=draft_revision+1,updated_at=$2 \
                             WHERE id=$3 AND company_id=$4 AND version=$5",
                        )
                        .bind(&input.name)
                        .bind(now)
                        .bind(&row.id)
                        .bind(&company)
                        .bind(input.expected_version)
                        .execute(&mut *self.connection)
                        .await
                        .map_err(statement_error)?;
                    }
                    None => {
                        sqlx::query(
                            "INSERT INTO ai_connections(id,company_id,name,version,draft_revision,active_revision,disabled,created_by,created_at,updated_at) \
                             VALUES($1,$2,$3,1,1,NULL,0,$4,$5,$5)",
                        )
                        .bind(record_id)
                        .bind(&company)
                        .bind(&input.name)
                        .bind(self.actor.user_id())
                        .bind(now)
                        .execute(&mut *self.connection)
                        .await
                        .map_err(statement_error)?;
                    }
                }
                sqlx::query(
                    "INSERT INTO ai_connection_revisions(connection_id,revision,base_url,auth_mode,credential_json,text_model,image_model,created_by,created_at,provider_preset,text_protocol,image_protocol) \
                     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
                )
                .bind(record_id)
                .bind(draft_revision)
                .bind(&input.base_url)
                .bind(input.auth_mode.as_str())
                .bind(credential)
                .bind(&input.text_model)
                .bind(if input.image_model.is_empty() {
                    None
                } else {
                    Some(input.image_model.clone())
                })
                .bind(self.actor.user_id())
                .bind(now)
                .bind(input.provider_preset.as_str())
                .bind(input.text_protocol().as_str())
                .bind(input.image_protocol().as_str())
                .execute(&mut *self.connection)
                .await
                .map_err(statement_error)?;
            }
            AiProviderMutationAction::Test {
                connection_id,
                revision,
                expected_version,
                text_verified,
                image_verified,
                error,
            } => {
                let locked = self.lock_connection(connection_id).await?;
                if locked.version != *expected_version {
                    return Err(conflict().into());
                }
                let changed = sqlx::query(TEST_REVISION_SQL)
                .bind(now)
                .bind(i64::from(*text_verified))
                .bind(i64::from(*image_verified))
                .bind(error)
                .bind(connection_id)
                .bind(revision.revision)
                .bind(&company)
                .execute(&mut *self.connection)
                .await
                .map_err(statement_error)?;
                if changed.rows_affected() != 1 {
                    return Err(conflict().into());
                }
                sqlx::query(
                    "UPDATE ai_connections SET version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4",
                )
                .bind(now)
                .bind(connection_id)
                .bind(&company)
                .bind(expected_version)
                .execute(&mut *self.connection)
                .await
                .map_err(statement_error)?;
            }
            AiProviderMutationAction::Activate {
                connection_id,
                expected_version,
            } => {
                let changed = sqlx::query(
                    "UPDATE ai_connections SET active_revision=draft_revision,disabled=0,version=version+1,updated_at=$1 \
                     WHERE id=$2 AND company_id=$3 AND version=$4",
                )
                .bind(now)
                .bind(connection_id)
                .bind(&company)
                .bind(expected_version)
                .execute(&mut *self.connection)
                .await
                .map_err(statement_error)?;
                if changed.rows_affected() != 1 {
                    return Err(conflict().into());
                }
            }
            AiProviderMutationAction::Disable {
                connection_id,
                expected_version,
                disable_uses,
                remove,
            } => {
                let settings = sqlx::query(
                    "SELECT version FROM ai_company_settings WHERE company_id=$1 FOR UPDATE",
                )
                .bind(&company)
                .fetch_optional(&mut *self.connection)
                .await?;
                let settings_version = settings
                    .as_ref()
                    .map(|row| row.try_get::<i64, _>("version"))
                    .transpose()?
                    .unwrap_or(0);
                if *disable_uses {
                    let changed = sqlx::query(
                        "UPDATE ai_company_settings SET \
                         mode=CASE WHEN text_connection_id=$1 THEN 'disabled' ELSE mode END,\
                         image_mode=CASE WHEN image_connection_id=$1 THEN 'disabled' ELSE image_mode END,\
                         version=version+1,updated_by=$2,updated_at=$3 WHERE company_id=$4 AND version=$5",
                    )
                    .bind(connection_id)
                    .bind(self.actor.user_id())
                    .bind(now)
                    .bind(&company)
                    .bind(settings_version)
                    .execute(&mut *self.connection)
                    .await
                    .map_err(statement_error)?;
                    if changed.rows_affected() != 1 {
                        return Err(conflict().into());
                    }
                }
                let changed = sqlx::query(
                    "UPDATE ai_connections SET disabled=1,deleted_at=$1,version=version+1,updated_at=$2 \
                     WHERE id=$3 AND company_id=$4 AND version=$5",
                )
                .bind(if *remove { Some(now) } else { None })
                .bind(now)
                .bind(connection_id)
                .bind(&company)
                .bind(expected_version)
                .execute(&mut *self.connection)
                .await
                .map_err(statement_error)?;
                if changed.rows_affected() != 1 {
                    return Err(conflict().into());
                }
                if *remove {
                    sqlx::query(
                        "UPDATE ai_connection_revisions SET credential_json=NULL WHERE connection_id=$1 \
                         AND EXISTS(SELECT 1 FROM ai_connections c WHERE c.id=ai_connection_revisions.connection_id AND c.company_id=$2)",
                    )
                    .bind(connection_id)
                    .bind(&company)
                    .execute(&mut *self.connection)
                    .await
                    .map_err(statement_error)?;
                }
            }
            AiProviderMutationAction::Select {
                input,
                current_name,
            } => {
                let row = sqlx::query(
                    "SELECT version FROM ai_company_settings WHERE company_id=$1 FOR UPDATE",
                )
                .bind(&company)
                .fetch_optional(&mut *self.connection)
                .await?;
                let current_version = row
                    .as_ref()
                    .map(|row| row.try_get::<i64, _>("version"))
                    .transpose()?
                    .unwrap_or(0);
                if current_version != input.expected_version {
                    return Err(conflict().into());
                }
                for connection_id in [
                    input.text_connection_id.as_deref(),
                    input.image_connection_id.as_deref(),
                ] {
                    if let Some(connection_id) = connection_id {
                        let owned: bool = sqlx::query_scalar(OWNED_CONNECTION_SQL)
                            .bind(connection_id)
                            .bind(&company)
                            .fetch_one(&mut *self.connection)
                            .await?;
                        if !owned {
                            return Err(
                                crate::providers::domain_providers::connection_not_found().into(),
                            );
                        }
                    }
                }
                let next = input.expected_version + 1;
                let home_name = input
                    .home_ai_name
                    .as_deref()
                    .unwrap_or(current_name.as_str());
                if home_name != current_name {
                    sqlx::query(
                        "INSERT INTO ai_home_name_history(company_id,name) VALUES($1,$2) ON CONFLICT DO NOTHING",
                    )
                    .bind(&company)
                    .bind(home_name)
                    .execute(&mut *self.connection)
                    .await
                    .map_err(statement_error)?;
                }
                sqlx::query(
                    "INSERT INTO ai_company_settings(company_id,version,mode,text_connection_id,image_connection_id,image_mode,updated_by,updated_at,home_ai_name) \
                     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) \
                     ON CONFLICT(company_id) DO UPDATE SET version=excluded.version,mode=excluded.mode,\
                     text_connection_id=excluded.text_connection_id,image_connection_id=excluded.image_connection_id,\
                     image_mode=excluded.image_mode,updated_by=excluded.updated_by,updated_at=excluded.updated_at,\
                     home_ai_name=excluded.home_ai_name",
                )
                .bind(&company)
                .bind(next)
                .bind(input.mode.as_str())
                .bind(input.text_connection_id.as_deref())
                .bind(input.image_connection_id.as_deref())
                .bind(input.image_mode.as_str())
                .bind(self.actor.user_id())
                .bind(now)
                .bind(home_name)
                .execute(&mut *self.connection)
                .await
                .map_err(statement_error)?;
            }
        }
        insert_audit_and_outbox(&mut *self.connection, self.actor, mutation, result, now).await
    }
}

async fn insert_audit_and_outbox(
    connection: &mut PgConnection,
    actor: &AiActor,
    mutation: &AiProviderMutation,
    result: &Value,
    now: i64,
) -> Result<(), AiProviderError> {
    let operation = mutation.common.operation;
    let record_type = operation.split('.').take(2).collect::<Vec<_>>().join("_");
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$4,$8,(SELECT authority_json FROM command_receipts WHERE command_id=$1))",
    )
    .bind(&mutation.common.key)
    .bind(actor.user_id())
    .bind(actor.command.assignment_id.as_str())
    .bind(operation)
    .bind(&record_type)
    .bind(&mutation.common.record_id)
    .bind(mutation.common.version)
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(statement_error)?;
    let state = result
        .get("state")
        .and_then(Value::as_str)
        .or_else(|| result.get("status").and_then(Value::as_str));
    let scope = CommandEventScope::from(&actor.command);
    let payload = actor.command.outbox_payload(
        &mutation.common.record_id,
        mutation.common.version,
        state,
        &scope,
    )?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(&mutation.common.key)
    .bind(operation)
    .bind(&record_type)
    .bind(&mutation.common.record_id)
    .bind(mutation.common.version)
    .bind(payload.as_str())
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(statement_error)?;
    Ok(())
}

/// Read the public display name shown on AI replies in an authorized Company.
pub async fn social_ai_display_name(
    connection: &mut PgConnection,
    company: &erpx_platform_shared_server::public::CompanyId,
) -> Result<String, erpx_platform_runtime_server::public::postgres::PgTransactionError<BusinessError>> {
    let name = sqlx::query_scalar("SELECT home_ai_name FROM ai_company_settings WHERE company_id=$1")
        .bind(company.as_str())
        .fetch_optional(connection)
        .await?;
    Ok(name.unwrap_or_else(|| crate::providers::domain_providers::DEFAULT_AI_NAME.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::{
        KEEP_CREDENTIAL_SQL, OPEN_KEY_SQL, OWNED_CONNECTION_SQL, REVISION_SQL, TEST_REVISION_SQL,
        canonical_base_url,
    };
    use crate::providers::domain_providers::{ProviderPreset, ai_base_url, local_base_url};

    #[test]
    fn revision_lookup_is_scoped_to_actor_company() {
        assert!(REVISION_SQL.contains("c.company_id=$3"));
        assert!(REVISION_SQL.contains("c.deleted_at IS NULL"));
    }

    #[test]
    fn open_key_refuses_other_company_and_revoked_connection() {
        assert!(OPEN_KEY_SQL.contains("c.company_id=$2"));
        assert!(OPEN_KEY_SQL.contains("c.deleted_at IS NULL"));
        assert!(OPEN_KEY_SQL.contains("c.disabled=0"));
    }

    #[test]
    fn kept_credential_copy_is_scoped_to_actor_company() {
        assert!(KEEP_CREDENTIAL_SQL.contains("c.company_id=$3"));
        assert!(KEEP_CREDENTIAL_SQL.contains("c.deleted_at IS NULL"));
    }

    #[test]
    fn test_update_is_scoped_to_actor_company() {
        assert!(TEST_REVISION_SQL.contains("c.company_id=$7"));
        assert!(TEST_REVISION_SQL.contains("c.deleted_at IS NULL"));
    }

    #[test]
    fn selection_ids_must_be_owned_by_actor_company() {
        assert!(OWNED_CONNECTION_SQL.contains("id=$1 AND company_id=$2"));
        assert!(OWNED_CONNECTION_SQL.contains("deleted_at IS NULL"));
        assert!(OWNED_CONNECTION_SQL.contains("disabled=0"));
    }

    #[test]
    fn stored_base_url_matches_canonical_input_for_credential_reuse() {
        assert_eq!(
            canonical_base_url(ProviderPreset::Custom, "https://API.Provider.COM/v1/"),
            ai_base_url("https://api.provider.com/v1").unwrap()
        );
        assert_eq!(
            canonical_base_url(ProviderPreset::Local, "http://LOCALHOST:11434/v1"),
            local_base_url("http://localhost:11434/v1").unwrap()
        );
        assert_ne!(
            canonical_base_url(ProviderPreset::Custom, "https://API.Provider.COM/v2"),
            ai_base_url("https://api.provider.com/v1").unwrap()
        );
        assert_ne!(
            canonical_base_url(ProviderPreset::Local, "http://LOCALHOST:11435/v1"),
            local_base_url("http://localhost:11434/v1").unwrap()
        );
    }

    #[test]
    fn invalid_stored_base_url_falls_back_raw() {
        for stored in [
            "https://api.provider.com/v1/../v2",
            "https://api.provider.com/%2e%2e/v1",
            "https://api.provider.com\\v1",
            "https://api%2eprovider.com/v1",
        ] {
            assert_eq!(canonical_base_url(ProviderPreset::Custom, stored), stored);
            assert!(ai_base_url(stored).is_err(), "{stored}");
        }
        assert_eq!(
            canonical_base_url(ProviderPreset::Local, "http://LOCALHOST:11434/../v1"),
            "http://LOCALHOST:11434/../v1"
        );
    }
}
