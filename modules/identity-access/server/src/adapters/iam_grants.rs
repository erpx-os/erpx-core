//! Identity-owned IAM grant policy: exact Rust port of the
//! retained `validateIamGrant` / `insertIamGrant`
//! (`application/iam-grants.ts` over `iam-grant-transaction.ts`).
//!
//! Every read executes the registered control plan verbatim
//! (`control_read_plan` SQL constants: same-person, parent lock
//! company/platform, assignment-active, reviewer expiry
//! company/platform, parent grantable, target member, published
//! role, scope node, module permissions); inserts execute the
//! generated identity writes `w_iam_grant_insert_nodes` /
//! `w_4c188dafc6ad` verbatim. No SQL is retyped here.
//!
//! `grantInput` zod strictness is reproduced in
//! [`parse_iam_grant_input`]: identifiers are 1..=180 chars,
//! `scopeKind` is the four-value enum, `scopeNodeId` nullable
//! identifier (default null), `validUntil` positive-int
//! (default 0 only when absent — an explicit 0 fails, exactly
//! as zod `.positive().default(0)`), `expectedRoleRevision`
//! optional positive int, `reason` trimmed 3..=1000 (stored
//! trimmed). Divergence: zod throws `ZodError` for malformed
//! shapes; this port returns a typed `IAM_GRANT_INPUT_INVALID`
//! `InvalidInput` business error instead. Unknown keys are
//! stripped exactly as zod's object default.
//!
//! Validation order and failures are retained exactly (403
//! `SELF_ACCESS_CHANGE`; 409 `PARENT_EXPIRED` /
//! `PARENT_ROLE_UNAVAILABLE` / `ROLE_UNAVAILABLE` / `ROLE_CHANGED`
//! / `SCOPE_UNAVAILABLE`; 422 `EXPIRY_INVALID`; 403
//! `DIRECTORY_IDENTITY_REVIEW_REQUIRED` / `IDENTITY_INACTIVE` /
//! `DELEGATION_EXCEEDED` / `SCOPE_FORBIDDEN`), including the
//! `validUntil == 0` normalization to
//! `min(now + 90d, parent.valid_until, reviewer.valid_until)`
//! and the `expectedRoleRevision` stamping before the delegation
//! and scope checks. Insert derives modules exactly as retained
//! (holding_owner: catalog `module.*` entries; otherwise the
//! role's module permissions) and writes through the platform or
//! company generated insert by `actor.platform`.
//!
//! This is deliberately distinct from the people-grants
//! preview/apply surface (`people_grants`): that flow validates
//! a reviewed snapshot under a preview token and must not be
//! substituted for this parent-lock/delegation policy.
use super::control_read_plan::{
    SQL_ASSIGNMENT_ACTIVE_QUERY, SQL_GRANT_MODULE_PERMISSIONS, SQL_GRANT_PARENT_GRANTABLE,
    SQL_GRANT_PARENT_LOCK_COMPANY, SQL_GRANT_PARENT_LOCK_PLATFORM, SQL_GRANT_SCOPE_NODE,
    SQL_GRANT_TARGET_MEMBER, SQL_PUBLISHED_ROLE_GRANT, SQL_SAME_PERSON_QUERY,
    SQL_TRANSACTION_ASSIGNMENT_COMPANY, SQL_TRANSACTION_ASSIGNMENT_PLATFORM,
};
use super::identity_write_generated::generated_sql;
use super::permission_catalog::permission_catalog;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sqlx::{PgConnection, Row};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Contract version of this port.
pub const CONTRACT_VERSION: &str = "identity-access.iam-grants.v1";

/// The IAM actor facts grant validation binds (the retained
/// `IamActor` subset the policy reads): identity, selected
/// assignment, company/branch scope, platform flag, and the
/// projected delegated-grantable permissions
/// (`actor.iam.grantablePermissions`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IamGrantActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub platform: bool,
    pub grantable_permissions: Vec<String>,
}

/// The validated grant shape (retained `grantInput` output).
/// `valid_until == 0` is the absent-value sentinel validation
/// normalizes; `expected_role_revision` is stamped by
/// validation exactly as retained.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IamGrantInput {
    pub user_id: String,
    pub role_id: String,
    pub expected_role_revision: Option<i64>,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub valid_until: i64,
    pub reason: String,
}

/// The published role row validation returns (retained role fact
/// subset the policy and insert module derivation consume).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IamGrantRoleFact {
    pub published_revision: i64,
    pub permissions_json: Vec<String>,
    pub grantable_json: Vec<String>,
    pub scopes_json: Vec<String>,
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn invalid_input(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "IAM_GRANT_INPUT_INVALID",
        message,
    )
}

fn identifier(value: &Value, field: &'static str) -> TxResult<String> {
    let text = value.as_str().unwrap_or_default();
    if text.is_empty() || text.chars().count() > 180 {
        return Err(invalid_input(match field {
            "userId" => "Invalid IAM grant: userId must be a 1 to 180 character identifier.",
            "roleId" => "Invalid IAM grant: roleId must be a 1 to 180 character identifier.",
            _ => "Invalid IAM grant: scopeNodeId must be a 1 to 180 character identifier.",
        })
        .into());
    }
    Ok(text.to_owned())
}

/// Zod-equivalent `grantInput.parse` (see module docs for the
/// one documented divergence).
pub fn parse_iam_grant_input(definition: &Value) -> TxResult<IamGrantInput> {
    let Some(object) = definition.as_object() else {
        return Err(invalid_input("Invalid IAM grant: definition must be an object.").into());
    };
    let user_id = identifier(
        object
            .get("userId")
            .cloned()
            .as_ref()
            .unwrap_or(&Value::Null),
        "userId",
    )?;
    let role_id = identifier(
        object
            .get("roleId")
            .cloned()
            .as_ref()
            .unwrap_or(&Value::Null),
        "roleId",
    )?;
    let expected_role_revision = match object.get("expectedRoleRevision") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let revision = value.as_i64().filter(|v| *v > 0).ok_or_else(|| {
                PgTransactionError::from(invalid_input(
                    "Invalid IAM grant: expectedRoleRevision must be a positive integer.",
                ))
            })?;
            Some(revision)
        }
    };
    let scope_kind = object
        .get("scopeKind")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !matches!(scope_kind, "holding" | "branch" | "department" | "platform") {
        return Err(invalid_input(
            "Invalid IAM grant: scopeKind must be holding, branch, department or platform.",
        )
        .into());
    }
    let scope_node_id = match object.get("scopeNodeId") {
        None | Some(Value::Null) => None,
        Some(value) => Some(identifier(value, "scopeNodeId")?),
    };
    let valid_until = match object.get("validUntil") {
        None => 0,
        Some(value) => value.as_i64().filter(|v| *v > 0).ok_or_else(|| {
            PgTransactionError::from(invalid_input(
                "Invalid IAM grant: validUntil must be a positive integer.",
            ))
        })?,
    };
    let reason_raw = object
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let reason = reason_raw.trim().to_owned();
    if reason.chars().count() < 3 || reason.chars().count() > 1000 {
        return Err(invalid_input(
            "Invalid IAM grant: reason must be 3 to 1000 characters after trimming.",
        )
        .into());
    }
    Ok(IamGrantInput {
        user_id,
        role_id,
        expected_role_revision,
        scope_kind: scope_kind.to_owned(),
        scope_node_id,
        valid_until,
        reason,
    })
}

fn json_string_array(row: &sqlx::postgres::PgRow, name: &str) -> TxResult<Vec<String>> {
    if let Ok(value) = row.try_get::<Value, _>(name) {
        return Ok(value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default());
    }
    let text: String = row.try_get(name)?;
    let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    Ok(parsed
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default())
}

fn text_of(row: &sqlx::postgres::PgRow, name: &str) -> String {
    row.try_get::<String, _>(name).unwrap_or_default()
}

struct ParentFact {
    role: String,
    company_id: String,
    scope_kind: String,
    scope_node_id: Option<String>,
    valid_until: i64,
}

/// Retained `validateIamGrant(tx, actor, input, parentId)`:
/// validates in retained order and normalizes `input`
/// (`valid_until` defaulting, `expected_role_revision`
/// stamping), returning the published role fact.
pub async fn validate_iam_grant(
    connection: &mut PgConnection,
    actor: &IamGrantActor,
    input: &mut IamGrantInput,
    parent_id: &str,
    now: TimestampMillis,
) -> TxResult<IamGrantRoleFact> {
    let now_ms = now.get();
    // Self-grant: exact user or same person (alias-aware).
    if input.user_id == actor.user_id {
        return Err(forbidden(
            "SELF_ACCESS_CHANGE",
            "Another administrator must change your access.",
        )
        .into());
    }
    let same: bool = sqlx::query_scalar::<_, bool>(SQL_SAME_PERSON_QUERY)
        .bind(&input.user_id)
        .bind(&actor.user_id)
        .bind(&actor.company_id)
        .fetch_one(&mut *connection)
        .await?;
    if same {
        return Err(forbidden(
            "SELF_ACCESS_CHANGE",
            "Another administrator must change your access.",
        )
        .into());
    }

    let parent_sql = if actor.platform {
        SQL_GRANT_PARENT_LOCK_PLATFORM
    } else {
        SQL_GRANT_PARENT_LOCK_COMPANY
    };
    let parent_row = sqlx::query(parent_sql)
        .bind(parent_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(parent_row) = parent_row else {
        return Err(conflict(
            "PARENT_EXPIRED",
            "The authorizing assignment is no longer active.",
        )
        .into());
    };
    let parent = ParentFact {
        role: text_of(&parent_row, "role"),
        company_id: text_of(&parent_row, "company_id"),
        scope_kind: text_of(&parent_row, "scope_kind"),
        scope_node_id: parent_row
            .try_get::<Option<String>, _>("scope_node_id")
            .ok()
            .flatten(),
        valid_until: parent_row.try_get::<i64, _>("valid_until")?,
    };
    let active: bool = sqlx::query_scalar::<_, bool>(SQL_ASSIGNMENT_ACTIVE_QUERY)
        .bind(parent_id)
        .bind(now_ms)
        .fetch_one(&mut *connection)
        .await?;
    if !active {
        return Err(conflict(
            "PARENT_EXPIRED",
            "The authorizing assignment is no longer active.",
        )
        .into());
    }

    let delegator_sql = if actor.platform {
        SQL_TRANSACTION_ASSIGNMENT_PLATFORM
    } else {
        SQL_TRANSACTION_ASSIGNMENT_COMPANY
    };
    let mut delegator_query = sqlx::query(delegator_sql)
        .bind(&actor.assignment_id)
        .bind(&actor.user_id);
    if !actor.platform {
        delegator_query = delegator_query.bind(&actor.company_id);
    }
    let delegator_row = delegator_query
        .fetch_optional(&mut *connection)
        .await?;
    let Some(delegator_row) = delegator_row else {
        return Err(conflict(
            "PARENT_EXPIRED",
            "The authorizing assignment is no longer active.",
        )
        .into());
    };
    let delegator_active: bool = sqlx::query_scalar::<_, bool>(SQL_ASSIGNMENT_ACTIVE_QUERY)
        .bind(&actor.assignment_id)
        .bind(now_ms)
        .fetch_one(&mut *connection)
        .await?;
    if !delegator_active {
        return Err(conflict(
            "PARENT_EXPIRED",
            "The authorizing assignment is no longer active.",
        )
        .into());
    }
    let delegator = ParentFact {
        role: text_of(&delegator_row, "role"),
        company_id: text_of(&delegator_row, "company_id"),
        scope_kind: text_of(&delegator_row, "scope_kind"),
        scope_node_id: delegator_row
            .try_get::<Option<String>, _>("scope_node_id")
            .ok()
            .flatten(),
        valid_until: delegator_row.try_get::<i64, _>("valid_until")?,
    };
    let reviewer_valid_until: Option<i64> = Some(delegator.valid_until);
    if input.valid_until == 0 {
        input.valid_until = (now_ms + 90 * 86_400_000)
            .min(parent.valid_until)
            .min(reviewer_valid_until.unwrap_or(parent.valid_until));
    }
    if input.valid_until <= now_ms
        || input.valid_until > parent.valid_until
        || reviewer_valid_until.is_some_and(|until| input.valid_until > until)
    {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "EXPIRY_INVALID",
            "Access must expire within the authorizing assignment.",
        )
        .into());
    }

    let parent_role_row = sqlx::query(SQL_GRANT_PARENT_GRANTABLE)
        .bind(&parent.role)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(parent_role_row) = parent_role_row else {
        return Err(conflict(
            "PARENT_ROLE_UNAVAILABLE",
            "The authorizing role is unavailable.",
        )
        .into());
    };
    let parent_grantable = json_string_array(&parent_role_row, "grantable_json")?;

    let delegator_role_row = sqlx::query(SQL_GRANT_PARENT_GRANTABLE)
        .bind(&delegator.role)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(delegator_role_row) = delegator_role_row else {
        return Err(conflict(
            "PARENT_ROLE_UNAVAILABLE",
            "The authorizing role is unavailable.",
        )
        .into());
    };
    let delegator_grantable = json_string_array(&delegator_role_row, "grantable_json")?;

    let member_row = sqlx::query(SQL_GRANT_TARGET_MEMBER)
        .bind(&actor.company_id)
        .bind(&input.user_id)
        .fetch_optional(&mut *connection)
        .await?;
    let member = member_row
        .as_ref()
        .map(|row| (text_of(row, "status"), text_of(row, "login_policy")));
    if input.user_id.starts_with("dir_")
        && member
            .as_ref()
            .is_none_or(|(_, policy)| policy != "directory")
    {
        return Err(forbidden(
            "DIRECTORY_IDENTITY_REVIEW_REQUIRED",
            "Connect and review this directory identity in this company before assigning access.",
        )
        .into());
    }
    if let Some((status, _)) = &member
        && status != "active" {
            return Err(forbidden(
                "IDENTITY_INACTIVE",
                "Suspended or superseded identities cannot receive new access.",
            )
            .into());
        }

    let role_row = sqlx::query(SQL_PUBLISHED_ROLE_GRANT)
        .bind(&actor.company_id)
        .bind(&input.role_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(role_row) = role_row else {
        return Err(conflict(
            "ROLE_UNAVAILABLE",
            "Choose an active role and supported scope.",
        )
        .into());
    };
    let role = IamGrantRoleFact {
        published_revision: i64::from(role_row.try_get::<i32, _>("published_revision")?),
        permissions_json: json_string_array(&role_row, "permissions_json")?,
        grantable_json: json_string_array(&role_row, "grantable_json")?,
        scopes_json: json_string_array(&role_row, "scopes_json")?,
    };
    if !role
        .scopes_json
        .iter()
        .any(|scope| scope == &input.scope_kind)
    {
        return Err(conflict(
            "ROLE_UNAVAILABLE",
            "Choose an active role and supported scope.",
        )
        .into());
    }
    if let Some(expected) = input.expected_role_revision
        && expected != role.published_revision {
            return Err(conflict(
                "ROLE_CHANGED",
                "The role changed. Review its current permissions before granting access.",
            )
            .into());
        }
    input.expected_role_revision = Some(role.published_revision);

    let delegated = role
        .permissions_json
        .iter()
        .chain(role.grantable_json.iter())
        .any(|permission| {
            !delegator_grantable.contains(permission) || !parent_grantable.contains(permission)
        });
    if delegated {
        return Err(forbidden(
            "DELEGATION_EXCEEDED",
            "This role exceeds your delegated grant permissions.",
        )
        .into());
    }

    if !actor.platform {
        if parent.company_id != actor.company_id {
            return Err(
                forbidden("SCOPE_FORBIDDEN", "The parent belongs to another company.").into(),
            );
        }
        if input.scope_kind == "platform" {
            return Err(forbidden("SCOPE_FORBIDDEN", "Platform access is separate.").into());
        }
        if input.scope_kind != "holding" {
            let node_row = sqlx::query(SQL_GRANT_SCOPE_NODE)
                .bind(input.scope_node_id.as_deref())
                .bind(&actor.company_id)
                .bind(&input.scope_kind)
                .fetch_optional(&mut *connection)
                .await?;
            let Some(node_row) = node_row else {
                return Err(
                    conflict("SCOPE_UNAVAILABLE", "Choose an active organization scope.").into(),
                );
            };
            let node_id = text_of(&node_row, "id");
            let node_kind = text_of(&node_row, "kind");
            let node_branch = node_row
                .try_get::<Option<String>, _>("branch_id")
                .ok()
                .flatten();
            let node_branch_ref = if node_kind == "branch" {
                Some(node_id.as_str())
            } else {
                node_branch.as_deref()
            };
            let exceeds = (parent.scope_kind == "department"
                && parent.scope_node_id.as_deref() != Some(node_id.as_str()))
                || (parent.scope_kind == "branch"
                    && parent.scope_node_id.as_deref() != node_branch_ref)
                || (delegator.scope_kind == "department"
                    && delegator.scope_node_id.as_deref() != Some(node_id.as_str()))
                || (delegator.scope_kind == "branch"
                    && delegator.scope_node_id.as_deref() != node_branch_ref);
            if exceeds {
                return Err(
                    forbidden("SCOPE_FORBIDDEN", "The grant exceeds its parent scope.").into(),
                );
            }
        } else if parent.scope_kind != "holding" || delegator.scope_kind != "holding" {
            return Err(forbidden("SCOPE_FORBIDDEN", "The grant exceeds its parent scope.").into());
        }
    }
    Ok(role)
}

fn dedup_preserving(values: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        if !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

pub struct IamGrantInsert<'a> {
    pub parent_id: &'a str,
    pub source: &'a str,
    pub source_id: Option<&'a str>,
    pub now: TimestampMillis,
    pub new_id: &'a str,
}

/// Retained `insertIamGrant(tx, actor, input, parentId, source,
/// sourceId)`: derives modules (holding_owner catalog modules,
/// else the role's `module.*` permissions) and writes the
/// platform/company assignment through the generated insert.
/// `new_id` is the caller-generated uuid base (the retained
/// `iam-<uuid>`), supplied by composition exactly as the TS
/// `ports.id()` source does.
pub async fn insert_iam_grant(
    connection: &mut PgConnection,
    actor: &IamGrantActor,
    input: &IamGrantInput,
    insert: IamGrantInsert<'_>,
) -> TxResult<String> {
    let IamGrantInsert {
        parent_id,
        source,
        source_id,
        now,
        new_id,
    } = insert;
    let id = format!("iam-{new_id}");
    let modules: Vec<String> = if input.role_id == "holding_owner" {
        let catalog = permission_catalog()?;
        dedup_preserving(
            catalog
                .definitions()
                .iter()
                .filter(|definition| definition.id.starts_with("module."))
                .map(|definition| definition.module.clone())
                .collect(),
        )
    } else {
        let rows = sqlx::query(SQL_GRANT_MODULE_PERMISSIONS)
            .bind(&input.role_id)
            .bind(&actor.company_id)
            .fetch_all(&mut *connection)
            .await?;
        let mut collected = Vec::new();
        for row in &rows {
            for permission in json_string_array(row, "permissions_json")? {
                if let Some(module) = permission.strip_prefix("module.") {
                    collected.push(module.split('.').next().unwrap_or_default().to_owned());
                }
            }
        }
        dedup_preserving(collected)
    };
    let modules_json = serde_json::json!(modules);
    if actor.platform {
        let sql =
            generated_sql("w_4c188dafc6ad").expect("platform grant insert must be registered");
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(&id)
            .bind(&input.user_id)
            .bind(&input.role_id)
            .bind(&modules_json)
            .bind(now.get())
            .bind(input.valid_until)
            .bind(parent_id)
            .bind(source)
            .bind(source_id)
            .execute(&mut *connection)
            .await?;
    } else {
        let sql = generated_sql("w_iam_grant_insert_nodes")
            .expect("company grant insert must be registered");
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(&id)
            .bind(&input.user_id)
            .bind(&input.role_id)
            .bind(&modules_json)
            .bind(&actor.company_id)
            .bind(input.scope_node_id.as_deref())
            .bind(now.get())
            .bind(input.valid_until)
            .bind(&input.scope_kind)
            .bind(parent_id)
            .bind(source)
            .bind(source_id)
            .execute(&mut *connection)
            .await?;
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people_fixture as fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use serde_json::json;
    use sqlx::Connection;

    const NOW: i64 = 1_768_478_400_000; // 2026-01-15T12:00:00Z

    fn now() -> TimestampMillis {
        TimestampMillis::new(NOW)
    }

    fn actor_now() -> IamGrantActor {
        IamGrantActor {
            user_id: "actor-user".into(),
            company_id: "company".into(),
            assignment_id: "a-actor".into(),
            scope_kind: "holding".into(),
            scope_node_id: None,
            platform: false,
            grantable_permissions: vec![
                "iam.read".into(),
                "iam.manage".into(),
                "module.people_payroll".into(),
                "people.manage".into(),
            ],
        }
    }

    fn grant_definition() -> Value {
        json!({
            "userId": "target-user",
            "roleId": "worker-role",
            "scopeKind": "holding",
            "scopeNodeId": null,
            "validUntil": NOW + 86_400_000,
            "reason": "Reviewed grant"
        })
    }

    fn err_parts(error: &PgTransactionError<BusinessError>) -> (FailureKind, &'static str) {
        match error {
            PgTransactionError::Business(error) => (error.kind.clone(), error.code),
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    #[test]
    fn grant_input_parse_applies_defaults_and_strictness() {
        // Defaults: validUntil absent → 0 sentinel, scopeNodeId → None.
        let mut definition = grant_definition();
        definition.as_object_mut().unwrap().remove("validUntil");
        definition.as_object_mut().unwrap().remove("scopeNodeId");
        let parsed = parse_iam_grant_input(&definition).unwrap();
        assert_eq!(parsed.valid_until, 0);
        assert_eq!(parsed.scope_node_id, None);
        assert_eq!(parsed.reason, "Reviewed grant");

        // Reason is trimmed before the length check and storage.
        let mut definition = grant_definition();
        definition["reason"] = json!("  Reviewed grant  ");
        assert_eq!(
            parse_iam_grant_input(&definition).unwrap().reason,
            "Reviewed grant"
        );

        // Explicit validUntil 0 fails the positive-int rule (zod
        // default applies only when absent).
        let mut definition = grant_definition();
        definition["validUntil"] = json!(0);
        assert_eq!(
            err_parts(&parse_iam_grant_input(&definition).unwrap_err()).1,
            "IAM_GRANT_INPUT_INVALID"
        );
        // Bad scope enum, short reason, fractional expiry, overlong id.
        let mut definition = grant_definition();
        definition["scopeKind"] = json!("global");
        assert!(parse_iam_grant_input(&definition).is_err());
        let mut definition = grant_definition();
        definition["reason"] = json!("no");
        assert!(parse_iam_grant_input(&definition).is_err());
        let mut definition = grant_definition();
        definition["validUntil"] = json!(1.5);
        assert!(parse_iam_grant_input(&definition).is_err());
        let mut definition = grant_definition();
        definition["userId"] = json!("x".repeat(181));
        assert!(parse_iam_grant_input(&definition).is_err());
        // Unknown keys are stripped, not rejected.
        let mut definition = grant_definition();
        definition["surprise"] = json!(true);
        assert!(parse_iam_grant_input(&definition).is_ok());
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('company','company','main-company','Company',NULL,'company',NULL,'active',1),\
             ('branch-1','branch','one','Branch One','company','company','branch-1','active',1),\
             ('dept-1','department','one','Dept One','branch-1','company','branch-1','active',1);\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('company','admin-role','Admin',false,1,'active'),\
             ('company','worker-role','Worker',false,1,'active'),\
             ('company','big-role','Big',false,2,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('company','admin-role',1,'[\"iam.manage\"]','[\"iam.read\",\"iam.manage\",\"module.people_payroll\",\"people.manage\"]','[\"holding\",\"branch\",\"department\"]','fixture',0),\
             ('company','worker-role',1,'[\"iam.read\",\"module.people_payroll\",\"people.manage\"]','[\"iam.read\",\"module.people_payroll\",\"people.manage\"]','[\"holding\",\"branch\",\"department\"]','fixture',0),\
             ('company','big-role',2,'[\"iam.read\",\"secret.admin\"]','[\"iam.read\",\"secret.admin\"]','[\"holding\"]','fixture',0);\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','actor-user','local:actor','p-actor','active','local',1),\
             ('company','target-user','local:target','p-target','active','local',1),\
             ('company','alias-user','local:alias','p-actor','active','local',1),\
             ('company','sleepy-user','local:sleepy','p-sleepy','suspended','local',1);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-actor','actor-user','admin-role','[]','company',NULL,0,9007199254740991,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-actor-branch','actor-user','admin-role','[]','company','branch-1',0,9007199254740991,NULL,1,'branch','branch-1',NULL,'manual',NULL),\
             ('a-foreign','actor-user','admin-role','[]','company',NULL,0,9007199254740991,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-expired','actor-user','admin-role','[]','company',NULL,0,1000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             UPDATE assignments SET company_id='other' WHERE id='a-foreign'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn grant_validate_insert_and_denials_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let actor = actor_now();

            // Valid holding grant: validate stamps revision,
            // insert writes the company assignment with modules.
            let mut input = parse_iam_grant_input(&grant_definition()).unwrap();
            let role = validate_iam_grant(
                &mut transaction,
                &actor,
                &mut input,
                "a-actor",
                now(),
            )
            .await
            .unwrap();
            assert_eq!(role.published_revision, 1);
            assert_eq!(input.expected_role_revision, Some(1));
            let id = insert_iam_grant(
                &mut transaction,
                &actor,
                &input,
                IamGrantInsert {
                    parent_id: "a-actor",
                    source: "lifecycle",
                    source_id: Some("g-1"),
                    now: now(),
                    new_id: "fixed-uuid-1",
                },
            )
            .await
            .unwrap();
            assert_eq!(id, "iam-fixed-uuid-1");
            let inserted: (String, String, i64, String, String, Option<String>) =
                sqlx::query_as(
                    "SELECT user_id,role,valid_until,scope_kind,source,source_id FROM assignments WHERE id=$1",
                )
                .bind(&id)
                .fetch_one(&mut *transaction)
                .await
                .unwrap();
            assert_eq!(
                inserted,
                (
                    "target-user".into(),
                    "worker-role".into(),
                    NOW + 86_400_000,
                    "holding".into(),
                    "lifecycle".into(),
                    Some("g-1".into())
                )
            );
            let modules_text: String =
                sqlx::query_scalar("SELECT modules_json FROM assignments WHERE id=$1")
                    .bind(&id)
                    .fetch_one(&mut *transaction)
                    .await
                    .unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&modules_text).unwrap(),
                json!(["people_payroll"])
            );

            // validUntil absent (0 sentinel) normalizes to
            // min(now+90d, parent, reviewer) = parent's horizon here.
            let mut definition = grant_definition();
            definition.as_object_mut().unwrap().remove("validUntil");
            let mut defaulted = parse_iam_grant_input(&definition).unwrap();
            validate_iam_grant(
                &mut transaction,
                &actor,
                &mut defaulted,
                "a-actor",
                now(),
            )
            .await
            .unwrap();
            assert_eq!(defaulted.valid_until, NOW + 90 * 86_400_000);

            // Self-grant (exact user, then same-person alias) is
            // refused before any parent read.
            let mut self_grant = parse_iam_grant_input(&grant_definition()).unwrap();
            self_grant.user_id = "actor-user".into();
            let error = validate_iam_grant(
                &mut transaction,
                &actor,
                &mut self_grant,
                "a-actor",
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(
                err_parts(&error),
                (FailureKind::Forbidden, "SELF_ACCESS_CHANGE")
            );
            let mut alias_grant = parse_iam_grant_input(&grant_definition()).unwrap();
            alias_grant.user_id = "alias-user".into();
            let error = validate_iam_grant(
                &mut transaction,
                &actor,
                &mut alias_grant,
                "a-actor",
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(err_parts(&error).1, "SELF_ACCESS_CHANGE");

            // Expired/missing parent assignment.
            let mut input = parse_iam_grant_input(&grant_definition()).unwrap();
            let error = validate_iam_grant(
                &mut transaction,
                &actor,
                &mut input,
                "a-expired",
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(
                err_parts(&error),
                (FailureKind::Conflict, "PARENT_EXPIRED")
            );

            // Expiry beyond the parent horizon.
            let mut long = parse_iam_grant_input(&grant_definition()).unwrap();
            long.valid_until = i64::MAX;
            let error = validate_iam_grant(&mut transaction, &actor, &mut long, "a-actor", now())
                .await
                .unwrap_err();
            assert_eq!(
                err_parts(&error),
                (FailureKind::InvalidInput, "EXPIRY_INVALID")
            );

            // Role revision drift and delegation overflow.
            let mut drift = parse_iam_grant_input(&grant_definition()).unwrap();
            drift.expected_role_revision = Some(99);
            let error = validate_iam_grant(&mut transaction, &actor, &mut drift, "a-actor", now())
                .await
                .unwrap_err();
            assert_eq!(err_parts(&error).1, "ROLE_CHANGED");
            let mut big = parse_iam_grant_input(&grant_definition()).unwrap();
            big.role_id = "big-role".into();
            let error = validate_iam_grant(&mut transaction, &actor, &mut big, "a-actor", now())
                .await
                .unwrap_err();
            assert_eq!(
                err_parts(&error),
                (FailureKind::Forbidden, "DELEGATION_EXCEEDED")
            );

            // Suspended target identity.
            let mut sleepy = parse_iam_grant_input(&grant_definition()).unwrap();
            sleepy.user_id = "sleepy-user".into();
            let error = validate_iam_grant(&mut transaction, &actor, &mut sleepy, "a-actor", now())
                .await
                .unwrap_err();
            assert_eq!(err_parts(&error).1, "IDENTITY_INACTIVE");

            // Parent scope mismatch: branch-scoped parent cannot
            // grant holding scope; branch parent granting another
            // branch's department exceeds scope.
            let branch_actor = IamGrantActor {
                assignment_id: "a-actor-branch".into(),
                scope_kind: "branch".into(),
                scope_node_id: Some("branch-1".into()),
                ..actor.clone()
            };
            let mut holding = parse_iam_grant_input(&grant_definition()).unwrap();
            let error = validate_iam_grant(
                &mut transaction,
                &branch_actor,
                &mut holding,
                "a-actor-branch",
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(
                err_parts(&error),
                (FailureKind::Forbidden, "SCOPE_FORBIDDEN")
            );
            let mut dept = parse_iam_grant_input(&grant_definition()).unwrap();
            dept.scope_kind = "department".into();
            dept.scope_node_id = Some("dept-1".into());
            validate_iam_grant(
                &mut transaction,
                &branch_actor,
                &mut dept,
                "a-actor-branch",
                now(),
            )
            .await
            .unwrap();

            let stale_actor = IamGrantActor {
                assignment_id: "a-actor-branch".into(),
                scope_kind: "holding".into(),
                scope_node_id: None,
                ..actor.clone()
            };
            let mut stale_holding = parse_iam_grant_input(&grant_definition()).unwrap();
            let error = validate_iam_grant(
                &mut transaction,
                &stale_actor,
                &mut stale_holding,
                "a-actor",
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(
                err_parts(&error),
                (FailureKind::Forbidden, "SCOPE_FORBIDDEN")
            );
            let ghost_actor = IamGrantActor {
                assignment_id: "a-ghost".into(),
                ..actor.clone()
            };
            let mut ghost = parse_iam_grant_input(&grant_definition()).unwrap();
            let error = validate_iam_grant(
                &mut transaction,
                &ghost_actor,
                &mut ghost,
                "a-actor",
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(
                err_parts(&error),
                (FailureKind::Conflict, "PARENT_EXPIRED")
            );

            // Foreign-company parent.
            let mut input = parse_iam_grant_input(&grant_definition()).unwrap();
            let error = validate_iam_grant(
                &mut transaction,
                &actor,
                &mut input,
                "a-foreign",
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(err_parts(&error).1, "SCOPE_FORBIDDEN");

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
