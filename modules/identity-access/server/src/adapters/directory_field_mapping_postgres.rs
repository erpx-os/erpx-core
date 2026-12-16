//! PostgreSQL executor for Directory field sync
//! (`directory/fields/{preview,sync}`).
//!
//! Mirrors the retained TypeScript unit (`mappedFields` in
//! `application/directory-field-mapping.ts` over the facts in
//! `adapters/directory-field-mapping.ts`): connector state and
//! verified identities load through the pinned identity control-read
//! plans, the person legal name through the People-Payroll read
//! registry, and stored values/attributes arrive as a snapshot fact
//! projected from the native user-management read (no SQL of their
//! own, exactly as the retained adapter). Planning and the preview
//! token live in `domain::directory_field_mapping`; this adapter
//! loads facts on the caller's open transaction and drives the
//! preview/sync effects through [`FieldSyncEffects`], which
//! composition implements with the already-native user-management
//! and Directory-operation commands. Company scope and
//! `iam.directory.manage` are the caller's (the retained route
//! composition authorization); the read-direction `people.manage`
//! re-check inside sync mirrors the retained application.
use crate::adapters::control_read_plan::{
    PC_DIRECTORY_FIELD_IDENTITIES, PC_DIRECTORY_FIELD_STATE, plan,
};
use crate::adapters::technology_postgres::row_value;
use crate::domain::directory_field_mapping::{
    AttributeRow, FieldIdentity, FieldState, FieldSyncActor, FieldSyncInput, PreparedFieldSync,
    StoredValues, plan_field_sync, preview_field_sync, read_values_change, require_preview_token,
    write_directory_change,
};
use crate::domain::directory_operation::DirectoryChangeInput;
use crate::domain::directory_operation_input::parse_change;
use crate::domain::user_management::UserManagementActor;
use erpx_people_payroll_server::public::native_read_sql::read_statement;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

pub type Error = PgTransactionError<BusinessError>;
pub type FieldSyncFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Stored values and attribute definitions projected from the native
/// user-management snapshot (retained `fieldFactsFromSnapshot`).
#[derive(Clone, Debug, Default)]
pub struct FieldSnapshot {
    /// Person id -> stored values fact (`target: "person"` rows).
    pub values: BTreeMap<String, StoredValues>,
    /// Attribute id -> attribute row fact.
    pub attributes: BTreeMap<String, AttributeRow>,
}

fn snapshot_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_USER_MANAGEMENT_REQUIRED",
        "The native user-management reply was invalid.",
    )
}

impl FieldSnapshot {
    /// Project one native user-management workspace reply into the
    /// two mapping read facts, mirroring `fieldFactsFromSnapshot`:
    /// every `values`/`attributes` row image is validated, attribute
    /// rows keep their definition fields (the snapshot's `canView` /
    /// `canEdit` projections are ignored here, as retained).
    pub fn from_management_snapshot(snapshot: &Value) -> Result<Self, BusinessError> {
        let data = snapshot.as_object().ok_or_else(snapshot_invalid)?;
        let values = data
            .get("values")
            .and_then(Value::as_array)
            .ok_or_else(snapshot_invalid)?;
        let attributes = data
            .get("attributes")
            .and_then(Value::as_array)
            .ok_or_else(snapshot_invalid)?;
        let mut projected_values = BTreeMap::new();
        for entry in values {
            let object = entry.as_object().ok_or_else(snapshot_invalid)?;
            let definition = object
                .get("values")
                .filter(|value| value.is_object())
                .ok_or_else(snapshot_invalid)?;
            let target = object
                .get("target")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let object_id = object
                .get("objectId")
                .and_then(Value::as_str)
                .ok_or_else(snapshot_invalid)?;
            let version = object
                .get("version")
                .and_then(Value::as_i64)
                .filter(|version| *version >= 0)
                .ok_or_else(snapshot_invalid)?;
            if target == "person" {
                projected_values.insert(
                    object_id.to_owned(),
                    StoredValues {
                        version,
                        definition: definition.clone(),
                    },
                );
            }
        }
        let mut projected_attributes = BTreeMap::new();
        for entry in attributes {
            let row = AttributeRow::parse(entry).map_err(|_| snapshot_invalid())?;
            projected_attributes.insert(row.id.clone(), row);
        }
        Ok(Self {
            values: projected_values,
            attributes: projected_attributes,
        })
    }
}

/// Native effect ports for field sync. Composition implements these
/// with the existing native user-management preview/save and
/// Directory-operation preview/submit commands; the authorize
/// re-check re-plans inside composition's authorize command unit and
/// compares the reviewed token (retained `authorizeCommand` port).
pub trait FieldSyncEffects: Send + Sync {
    fn preview_values<'a>(&'a self, change: &'a Value) -> FieldSyncFuture<'a, Value>;
    fn apply_values<'a>(
        &'a self,
        change: &'a Value,
        idempotency_key: &'a str,
        preview_token: &'a str,
    ) -> FieldSyncFuture<'a, Value>;
    fn authorize_recheck<'a>(
        &'a self,
        input: &'a FieldSyncInput,
        expected_token: &'a str,
        authorize_key: &'a str,
    ) -> FieldSyncFuture<'a, ()>;
    fn preview_directory<'a>(
        &'a self,
        change: &'a DirectoryChangeInput,
    ) -> FieldSyncFuture<'a, Value>;
    fn submit_directory<'a>(
        &'a self,
        change: &'a DirectoryChangeInput,
        preview_token: &'a str,
        idempotency_key: &'a str,
    ) -> FieldSyncFuture<'a, Value>;
}

fn field_actor(actor: &UserManagementActor) -> FieldSyncActor {
    FieldSyncActor {
        platform: actor.platform,
        role: actor.role.clone(),
        scope_kind: actor.scope_kind.clone(),
    }
}

async fn load_field_state(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    connection_id: &str,
) -> Result<Option<FieldState>, Error> {
    plan(
        PC_DIRECTORY_FIELD_STATE,
        &[json!(connection_id), json!(actor.company_id)],
    )?;
    let row = sqlx::query(
        "SELECT s.*,c.version connection_version FROM people_directory_state s JOIN iam_connections c ON c.id=s.connection_id WHERE s.connection_id=$1 AND s.company_id=$2 AND c.status='active'",
    )
    .bind(connection_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *connection)
    .await?;
    match row {
        Some(row) => FieldState::parse(&row_value(&row))
            .map(Some)
            .map_err(PgTransactionError::Business),
        None => Ok(None),
    }
}

async fn load_field_identities(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    input: &FieldSyncInput,
) -> Result<Vec<FieldIdentity>, Error> {
    plan(
        PC_DIRECTORY_FIELD_IDENTITIES,
        &[
            json!(input.connection_id),
            json!(actor.company_id),
            json!(input.person_id),
        ],
    )?;
    let rows = sqlx::query(
        "SELECT i.* FROM iam_identities i WHERE i.connection_id=$1 AND i.company_id=$2 AND i.user_id IS NOT NULL AND people_person_user($2,$3,i.user_id) AND EXISTS(SELECT 1 FROM iam_members m WHERE m.company_id=i.company_id AND m.user_id=i.user_id AND m.identity_id=i.id AND m.status='active')",
    )
    .bind(&input.connection_id)
    .bind(&actor.company_id)
    .bind(&input.person_id)
    .fetch_all(&mut *connection)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(FieldIdentity::parse(&row_value(row)).map_err(PgTransactionError::Business)?);
    }
    Ok(out)
}

async fn load_person_name(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    person_id: &str,
) -> Result<Option<String>, Error> {
    let statement = read_statement("people_payroll_rd_person_legal_name").ok_or_else(|| {
        PgTransactionError::Business(BusinessError::new(
            FailureKind::Unavailable,
            "IDENTITY_ACCESS_UNAVAILABLE",
            "The Identity Access workspace is unavailable.",
        ))
    })?;
    let sql = {
        let mut out = String::with_capacity(statement.sql.len() + 8);
        let mut index = 0usize;
        for ch in statement.sql.chars() {
            if ch == '?' {
                index += 1;
                out.push('$');
                out.push_str(&index.to_string());
            } else {
                out.push(ch);
            }
        }
        out
    };
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(person_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok(Some(row.try_get::<String, _>("legal_name")?)),
        None => Ok(None),
    }
}

/// Load the connector/person facts on the caller's transaction and
/// plan the sync (retained `plan` inside `mappedFields`).
pub async fn load_prepared_field_sync(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    input: &FieldSyncInput,
    snapshot: &FieldSnapshot,
) -> Result<PreparedFieldSync, Error> {
    let state = load_field_state(connection, actor, &input.connection_id).await?;
    let identities = load_field_identities(connection, actor, input).await?;
    let person_name = load_person_name(connection, actor, &input.person_id).await?;
    let stored = snapshot.values.get(&input.person_id);
    plan_field_sync(
        &field_actor(actor),
        input,
        state.as_ref(),
        &identities,
        person_name.as_deref(),
        stored,
        &snapshot.attributes,
    )
    .map_err(PgTransactionError::Business)
}

/// `directory/fields/preview`: plan only, no write.
pub async fn preview_mapped_fields(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    input: &FieldSyncInput,
    snapshot: &FieldSnapshot,
) -> Result<Value, Error> {
    let prepared = load_prepared_field_sync(connection, actor, input, snapshot).await?;
    Ok(preview_field_sync(&prepared))
}

fn permission_required(permission: &'static str) -> Error {
    // Retained `requirePermission` message shape interpolates the
    // permission; the static message keeps the error copyable.
    let message: &'static str = match permission {
        "people.manage" => "Your selected role cannot people.manage.",
        _ => "Your selected role cannot perform this action.",
    };
    PgTransactionError::Business(BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        message,
    ))
}

/// Drive one prepared sync through its effects (retained sync flow
/// after planning): reviewed-token gate, read-direction values
/// preview + authorize re-check + save, or write-direction Directory
/// preview + submit.
pub async fn sync_from_prepared(
    actor: &UserManagementActor,
    input: &FieldSyncInput,
    prepared: &PreparedFieldSync,
    idempotency_key: &str,
    effects: &dyn FieldSyncEffects,
) -> Result<Value, Error> {
    require_preview_token(input, &prepared.token).map_err(PgTransactionError::Business)?;
    match input.direction {
        crate::domain::directory_field_mapping::FieldDirection::Read => {
            if !actor.has("people.manage") {
                return Err(permission_required("people.manage"));
            }
            let change = read_values_change(input, prepared);
            let impact = effects
                .preview_values(&change)
                .await
                .map_err(PgTransactionError::Business)?;
            let authorize_key = format!("{idempotency_key}:authorize");
            effects
                .authorize_recheck(input, &prepared.token, &authorize_key)
                .await
                .map_err(PgTransactionError::Business)?;
            let token = impact
                .get("previewToken")
                .and_then(Value::as_str)
                .ok_or_else(|| PgTransactionError::Business(snapshot_invalid()))?;
            effects
                .apply_values(&change, idempotency_key, token)
                .await
                .map_err(PgTransactionError::Business)
        }
        crate::domain::directory_field_mapping::FieldDirection::Write => {
            let image = write_directory_change(input, prepared);
            let change = parse_change(&image).map_err(PgTransactionError::Business)?;
            let impact = effects
                .preview_directory(&change)
                .await
                .map_err(PgTransactionError::Business)?;
            let token = impact
                .get("token")
                .and_then(Value::as_str)
                .ok_or_else(|| PgTransactionError::Business(snapshot_invalid()))?
                .to_owned();
            effects
                .submit_directory(&change, &token, idempotency_key)
                .await
                .map_err(PgTransactionError::Business)
        }
    }
}

/// `directory/fields/sync`: load facts, plan, then drive the sync.
pub async fn sync_mapped_fields(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    input: &FieldSyncInput,
    snapshot: &FieldSnapshot,
    idempotency_key: &str,
    effects: &dyn FieldSyncEffects,
) -> Result<Value, Error> {
    let prepared = load_prepared_field_sync(connection, actor, input, snapshot).await?;
    sync_from_prepared(actor, input, &prepared, idempotency_key, effects).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::directory_field_mapping::{
        AttributeDef, AttributeRow, AttributeType, FieldDirection, FieldIdentity, FieldMapping,
        FieldState,
    };
    use std::sync::{Arc, Mutex};

    fn actor(permissions: &[&str]) -> UserManagementActor {
        UserManagementActor {
            user_id: "user-1".into(),
            session_id: "session-1".into(),
            holding_id: "holding-1".into(),
            company_id: "company-1".into(),
            assignment_id: "assignment-1".into(),
            scope_kind: "holding".into(),
            scope_node_id: None,
            role: "admin".into(),
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
            grantable_permissions: Vec::new(),
            platform: false,
            expires_at: 0,
        }
    }

    fn prepared_for(direction: FieldDirection) -> (FieldSyncInput, PreparedFieldSync) {
        let mut input = FieldSyncInput {
            connection_id: "conn-1".into(),
            person_id: "person-1".into(),
            direction,
            reason: "Sync reviewed fields".into(),
            preview_token: None,
        };
        let state = FieldState {
            version: 1,
            connection_version: 1,
            tested_version: 1,
            inventory: Some(json!({
                "fields": [{"name": "title", "read": true, "write": true}],
                "objects": [{"id": "ext-1", "properties": {"title": "Director"}}],
            })),
            mappings: vec![
                FieldMapping {
                    direction: FieldDirection::Read,
                    field: "title".into(),
                    attribute_id: "attr-1".into(),
                },
                FieldMapping {
                    direction: FieldDirection::Write,
                    field: "title".into(),
                    attribute_id: "attr-1".into(),
                },
            ],
        };
        let identities = vec![FieldIdentity {
            id: "identity-1".into(),
            external_id: "ext-1".into(),
        }];
        let stored = StoredValues {
            version: 2,
            definition: json!({"attr-1": "Manager"}),
        };
        let mut attributes = BTreeMap::new();
        attributes.insert(
            "attr-1".to_owned(),
            AttributeRow {
                id: "attr-1".into(),
                version: 1,
                definition: AttributeDef {
                    label: "Title".into(),
                    attr_type: AttributeType::Text,
                    required: false,
                    options: Vec::new(),
                    archived: false,
                    read_roles: Vec::new(),
                    write_roles: Vec::new(),
                    branch_override: None,
                },
            },
        );
        let prepared = plan_field_sync(
            &FieldSyncActor {
                platform: false,
                role: "admin".into(),
                scope_kind: "holding".into(),
            },
            &input,
            Some(&state),
            &identities,
            Some("Ada Lovelace"),
            Some(&stored),
            &attributes,
        )
        .unwrap();
        input.preview_token = Some(prepared.token.clone());
        (input, prepared)
    }

    #[derive(Clone, Default)]
    struct FakeEffects {
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl FieldSyncEffects for FakeEffects {
        fn preview_values<'a>(&'a self, _change: &'a Value) -> FieldSyncFuture<'a, Value> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("preview-values".into());
                Ok(json!({"previewToken": "values-token"}))
            })
        }
        fn apply_values<'a>(
            &'a self,
            _change: &'a Value,
            key: &'a str,
            token: &'a str,
        ) -> FieldSyncFuture<'a, Value> {
            Box::pin(async move {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("apply-values:{key}:{token}"));
                Ok(json!({"ok": true}))
            })
        }
        fn authorize_recheck<'a>(
            &'a self,
            _input: &'a FieldSyncInput,
            _expected_token: &'a str,
            authorize_key: &'a str,
        ) -> FieldSyncFuture<'a, ()> {
            Box::pin(async move {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("recheck:{authorize_key}"));
                Ok(())
            })
        }
        fn preview_directory<'a>(
            &'a self,
            _change: &'a DirectoryChangeInput,
        ) -> FieldSyncFuture<'a, Value> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("preview-directory".into());
                Ok(json!({"token": "directory-token"}))
            })
        }
        fn submit_directory<'a>(
            &'a self,
            _change: &'a DirectoryChangeInput,
            token: &'a str,
            key: &'a str,
        ) -> FieldSyncFuture<'a, Value> {
            Box::pin(async move {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("submit-directory:{key}:{token}"));
                Ok(json!({"status": "queued"}))
            })
        }
    }

    #[test]
    fn snapshot_projects_person_values_and_attributes() {
        let snapshot = FieldSnapshot::from_management_snapshot(&json!({
            "values": [
                {"target": "person", "objectId": "person-1", "version": 2, "values": {"attr-1": "Manager"}},
                {"target": "branch", "objectId": "branch-1", "version": 1, "values": {"attr-1": "Other"}},
            ],
            "attributes": [
                {"id": "attr-1", "version": 1, "label": "Title", "type": "text", "canView": true, "canEdit": false},
            ],
        }))
        .unwrap();
        assert_eq!(snapshot.values.len(), 1);
        assert_eq!(snapshot.values["person-1"].version, 2);
        assert_eq!(snapshot.attributes["attr-1"].definition.label, "Title");
        assert!(FieldSnapshot::from_management_snapshot(&json!({"values": {}})).is_err());
    }

    #[tokio::test]
    async fn read_sync_previews_rechecks_then_applies() {
        let (input, prepared) = prepared_for(FieldDirection::Read);
        let effects = FakeEffects::default();
        let reply = sync_from_prepared(
            &actor(&["people.manage"]),
            &input,
            &prepared,
            "key-1",
            &effects,
        )
        .await
        .unwrap();
        assert_eq!(reply, json!({"ok": true}));
        assert_eq!(
            effects.calls.lock().unwrap().as_slice(),
            [
                "preview-values",
                "recheck:key-1:authorize",
                "apply-values:key-1:values-token",
            ]
        );
    }

    #[tokio::test]
    async fn write_sync_previews_then_submits() {
        let (input, prepared) = prepared_for(FieldDirection::Write);
        let effects = FakeEffects::default();
        let reply = sync_from_prepared(&actor(&[]), &input, &prepared, "key-2", &effects)
            .await
            .unwrap();
        assert_eq!(reply, json!({"status": "queued"}));
        assert_eq!(
            effects.calls.lock().unwrap().as_slice(),
            [
                "preview-directory",
                "submit-directory:key-2:directory-token"
            ]
        );
    }

    #[tokio::test]
    async fn sync_refuses_stale_token_and_missing_people_manage() {
        let (mut input, prepared) = prepared_for(FieldDirection::Read);
        let effects = FakeEffects::default();
        input.preview_token = None;
        let error =
            sync_from_prepared(&actor(&["people.manage"]), &input, &prepared, "k", &effects)
                .await
                .unwrap_err();
        let PgTransactionError::Business(business) = error else {
            panic!("expected business error");
        };
        assert_eq!(business.code, "MAPPING_PREVIEW_CHANGED");

        let (input, prepared) = prepared_for(FieldDirection::Read);
        let error = sync_from_prepared(&actor(&[]), &input, &prepared, "k", &effects)
            .await
            .unwrap_err();
        let PgTransactionError::Business(business) = error else {
            panic!("expected business error");
        };
        assert_eq!(business.code, "PERMISSION_REQUIRED");
        assert!(effects.calls.lock().unwrap().is_empty());
    }
}
