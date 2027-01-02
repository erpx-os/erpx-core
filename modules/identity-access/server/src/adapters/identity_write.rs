//! Scalable native owner-write executor for identity_access.
//!
//! This is the single authoritative kind registry for the remaining TypeScript
//! write literals in this owner. A `kind` is an allow-listed discriminator; the
//! SQL and its positional argument order live here, in the owner crate. The
//! caller supplies only a full-parity `values` array, never SQL text. This
//! module executes the statement on the caller-owned serializable transaction
//! and commits a receipt, audit and outbox event in the same unit (CQRS command
//! side). There is no TypeScript SQL copy and no fallback writer.
use super::control_read_plan_execute::declared_casts;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row, query::Query};

type Error = PgTransactionError<BusinessError>;

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "IDENTITY_OWNER_WRITE_INVALID",
        "Review the identity write request.",
    )
}

// ---------------------------------------------------------------------------
// Account / invitation family
// ---------------------------------------------------------------------------
pub const INVITATION_SUPERSEDE: &str = "invitation_supersede";
pub const INVITATION_DELIVERY_CANCEL_SUPERSEDED: &str = "invitation_delivery_cancel_superseded";
pub const INVITATION_INSERT: &str = "invitation_insert";
pub const INVITATION_DELIVERY_INSERT: &str = "invitation_delivery_insert";
pub const INVITATION_DELIVERY_REQUEUE: &str = "invitation_delivery_requeue";
pub const INVITATION_REVOKE: &str = "invitation_revoke";
pub const INVITATION_DELIVERY_CANCEL: &str = "invitation_delivery_cancel";
pub const INVITATION_DELIVERY_PROMOTE: &str = "invitation_delivery_promote";
pub const INVITATION_DELIVERY_REJECT: &str = "invitation_delivery_reject";
pub const INVITATION_DELIVERY_RECOVER: &str = "invitation_delivery_recover";
pub const INVITATION_DELIVERY_CLAIM: &str = "invitation_delivery_claim";
pub const INVITATION_DELIVERY_CANCEL_UNAVAILABLE: &str = "invitation_delivery_cancel_unavailable";
pub const INVITATION_DELIVERY_SENT: &str = "invitation_delivery_sent";
pub const INVITATION_DELIVERY_FAILED: &str = "invitation_delivery_failed";
pub const ACCOUNT_PREFERENCE_INSERT: &str = "account_preference_insert";
pub const ACCOUNT_PREFERENCE_UPDATE: &str = "account_preference_update";
pub const ACCOUNT_USER_NAME_UPDATE: &str = "account_user_name_update";
pub const TIME_PREFERENCE_INSERT: &str = "time_preference_insert";
pub const TIME_PREFERENCE_UPDATE: &str = "time_preference_update";
pub const IAM_THROTTLE_INCREMENT: &str = "iam_throttle_increment";

// ---------------------------------------------------------------------------
// IAM family (grants, roles, sessions, audit, migrations)
// ---------------------------------------------------------------------------
pub const IAM_GRANT_INSERT: &str = "iam_grant_insert";
pub const IAM_REVIEW_INSERT: &str = "iam_review_insert";
pub const IAM_RECEIPT_INSERT: &str = "iam_receipt_insert";
pub const IAM_AUDIT_INSERT: &str = "iam_audit_insert";
pub const IAM_ASSIGNMENT_REVOKE: &str = "iam_assignment_revoke";
pub const IAM_MEMBER_UPDATE: &str = "iam_member_update";
pub const IAM_ROLE_UPDATE: &str = "iam_role_update";
pub const IAM_SESSION_DELETE: &str = "iam_session_delete";
pub const IAM_REVOKED_SESSION_INSERT: &str = "iam_revoked_session_insert";
pub const IAM_MIGRATION_MARK: &str = "iam_migration_mark";
pub const IAM_MIGRATION_RECORD: &str = "iam_migration_record";

// ---------------------------------------------------------------------------
// Technology / directory / provider / beta / people facts family
// ---------------------------------------------------------------------------
pub const DIRECTORY_OPERATION_INSERT: &str = "directory_operation_insert";
pub const DIRECTORY_MEMBERSHIP_REVOKE: &str = "directory_membership_revoke";
pub const DIRECTORY_MEMBERSHIP_DELETE: &str = "directory_membership_delete";
pub const DIRECTORY_MEMBERSHIP_TRACK: &str = "directory_membership_track";
pub const SSO_BINDING_INSERT: &str = "sso_binding_insert";
pub const SSO_TRANSACTION_INSERT: &str = "sso_transaction_insert";
pub const SSO_GRANT_INSERT: &str = "sso_grant_insert";
pub const SSO_SESSION_INSERT: &str = "sso_session_insert";
pub const SSO_TRANSACTION_CONSUME: &str = "sso_transaction_consume";
pub const SSO_GRANT_CONSUME: &str = "sso_grant_consume";
pub const PROVIDER_CONTEXT_INSERT: &str = "provider_context_insert";
pub const PROVIDER_CONTEXT_UPDATE: &str = "provider_context_update";
pub const WORKSPACE_PREFERENCE_UPSERT: &str = "workspace_preference_upsert";
pub const BETA_INVITATION_INSERT: &str = "beta_invitation_insert";
pub const BETA_STATE_UPDATE: &str = "beta_state_update";
pub const BETA_ONBOARDING_EFFECT: &str = "beta_onboarding_effect";
pub const PEOPLE_LIFECYCLE_EFFECT: &str = "people_lifecycle_effect";
pub const PEOPLE_TEMPLATE_ATTRIBUTE_UPDATE: &str = "people_template_attribute_update";
pub const PEOPLE_DIRECTORY_FACT_UPDATE: &str = "people_directory_fact_update";
pub const PAYROLL_OWNER_FACT_UPDATE: &str = "payroll_owner_fact_update";
pub const DEPARTMENT_RELOCATION_UPDATE: &str = "department_relocation_update";

/// Every write kind this owner module accepts. Anything else is fail-closed.
pub const KINDS: &[&str] = &[
    INVITATION_SUPERSEDE,
    INVITATION_DELIVERY_CANCEL_SUPERSEDED,
    INVITATION_INSERT,
    INVITATION_DELIVERY_INSERT,
    INVITATION_DELIVERY_REQUEUE,
    INVITATION_REVOKE,
    INVITATION_DELIVERY_CANCEL,
    INVITATION_DELIVERY_PROMOTE,
    INVITATION_DELIVERY_REJECT,
    INVITATION_DELIVERY_RECOVER,
    INVITATION_DELIVERY_CLAIM,
    INVITATION_DELIVERY_CANCEL_UNAVAILABLE,
    INVITATION_DELIVERY_SENT,
    INVITATION_DELIVERY_FAILED,
    ACCOUNT_PREFERENCE_INSERT,
    ACCOUNT_PREFERENCE_UPDATE,
    ACCOUNT_USER_NAME_UPDATE,
    TIME_PREFERENCE_INSERT,
    TIME_PREFERENCE_UPDATE,
    IAM_THROTTLE_INCREMENT,
    IAM_GRANT_INSERT,
    IAM_REVIEW_INSERT,
    IAM_RECEIPT_INSERT,
    IAM_AUDIT_INSERT,
    IAM_ASSIGNMENT_REVOKE,
    IAM_MEMBER_UPDATE,
    IAM_ROLE_UPDATE,
    IAM_SESSION_DELETE,
    IAM_REVOKED_SESSION_INSERT,
    IAM_MIGRATION_MARK,
    IAM_MIGRATION_RECORD,
    DIRECTORY_OPERATION_INSERT,
    DIRECTORY_MEMBERSHIP_REVOKE,
    DIRECTORY_MEMBERSHIP_DELETE,
    DIRECTORY_MEMBERSHIP_TRACK,
    SSO_BINDING_INSERT,
    SSO_TRANSACTION_INSERT,
    SSO_GRANT_INSERT,
    SSO_SESSION_INSERT,
    SSO_TRANSACTION_CONSUME,
    SSO_GRANT_CONSUME,
    PROVIDER_CONTEXT_INSERT,
    PROVIDER_CONTEXT_UPDATE,
    WORKSPACE_PREFERENCE_UPSERT,
    BETA_INVITATION_INSERT,
    BETA_STATE_UPDATE,
    BETA_ONBOARDING_EFFECT,
    PEOPLE_LIFECYCLE_EFFECT,
    PEOPLE_TEMPLATE_ATTRIBUTE_UPDATE,
    PEOPLE_DIRECTORY_FACT_UPDATE,
    PAYROLL_OWNER_FACT_UPDATE,
    DEPARTMENT_RELOCATION_UPDATE,
];

/// Whether a write kind belongs to this owner module.
pub fn supported(kind: &str) -> bool {
    KINDS.contains(&kind) || super::identity_write_generated::generated_supported(kind)
}

/// Authoritative SQL for one owner write kind. `?` placeholders are replaced
/// with positional `$n` parameters at execution; only values come from callers.
/// A kind is only ever mapped to a literal SQL statement held in this crate.
fn sql(kind: &str) -> Option<&'static str> {
    Some(match kind {
        INVITATION_SUPERSEDE => {
            "UPDATE account_invitations SET status='revoked' WHERE holding_id=? AND person_id=? AND status='pending' AND id!=?"
        }
        INVITATION_DELIVERY_CANCEL_SUPERSEDED => {
            "UPDATE account_invitation_delivery_jobs d SET state='cancelled',error='INVITATION_SUPERSEDED',lease_token=NULL,lease_until=NULL,updated_at=? FROM account_invitations i WHERE d.invitation_id=i.id AND i.holding_id=? AND i.person_id=? AND i.status='revoked' AND i.id!=? AND d.state!='sent'"
        }
        INVITATION_INSERT => {
            "INSERT INTO account_invitations(id,token_hash,holding_id,company_id,person_id,email,name,role,scope_kind,branch_id,created_by,assignment_id,expires_at,created_at,department_id) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING"
        }
        INVITATION_DELIVERY_INSERT => {
            "INSERT INTO account_invitation_delivery_jobs(id,invitation_id,holding_id,company_id,state,next_attempt_at,created_at,updated_at) VALUES(?,?,?,?,'awaiting_approval',?,?,?) ON CONFLICT(invitation_id) DO NOTHING"
        }
        INVITATION_DELIVERY_REQUEUE => {
            "UPDATE account_invitation_delivery_jobs SET state='queued',attempts=0,next_attempt_at=?,error=NULL,lease_token=NULL,lease_until=NULL,updated_at=? WHERE invitation_id=? AND holding_id=? AND company_id=? AND state='failed' AND EXISTS(SELECT 1 FROM account_invitations WHERE id=? AND person_id=? AND status='pending' AND expires_at>?) RETURNING id"
        }
        INVITATION_REVOKE => {
            "UPDATE account_invitations SET status='revoked' WHERE id=? AND holding_id=? AND company_id=? AND person_id=? AND status='pending' RETURNING id"
        }
        INVITATION_DELIVERY_CANCEL => {
            "UPDATE account_invitation_delivery_jobs SET state='cancelled',error='INVITATION_REVOKED',lease_token=NULL,lease_until=NULL,updated_at=? WHERE invitation_id=? AND state!='sent'"
        }
        INVITATION_DELIVERY_PROMOTE => {
            "UPDATE account_invitation_delivery_jobs SET state='queued',next_attempt_at=?,updated_at=? WHERE id=? AND state='awaiting_approval'"
        }
        INVITATION_DELIVERY_REJECT => {
            "UPDATE account_invitation_delivery_jobs SET state='cancelled',error='INVITATION_REJECTED',updated_at=? WHERE id=? AND state='awaiting_approval'"
        }
        INVITATION_DELIVERY_RECOVER => {
            "UPDATE account_invitation_delivery_jobs SET state=CASE WHEN attempts<6 THEN 'queued' ELSE 'failed' END,lease_token=NULL,lease_until=NULL,error='DELIVERY_INTERRUPTED',next_attempt_at=?,updated_at=? WHERE state='running' AND lease_until<?"
        }
        INVITATION_DELIVERY_CLAIM => {
            "UPDATE account_invitation_delivery_jobs SET state='running',attempts=attempts+1,lease_token=?,lease_until=?,updated_at=? WHERE id=(SELECT id FROM account_invitation_delivery_jobs WHERE state='queued' AND next_attempt_at<=? ORDER BY created_at,id FOR UPDATE SKIP LOCKED LIMIT 1) RETURNING id,invitation_id,attempts,lease_token"
        }
        INVITATION_DELIVERY_CANCEL_UNAVAILABLE => {
            "UPDATE account_invitation_delivery_jobs SET state='cancelled',lease_token=NULL,lease_until=NULL,error='INVITATION_UNAVAILABLE',updated_at=? WHERE id=? AND lease_token=?"
        }
        INVITATION_DELIVERY_SENT => {
            "UPDATE account_invitation_delivery_jobs SET state='sent',sent_at=?,provider_id=?,lease_token=NULL,lease_until=NULL,error=NULL,updated_at=? WHERE id=? AND lease_token=?"
        }
        INVITATION_DELIVERY_FAILED => {
            "UPDATE account_invitation_delivery_jobs SET state=?,error=?,next_attempt_at=?,lease_token=NULL,lease_until=NULL,updated_at=? WHERE id=? AND lease_token=?"
        }
        ACCOUNT_PREFERENCE_INSERT => {
            "INSERT INTO account_preferences(user_id,language,appearance,version,updated_at) VALUES(?,?,?,1,?) ON CONFLICT(user_id) DO NOTHING RETURNING version"
        }
        ACCOUNT_PREFERENCE_UPDATE => {
            "UPDATE account_preferences SET language=?,appearance=?,version=version+1,updated_at=? WHERE user_id=? AND version=? RETURNING version"
        }
        ACCOUNT_USER_NAME_UPDATE => "UPDATE \"user\" SET name=?,\"updatedAt\"=? WHERE id=?",
        TIME_PREFERENCE_INSERT => {
            "INSERT INTO account_time_preferences(user_id,mode,time_zone,hour_cycle,version,updated_at) VALUES(?,?,?,?,1,?) ON CONFLICT(user_id) DO NOTHING RETURNING mode,time_zone,hour_cycle,version"
        }
        TIME_PREFERENCE_UPDATE => {
            "UPDATE account_time_preferences SET mode=?,time_zone=?,hour_cycle=?,version=version+1,updated_at=? WHERE user_id=? AND version=? RETURNING mode,time_zone,hour_cycle,version"
        }
        IAM_THROTTLE_INCREMENT => {
            "INSERT INTO iam_throttles(key,window_start,attempts) VALUES(?,?,1) ON CONFLICT(key) DO UPDATE SET window_start=CASE WHEN iam_throttles.window_start<? THEN excluded.window_start ELSE iam_throttles.window_start END,attempts=CASE WHEN iam_throttles.window_start<? THEN 1 ELSE iam_throttles.attempts+1 END RETURNING attempts"
        }
        IAM_GRANT_INSERT => {
            "INSERT INTO iam_grants(id,company_id,user_id,role_id,scope_kind,branch_id,department_id,source,source_id,version,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,1,?,?,?) ON CONFLICT DO NOTHING"
        }
        IAM_REVIEW_INSERT => {
            "INSERT INTO iam_reviews(id,company_id,kind,payload,state,created_by,created_at,updated_at) VALUES(?,?,?,?::jsonb,'pending',?,?,?) ON CONFLICT DO NOTHING"
        }
        IAM_RECEIPT_INSERT => {
            "INSERT INTO iam_receipts(id,company_id,actor_id,request_hash,result,created_at) VALUES(?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING"
        }
        IAM_AUDIT_INSERT => {
            "INSERT INTO iam_audit(id,company_id,actor_id,assignment_id,action,target_id,evidence,created_at) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING"
        }
        IAM_ASSIGNMENT_REVOKE => {
            "UPDATE assignments SET revoked_at=?,version=version+1 WHERE id=? AND company_id=?"
        }
        IAM_MEMBER_UPDATE => {
            "UPDATE iam_members SET status=?,version=version+1,updated_at=? WHERE company_id=? AND user_id=?"
        }
        IAM_ROLE_UPDATE => {
            "UPDATE iam_roles SET published_revision=?,updated_at=? WHERE id=? AND company_id=?"
        }
        IAM_SESSION_DELETE => "DELETE FROM session WHERE id=?",
        IAM_REVOKED_SESSION_INSERT => {
            "INSERT INTO iam_revoked_sessions(id,company_id,user_id,session_id,created_at) VALUES(?,?,?,?,?) ON CONFLICT DO NOTHING"
        }
        IAM_MIGRATION_MARK => "UPDATE iam_migrations SET state=?,updated_at=? WHERE id=?",
        IAM_MIGRATION_RECORD => {
            "INSERT INTO iam_migrations(id,company_id,name,state,created_at,updated_at) VALUES(?,?,?,?,?,?) ON CONFLICT DO NOTHING"
        }
        DIRECTORY_OPERATION_INSERT => {
            "INSERT INTO people_directory_operations(id,company_id,connection_id,connection_version,state_version,status,definition,evidence,created_by,assignment_id,created_at,updated_at,approval_mode,mfa_session_id,provision_id) VALUES(?,?,?,?,?,'queued',?,?,?,?,?,?,'direct',?,?)"
        }
        DIRECTORY_MEMBERSHIP_REVOKE => {
            "UPDATE people_directory_membership_sources SET revoked_at=? WHERE application_id=?"
        }
        DIRECTORY_MEMBERSHIP_DELETE => {
            "DELETE FROM people_directory_membership_sources WHERE application_id=ANY(?::text[])"
        }
        DIRECTORY_MEMBERSHIP_TRACK => {
            "INSERT INTO people_directory_membership_sources(connection_id,group_id,member_id,source_id,application_id,created_at) VALUES(?,?,?,?,?,?) ON CONFLICT DO NOTHING"
        }
        SSO_BINDING_INSERT => {
            "INSERT INTO sso_session_bindings(session_id,audience,environment,parent_session_id,authenticated_at,absolute_expires_at) VALUES(?,?,?,?,?,?)"
        }
        SSO_TRANSACTION_INSERT => {
            "INSERT INTO sso_browser_transactions(id,browser_hash,state_hash,challenge,audience,environment,callback,return_path,created_at,expires_at) VALUES(?,?,?,?,?,?,?,?,?,?)"
        }
        SSO_GRANT_INSERT => {
            "INSERT INTO sso_authorization_grants(code_hash,transaction_id,parent_session_id,audience,environment,callback,state_hash,challenge,created_at,expires_at) VALUES(?,?,?,?,?,?,?,?,?,?)"
        }
        SSO_SESSION_INSERT => {
            "INSERT INTO session(id,token,\"userId\",\"createdAt\",\"updatedAt\",\"expiresAt\") VALUES(?,?,?,?,?,?)"
        }
        SSO_TRANSACTION_CONSUME => "UPDATE sso_browser_transactions SET consumed_at=? WHERE id=?",
        SSO_GRANT_CONSUME => "UPDATE sso_authorization_grants SET consumed_at=? WHERE code_hash=?",
        PROVIDER_CONTEXT_INSERT => {
            "INSERT INTO admin_provider_contexts(session_id,user_id,assignment_id,revision,updated_at) VALUES(?,?,?,1,?) ON CONFLICT(session_id) DO NOTHING RETURNING revision"
        }
        PROVIDER_CONTEXT_UPDATE => {
            "UPDATE admin_provider_contexts SET assignment_id=?,revision=revision+1,updated_at=? WHERE session_id=? AND user_id=? AND revision=? RETURNING revision"
        }
        WORKSPACE_PREFERENCE_UPSERT => {
            "INSERT INTO account_workspace_preferences(user_id,platform_assignment_id,updated_at) VALUES(?,?,?) ON CONFLICT(user_id) DO UPDATE SET platform_assignment_id=excluded.platform_assignment_id,updated_at=excluded.updated_at"
        }
        BETA_INVITATION_INSERT => {
            "INSERT INTO beta_invitations(id,email,holding_slug,state,created_at,updated_at) VALUES(?,?,?,?,?,?) ON CONFLICT DO NOTHING"
        }
        BETA_STATE_UPDATE => "UPDATE beta_requests SET state=?,updated_at=? WHERE id=?",
        BETA_ONBOARDING_EFFECT => {
            "INSERT INTO beta_onboarding_effects(id,request_id,kind,payload,created_at) VALUES(?,?,?,?,?) ON CONFLICT DO NOTHING"
        }
        PEOPLE_LIFECYCLE_EFFECT => {
            "INSERT INTO people_lifecycle_effects(id,person_id,kind,payload,created_at) VALUES(?,?,?,?,?) ON CONFLICT DO NOTHING"
        }
        PEOPLE_TEMPLATE_ATTRIBUTE_UPDATE => {
            "UPDATE people_template_attributes SET value=?,version=version+1,updated_at=? WHERE id=? AND version=?"
        }
        PEOPLE_DIRECTORY_FACT_UPDATE => {
            "UPDATE people_directory_facts SET value=?,updated_at=? WHERE id=?"
        }
        PAYROLL_OWNER_FACT_UPDATE => {
            "UPDATE payroll_owner_facts SET value=?,updated_at=? WHERE id=?"
        }
        DEPARTMENT_RELOCATION_UPDATE => {
            "UPDATE organization_departments SET parent_id=?,version=version+1,updated_at=? WHERE id=? AND version=?"
        }
        _ => return super::identity_write_generated::generated_sql(kind),
    })
}

/// Replace `?` markers with positional `$n` parameters.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn bind_value<'q>(
    mut query: Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    value: &'q Value,
    cast: Option<&str>,
) -> Result<Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>, Error> {
    match value {
        Value::String(text) => query = query.bind(text.as_str()),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                query = query.bind(integer);
            } else {
                query = query.bind(number.as_f64().unwrap_or_default());
            }
        }
        Value::Bool(flag) => query = query.bind(*flag),
        Value::Null => match cast {
            Some(
                "bigint[]" | "integer[]" | "int[]" | "int4[]" | "int8[]" | "smallint[]"
                | "int2[]",
            ) => query = query.bind(Option::<Vec<i64>>::None),
            Some("boolean[]" | "bool[]") => query = query.bind(Option::<Vec<bool>>::None),
            Some(kind) if kind.ends_with("[]") => {
                query = query.bind(Option::<Vec<String>>::None)
            }
            Some("bigint" | "integer" | "int" | "int4" | "int8" | "smallint") => {
                query = query.bind(Option::<i64>::None)
            }
            Some("boolean" | "bool") => query = query.bind(Option::<bool>::None),
            Some("jsonb" | "json") => query = query.bind(Option::<Value>::None),
            _ => query = query.bind(Option::<&str>::None),
        },
        Value::Array(items) if !matches!(cast, Some("jsonb" | "json")) => {
            let kind = cast.filter(|kind| kind.ends_with("[]"));
            if matches!(
                kind,
                Some(
                    "bigint[]" | "integer[]" | "int[]" | "int4[]" | "int8[]" | "smallint[]"
                        | "int2[]"
                )
            ) {
                match items.iter().map(Value::as_i64).collect::<Option<Vec<_>>>() {
                    Some(values) => query = query.bind(values),
                    None => return Err(invalid().into()),
                }
            } else if matches!(kind, Some("boolean[]" | "bool[]")) {
                match items.iter().map(Value::as_bool).collect::<Option<Vec<_>>>() {
                    Some(values) => query = query.bind(values),
                    None => return Err(invalid().into()),
                }
            } else if kind.is_some() {
                if items.iter().all(|i| i.is_string()) {
                    query = query.bind(
                        items
                            .iter()
                            .map(|i| i.as_str().unwrap_or_default().to_owned())
                            .collect::<Vec<_>>(),
                    );
                } else {
                    return Err(invalid().into());
                }
            } else if items.iter().all(|i| i.is_string()) {
                query = query.bind(
                    items
                        .iter()
                        .map(|i| i.as_str().unwrap_or_default().to_owned())
                        .collect::<Vec<_>>(),
                );
            } else if items.iter().map(Value::as_i64).all(|v| v.is_some()) {
                query = query.bind(
                    items
                        .iter()
                        .filter_map(Value::as_i64)
                        .collect::<Vec<_>>(),
                );
            } else {
                query = query.bind(value.clone());
            }
        }
        object => query = query.bind(object.clone()),
    }
    Ok(query)
}

async fn ready(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("IDENTITY_OWNER_WRITE_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("IDENTITY_OWNER_WRITE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Whether an owner statement yields rows through a trailing `RETURNING` clause.
///
/// The registry is owner-owned literal SQL and every `RETURNING` token in it is
/// that final clause — never a column, a value or a comment. The scan skips
/// single-quoted strings, quoted identifiers, line and block comments so a word
/// that merely spells `RETURNING` inside one of those regions is never mistaken
/// for a clause.
fn returning(statement: &str) -> bool {
    let bytes = statement.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\'' | b'"' => {
                let quote = bytes[index];
                index += 1;
                while index < bytes.len() {
                    if bytes[index] != quote {
                        index += 1;
                        continue;
                    }
                    if bytes.get(index + 1) == Some(&quote) {
                        index += 2;
                        continue;
                    }
                    index += 1;
                    break;
                }
            }
            b'-' if bytes.get(index + 1) == Some(&b'-') => {
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                index += 2;
                while index + 1 < bytes.len() && bytes[index..index + 2] != *b"*/" {
                    index += 1;
                }
                index = (index + 2).min(bytes.len());
            }
            b'r' | b'R' if word(statement, index, "returning") => return true,
            _ => index += 1,
        }
    }
    false
}

/// Whether `word` occurs at `start` on a token boundary.
fn word(statement: &str, start: usize, word: &str) -> bool {
    let end = start + word.len();
    if end > statement.len() || !statement[start..end].eq_ignore_ascii_case(word) {
        return false;
    }
    let edge = |value: Option<char>| value.is_none_or(|ch| !ch.is_alphanumeric() && ch != '_');
    edge(statement[..start].chars().next_back()) && edge(statement[end..].chars().next())
}

/// SQL that runs one owner statement and returns its `RETURNING` rows as JSON.
///
/// PostgreSQL exposes a data-modifying CTE's columns only through a whole-row
/// reference and sqlx 0.9 keeps `PgColumn`'s name private, so the row is decoded
/// inside the database with `to_jsonb` and the registry's column names become
/// the JSON keys the legacy TypeScript callers read. The row count comes back
/// with it, so a wrapped write reports the same `rows` as the unwrapped one.
fn returning_statement(statement: &str) -> String {
    format!(
        "WITH erpx_owner AS ({statement}) \
         SELECT count(*)::text, \
                coalesce(jsonb_agg(to_jsonb(erpx_owner)), '[]'::jsonb)::text \
         FROM erpx_owner"
    )
}

/// What the caller needs to know after a committed owner write.
#[derive(Clone, Debug, serde::Serialize)]
pub struct OwnerWriteOutcome {
    pub kind: String,
    pub rows: u64,
    /// The `RETURNING` rows of a registry statement that yields them. Empty for
    /// every other kind, so the wire shape of those replies is unchanged.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub returning: Vec<Value>,
}

fn owner_write_error(error: sqlx::Error) -> Error {
    if error
        .as_database_error()
        .and_then(|value| value.code())
        .as_deref()
        == Some("23505")
    {
        BusinessError::new(
            FailureKind::Conflict,
            "IDENTITY_OWNER_WRITE_CONFLICT",
            "The identity record changed. Reload and review again.",
        )
        .into()
    } else {
        Error::from(error)
    }
}

fn owner_write_invalid(code: &'static str) -> Error {
    Error::from(PersistenceError::new(code))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScopeRule {
    CompanyBind(usize),
    AppendCompany(&'static str),
    ClaimSweep,
    Global,
    Reject,
    PlatformOnly,
    Generated,
}

fn scope_rule(kind: &str) -> ScopeRule {
    match kind {
        INVITATION_INSERT | INVITATION_DELIVERY_INSERT => ScopeRule::CompanyBind(3),
        INVITATION_DELIVERY_REQUEUE => ScopeRule::CompanyBind(4),
        INVITATION_REVOKE | IAM_ASSIGNMENT_REVOKE | IAM_MEMBER_UPDATE => ScopeRule::CompanyBind(2),
        IAM_GRANT_INSERT
        | IAM_REVIEW_INSERT
        | IAM_RECEIPT_INSERT
        | IAM_AUDIT_INSERT
        | IAM_REVOKED_SESSION_INSERT
        | IAM_MIGRATION_RECORD
        | DIRECTORY_OPERATION_INSERT => ScopeRule::CompanyBind(1),
        IAM_ROLE_UPDATE => ScopeRule::CompanyBind(3),
        INVITATION_DELIVERY_CANCEL_SUPERSEDED => ScopeRule::AppendCompany("i.company_id"),
        INVITATION_SUPERSEDE
        | INVITATION_DELIVERY_CANCEL
        | INVITATION_DELIVERY_PROMOTE
        | INVITATION_DELIVERY_REJECT
        | INVITATION_DELIVERY_RECOVER
        | INVITATION_DELIVERY_CANCEL_UNAVAILABLE
        | INVITATION_DELIVERY_SENT
        | INVITATION_DELIVERY_FAILED
        | IAM_MIGRATION_MARK
        | PEOPLE_TEMPLATE_ATTRIBUTE_UPDATE
        | PEOPLE_DIRECTORY_FACT_UPDATE
        | PAYROLL_OWNER_FACT_UPDATE
        | DEPARTMENT_RELOCATION_UPDATE => ScopeRule::AppendCompany("company_id"),
        INVITATION_DELIVERY_CLAIM => ScopeRule::ClaimSweep,
        DIRECTORY_MEMBERSHIP_REVOKE
        | DIRECTORY_MEMBERSHIP_DELETE
        | DIRECTORY_MEMBERSHIP_TRACK
        | "w_e38263fec07c"
        | "w_13b4ed2f8cc9"
        | "w_eb1c107068b8" => ScopeRule::Reject,
        "w_b56d93903546" => ScopeRule::PlatformOnly,
        "w_4db5f896c556" => ScopeRule::CompanyBind(1),
        ACCOUNT_PREFERENCE_INSERT
        | ACCOUNT_PREFERENCE_UPDATE
        | ACCOUNT_USER_NAME_UPDATE
        | TIME_PREFERENCE_INSERT
        | TIME_PREFERENCE_UPDATE
        | IAM_THROTTLE_INCREMENT
        | IAM_SESSION_DELETE
        | SSO_BINDING_INSERT
        | SSO_TRANSACTION_INSERT
        | SSO_GRANT_INSERT
        | SSO_SESSION_INSERT
        | SSO_TRANSACTION_CONSUME
        | SSO_GRANT_CONSUME
        | PROVIDER_CONTEXT_INSERT
        | PROVIDER_CONTEXT_UPDATE
        | WORKSPACE_PREFERENCE_UPSERT
        | BETA_INVITATION_INSERT
        | BETA_STATE_UPDATE
        | BETA_ONBOARDING_EFFECT
        | PEOPLE_LIFECYCLE_EFFECT => ScopeRule::Global,
        _ => ScopeRule::Generated,
    }
}

fn scope_error() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "IDENTITY_OWNER_WRITE_COMPANY_SCOPE",
        "The identity write is outside the company scope.",
    )
    .into()
}

const COMPANY_TABLES: &[&str] = &[
    "iam_roles",
    "iam_role_revisions",
    "iam_members",
    "iam_connections",
    "iam_groups",
    "iam_identities",
    "iam_reviews",
    "iam_audit",
    "iam_receipts",
    "iam_grants",
    "iam_migrations",
    "iam_revoked_sessions",
    "iam_mappings",
    "assignments",
    "account_invitations",
    "account_invitation_delivery_jobs",
    "organization_gpo_rules",
    "organization_gpo_previews",
    "position_gpo_policies",
    "position_gpo_revisions",
    "position_gpo_tasks",
    "active_work_contexts",
    "people_directory_operations",
    "people_directory_membership_sources",
    "account_recovery_delivery_jobs",
    "um_attributes",
    "um_groups",
    "um_history",
];

const GLOBAL_TABLES: &[&str] = &[
    "session",
    "user",
    "account",
    "verification",
    "principals",
    "sso_session_bindings",
    "sso_browser_transactions",
    "sso_authorization_grants",
    "admin_provider_contexts",
    "account_preferences",
    "account_time_preferences",
    "account_workspace_preferences",
    "iam_throttles",
    "beta_invitations",
    "beta_requests",
    "beta_onboarding_effects",
    "people_lifecycle_effects",
];

fn target_table(statement: &str) -> Option<String> {
    let upper = statement.to_ascii_uppercase();
    for marker in ["INSERT INTO ", "DELETE FROM ", "UPDATE "] {
        if let Some(start) = upper.find(marker) {
            let rest = &statement[start + marker.len()..];
            let token: String = rest
                .trim_start()
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '"' | '.'))
                .collect();
            let name = token.rsplit('.').next().unwrap_or_default().trim_matches('"');
            if !name.is_empty() {
                return Some(name.to_ascii_lowercase());
            }
        }
    }
    None
}

fn bind_ordinal_before(statement: &str, byte: usize) -> usize {
    statement[..byte].matches('?').count()
}

fn split_top_level_with_offsets(text: &str) -> Vec<(String, usize)> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut depth = 0i32;
    let mut quoted = false;
    let mut start = 0usize;
    let mut chars = text.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        if quoted {
            current.push(ch);
            if ch == '\'' {
                if chars.peek().is_some_and(|(_, next)| *next == '\'') {
                    current.push(chars.next().unwrap().1);
                } else {
                    quoted = false;
                }
            }
            continue;
        }
        match ch {
            '\'' => {
                quoted = true;
                current.push(ch);
            }
            '(' => {
                depth += 1;
                current.push(ch);
            }
            ')' => {
                depth -= 1;
                current.push(ch);
            }
            ',' if depth == 0 => {
                let raw = &text[start..at];
                let offset = start + (raw.len() - raw.trim_start().len());
                items.push((current.trim().to_owned(), offset));
                current = String::new();
                start = at + ch.len_utf8();
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() || !items.is_empty() {
        let raw = &text[start..];
        let offset = start + (raw.len() - raw.trim_start().len());
        items.push((current.trim().to_owned(), offset));
    }
    items
}

fn split_top_level(text: &str) -> Vec<String> {
    split_top_level_with_offsets(text)
        .into_iter()
        .map(|(item, _)| item)
        .collect()
}

fn matching_paren(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut quoted = false;
    let mut chars = text[open..].char_indices().peekable();
    while let Some((rel, ch)) = chars.next() {
        if quoted {
            if ch == '\'' {
                if chars.peek().is_some_and(|(_, next)| *next == '\'') {
                    chars.next();
                } else {
                    quoted = false;
                }
            }
            continue;
        }
        match ch {
            '\'' => quoted = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + rel);
                }
            }
            _ => {}
        }
    }
    None
}

fn upsert_guard_ok(statement: &str) -> bool {
    let upper = statement.to_ascii_uppercase();
    let Some(conflict_at) = upper.find("ON CONFLICT") else {
        return true;
    };
    let Some(update_rel) = upper[conflict_at..].find("DO UPDATE") else {
        return true;
    };
    let update_at = conflict_at + update_rel;
    let Some(table) = target_table(statement) else {
        return true;
    };
    if !COMPANY_TABLES.contains(&table.as_str()) {
        return true;
    }
    let segment = &statement[conflict_at + "ON CONFLICT".len()..update_at];
    if let Some(open) = segment.find('(') {
        if let Some(close_rel) = segment[open..].find(')') {
            let targets = split_top_level(&segment[open + 1..open + close_rel]);
            if targets
                .iter()
                .any(|c| c.trim_matches('"').eq_ignore_ascii_case("company_id"))
            {
                return true;
            }
        }
    }
    let compact: String = upper.chars().filter(|ch| !ch.is_whitespace()).collect();
    let qualified = format!("WHERE{}.COMPANY_ID=EXCLUDED.COMPANY_ID", table.to_ascii_uppercase());
    compact.contains(&qualified) || compact.contains("WHERECOMPANY_ID=EXCLUDED.COMPANY_ID")
}

fn verify_company_bind(values: &[Value], index: usize, scope: &str) -> Result<(), Error> {
    match values.get(index).and_then(Value::as_str) {
        Some(company) if company == scope => Ok(()),
        _ => Err(scope_error()),
    }
}

fn generated_scope_ok(statement: &str, values: &[Value], scope: &str) -> Result<(), Error> {
    if !upsert_guard_ok(statement) {
        return Err(scope_error());
    }
    let upper = statement.to_ascii_uppercase();
    if let Some(insert_at) = upper.find("INSERT INTO") {
        let after = &statement[insert_at + "INSERT INTO".len()..];
        if let Some(open) = after.find('(') {
            let table_part = &after[..open];
            if !table_part.to_ascii_uppercase().contains("SELECT") {
                if let Some(close) = after[open..].find(')') {
                    let columns = split_top_level(&after[open + 1..open + close]);
                    if let Some(position) = columns
                        .iter()
                        .position(|c| c.trim_matches('"').eq_ignore_ascii_case("company_id"))
                    {
                        let values_at = insert_at
                            + "INSERT INTO".len()
                            + open
                            + close
                            + 1;
                        let tail = &statement[values_at..];
                        let tail_upper = tail.to_ascii_uppercase();
                        if let Some(vat) = tail_upper.find("VALUES") {
                            let vtail = &tail[vat + "VALUES".len()..];
                            if let Some(vopen) = vtail.find('(') {
                                if let Some(vclose_rel) = vtail[vopen..].find(')') {
                                    let items = split_top_level_with_offsets(
                                        &vtail[vopen + 1..vopen + vclose_rel],
                                    );
                                    let item = items
                                        .get(position)
                                        .map(|(text, _)| text.as_str())
                                        .unwrap_or("");
                                    let item = item.trim();
                                    if item == "?" {
                                        let byte = values_at
                                            + vat
                                            + "VALUES".len()
                                            + vopen
                                            + 1
                                            + items[position].1;
                                        return verify_company_bind(
                                            values,
                                            bind_ordinal_before(statement, byte),
                                            scope,
                                        );
                                    }
                                    if let Some(digits) = item.strip_prefix('$').map(|d| {
                                        d.chars().take_while(|c| c.is_ascii_digit()).collect::<String>()
                                    }) {
                                        if let Ok(n) = digits.parse::<usize>() {
                                            if n >= 1 {
                                                return verify_company_bind(values, n - 1, scope);
                                            }
                                        }
                                        return Err(scope_error());
                                    }
                                    if let Some(literal) =
                                        item.strip_prefix('\'').and_then(|i| i.strip_suffix('\''))
                                    {
                                        return if literal == scope {
                                            Ok(())
                                        } else {
                                            Err(scope_error())
                                        };
                                    }
                                    return Err(scope_error());
                                }
                            }
                        }
                        return Err(scope_error());
                    }
                }
            }
        }
    }
    let mut verified: Vec<usize> = Vec::new();
    let mut search_from = 0usize;
    while let Some(rel) = upper[search_from..].find("COMPANY_ID") {
        let at = search_from + rel;
        let tail = &upper[at + "COMPANY_ID".len()..];
        let tail = tail.trim_start_matches(|ch| ch == '.' || ch == ' ');
        let tail_offset = (at + "COMPANY_ID".len())
            + (upper[at + "COMPANY_ID".len()..].len() - tail.len());
        if let Some(rest) = tail.strip_prefix('=') {
            let rest_trim = rest.trim_start_matches(' ');
            let bind_at = tail_offset + 1 + (rest.len() - rest_trim.len());
            let bind = if rest_trim.starts_with('?') {
                Some(bind_ordinal_before(statement, bind_at))
            } else if let Some(d) = rest_trim.strip_prefix('$') {
                d.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| n.checked_sub(1))
            } else {
                None
            };
            match bind {
                Some(index) => verified.push(index),
                None => return Err(scope_error()),
            }
        } else if tail.starts_with("IN") {
            let segment = &statement[tail_offset..];
            let Some(open_rel) = segment.find('(') else {
                return Err(scope_error());
            };
            if !segment[..open_rel].trim().eq_ignore_ascii_case("IN") {
                return Err(scope_error());
            }
            let Some(close_rel) = matching_paren(statement, tail_offset + open_rel) else {
                return Err(scope_error());
            };
            let inner_start = tail_offset + open_rel + 1;
            let list = &statement[inner_start..close_rel];
            if !list.trim().to_ascii_uppercase().starts_with("SELECT") {
                let items = split_top_level_with_offsets(list);
                if items.is_empty() {
                    return Err(scope_error());
                }
                for (item, offset) in items {
                    let item = item.trim();
                    if item.starts_with('?') {
                        verified.push(bind_ordinal_before(statement, inner_start + offset));
                    } else if let Some(digits) = item.strip_prefix('$') {
                        let digits: String =
                            digits.chars().take_while(|c| c.is_ascii_digit()).collect();
                        match digits.parse::<usize>() {
                            Ok(n) if n >= 1 => verified.push(n - 1),
                            _ => return Err(scope_error()),
                        }
                    } else if item.starts_with('\'') {
                        let mut literal = String::new();
                        let mut closed = false;
                        let mut lit_chars = item[1..].chars().peekable();
                        while let Some(ch) = lit_chars.next() {
                            if ch == '\'' {
                                if lit_chars.peek() == Some(&'\'') {
                                    literal.push(lit_chars.next().unwrap());
                                    continue;
                                }
                                closed = true;
                                break;
                            }
                            literal.push(ch);
                        }
                        if !closed || literal == "*" || literal != scope {
                            return Err(scope_error());
                        }
                    } else {
                        return Err(scope_error());
                    }
                }
            }
        }
        search_from = at + "COMPANY_ID".len();
    }
    if !verified.is_empty() {
        for index in verified {
            verify_company_bind(values, index, scope)?;
        }
        return Ok(());
    }
    let target = target_table(statement);
    if target
        .as_deref()
        .is_some_and(|t| COMPANY_TABLES.contains(&t))
    {
        return Err(scope_error());
    }
    if target
        .as_deref()
        .is_some_and(|t| GLOBAL_TABLES.contains(&t))
    {
        return Ok(());
    }
    Err(scope_error())
}

fn returning_start(statement: &str) -> Option<usize> {
    let bytes = statement.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\'' | b'"' => {
                let quote = bytes[index];
                index += 1;
                while index < bytes.len() {
                    if bytes[index] != quote {
                        index += 1;
                        continue;
                    }
                    if bytes.get(index + 1) == Some(&quote) {
                        index += 2;
                        continue;
                    }
                    index += 1;
                    break;
                }
            }
            b'-' if bytes.get(index + 1) == Some(&b'-') => {
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                index += 2;
                while index + 1 < bytes.len() && bytes[index..index + 2] != *b"*/" {
                    index += 1;
                }
                index = (index + 2).min(bytes.len());
            }
            b'r' | b'R' if word(statement, index, "returning") => return Some(index),
            _ => index += 1,
        }
    }
    None
}

fn request_hash(scope: &str, actor: &str, kind: &str, values: &[Value]) -> String {
    use sha2::{Digest, Sha256};
    let canonical = serde_json::json!([scope, actor, kind, values]).to_string();
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(canonical.as_bytes()) {
        use std::fmt::Write;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn stored_outcome(kind: &str, result: &Value) -> Result<OwnerWriteOutcome, Error> {
    let rows = result
        .get("rows")
        .and_then(Value::as_u64)
        .ok_or_else(|| owner_write_invalid("IDENTITY_OWNER_WRITE_RECEIPT_INVALID"))?;
    let returning = match result.get("returning") {
        None => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => {
            return Err(owner_write_invalid("IDENTITY_OWNER_WRITE_RECEIPT_INVALID"));
        }
    };
    if result.get("kind").and_then(Value::as_str) != Some(kind) {
        return Err(owner_write_invalid("IDENTITY_OWNER_WRITE_RECEIPT_INVALID"));
    }
    Ok(OwnerWriteOutcome {
        kind: kind.to_owned(),
        rows,
        returning,
    })
}

/// Execute one owner write kind on the caller-owned serializable unit and
/// commit its receipt/audit/outbox ledger rows in the same transaction.
pub async fn execute(
    connection: &mut PgConnection,
    scope: &str,
    actor: &str,
    kind: &str,
    values: &[Value],
    now: i64,
    key: &str,
) -> Result<OwnerWriteOutcome, Error> {
    ready(connection).await?;
    if !supported(kind) || values.is_empty() || values.len() > 64 {
        return Err(invalid().into());
    }
    let bounded = |text: &str| {
        !text.is_empty() && text.chars().count() <= 200 && !text.chars().any(char::is_control)
    };
    if !bounded(scope) || !bounded(actor) || !bounded(key) {
        return Err(invalid().into());
    }
    let statement = sql(kind).ok_or_else(invalid)?;
    // Legacy statements use `?` markers; PostgreSQL-native kinds already carry
    // `$n`. Both are owner-owned literals; only values arrive from the caller.
    let dollar = statement.contains("$1");
    let expected = if dollar {
        statement
            .match_indices('$')
            .filter_map(|(index, _)| {
                statement[index + 1..]
                    .chars()
                    .take_while(|ch| ch.is_ascii_digit())
                    .collect::<String>()
                    .parse::<usize>()
                    .ok()
            })
            .max()
            .unwrap_or(0)
    } else {
        statement.matches('?').count()
    };
    if values.len() != expected {
        return Err(invalid().into());
    }
    let (raw, bound): (String, Vec<Value>) = match scope_rule(kind) {
        ScopeRule::CompanyBind(index) => {
            verify_company_bind(values, index, scope)?;
            (statement.to_owned(), values.to_vec())
        }
        ScopeRule::AppendCompany(predicate) => {
            let at = returning_start(statement).unwrap_or(statement.len());
            let mut next = statement[..at].trim_end().to_owned();
            next.push_str(&format!(" AND {predicate}=? "));
            next.push_str(&statement[at..]);
            let mut bound = values.to_vec();
            bound.push(Value::String(scope.to_owned()));
            (next, bound)
        }
        ScopeRule::ClaimSweep => {
            let Some(at) = statement.find(" ORDER BY created_at,id") else {
                return Err(scope_error());
            };
            let scope_at = statement[..at].matches('?').count();
            let mut next = statement[..at].to_owned();
            next.push_str(" AND company_id=?");
            next.push_str(&statement[at..]);
            let mut bound = values.to_vec();
            bound.insert(scope_at, Value::String(scope.to_owned()));
            (next, bound)
        }
        ScopeRule::Reject => return Err(scope_error()),
        ScopeRule::PlatformOnly => {
            if scope != "platform" {
                return Err(scope_error());
            }
            (statement.to_owned(), values.to_vec())
        }
        ScopeRule::Global => (statement.to_owned(), values.to_vec()),
        ScopeRule::Generated => {
            generated_scope_ok(statement, values, scope)?;
            (statement.to_owned(), values.to_vec())
        }
    };
    let rendered = if raw.contains("$1") {
        raw.clone()
    } else {
        positional(&raw)
    };
    let casts = declared_casts(&rendered, bound.len());
    let hash = request_hash(scope, actor, kind, values);
    let receipt_id = format!("identity-write-{scope}-{key}");
    let existing = sqlx::query("SELECT request_hash,result FROM iam_receipts WHERE id=$1")
        .bind(&receipt_id)
        .fetch_optional(&mut *connection)
        .await?;
    if let Some(row) = existing {
        let stored_hash: String = row.try_get("request_hash").map_err(owner_write_error)?;
        if stored_hash != hash {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "This command was already used for a different write.",
            )
            .into());
        }
        let result: Value = row.try_get("result").map_err(owner_write_error)?;
        if result.as_object().is_some_and(|o| !o.is_empty()) {
            return stored_outcome(kind, &result);
        }
        return Err(owner_write_invalid("IDENTITY_OWNER_WRITE_RECEIPT_PENDING"));
    }
    let claimed = sqlx::query(
        "INSERT INTO iam_receipts(id,company_id,actor_id,request_hash,result,created_at) \
         VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(id) DO NOTHING",
    )
    .bind(&receipt_id)
    .bind(scope)
    .bind(actor)
    .bind(&hash)
    .bind(serde_json::json!({}))
    .bind(now)
    .execute(&mut *connection)
    .await?
    .rows_affected();
    if claimed != 1 {
        let existing = sqlx::query("SELECT request_hash,result FROM iam_receipts WHERE id=$1")
            .bind(&receipt_id)
            .fetch_optional(&mut *connection)
            .await?;
        if let Some(row) = existing {
            let stored_hash: String = row.try_get("request_hash").map_err(owner_write_error)?;
            if stored_hash == hash {
                let result: Value = row.try_get("result").map_err(owner_write_error)?;
                if result.as_object().is_some_and(|o| !o.is_empty()) {
                    return stored_outcome(kind, &result);
                }
                return Err(owner_write_invalid("IDENTITY_OWNER_WRITE_RECEIPT_PENDING"));
            }
        }
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command was already used for a different write.",
        )
        .into());
    }
    // A registry statement that yields `RETURNING` rows is wrapped so the
    // transport can carry the value the legacy `.first()` caller reads.
    let wrapped = returning(&rendered).then(|| returning_statement(&rendered));
    let source = wrapped.as_deref().unwrap_or(rendered.as_str()).to_owned();
    let mut query = sqlx::query(sqlx::AssertSqlSafe(source));
    for (index, value) in bound.iter().enumerate() {
        query = bind_value(query, value, casts.get(index).and_then(Option::as_deref))?;
    }
    let (rows, returning_rows) = match wrapped {
        Some(_) => {
            let row = query
                .fetch_one(&mut *connection)
                .await
                .map_err(owner_write_error)?;
            let count: String = row.try_get(0).map_err(owner_write_error)?;
            let payload: String = row.try_get(1).map_err(owner_write_error)?;
            (
                count
                    .parse::<u64>()
                    .map_err(|_| owner_write_invalid("IDENTITY_OWNER_WRITE_ROWS_INVALID"))?,
                serde_json::from_str::<Vec<Value>>(&payload)
                    .map_err(|_| owner_write_invalid("IDENTITY_OWNER_WRITE_RETURNING_INVALID"))?,
            )
        }
        None => (
            query
                .execute(&mut *connection)
                .await
                .map_err(owner_write_error)?
                .rows_affected(),
            Vec::new(),
        ),
    };

    let mut result = serde_json::json!({"kind": kind, "rows": rows});
    if !returning_rows.is_empty() {
        result["returning"] = serde_json::json!(returning_rows.clone());
    }
    let changed = sqlx::query("UPDATE iam_receipts SET result=$2 WHERE id=$1")
        .bind(&receipt_id)
        .bind(&result)
        .execute(&mut *connection)
        .await?
        .rows_affected();
    if changed != 1 {
        return Err(owner_write_invalid("IDENTITY_OWNER_WRITE_RECEIPT_MISSING"));
    }
    let audit = serde_json::json!({"kind": kind, "rows": rows});
    sqlx::query(
        "INSERT INTO iam_audit(id,company_id,actor_id,assignment_id,action,target_id,evidence,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("identity-write-audit-{scope}-{key}"))
    .bind(scope)
    .bind(actor)
    .bind(actor)
    .bind(kind)
    .bind(key)
    .bind(&audit)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO iam_audit(id,company_id,actor_id,assignment_id,action,target_id,evidence,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("identity-write-outbox-{scope}-{key}"))
    .bind(scope)
    .bind(actor)
    .bind(actor)
    .bind(format!("identity.write.{kind}"))
    .bind(key)
    .bind(&result)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(OwnerWriteOutcome {
        kind: kind.to_owned(),
        rows,
        returning: returning_rows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_allow_listed_and_parameterized() {
        for kind in KINDS {
            assert!(supported(kind), "kind must be allow listed: {kind}");
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(
                statement.contains('?'),
                "write must be parameterized: {kind}"
            );
        }
    }

    #[test]
    fn unknown_kinds_are_rejected() {
        assert!(!supported("not_an_identity_write"));
        assert!(sql("not_an_identity_write").is_none());
    }

    #[test]
    fn placeholders_become_positional_parameters() {
        assert_eq!(
            positional("INSERT INTO t(a,b) VALUES(?,?)"),
            "INSERT INTO t(a,b) VALUES($1,$2)"
        );
        assert_eq!(
            positional("UPDATE t SET a=? WHERE b=? AND c=?"),
            "UPDATE t SET a=$1 WHERE b=$2 AND c=$3"
        );
    }

    #[test]
    fn invitation_insert_has_fifteen_parameters() {
        assert_eq!(sql(INVITATION_INSERT).unwrap().matches('?').count(), 15);
    }

    #[test]
    fn returning_scan_reads_only_real_clauses() {
        assert!(returning("UPDATE t SET a=1 RETURNING id"));
        assert!(returning("update t set a=1 rEtUrNiNg id"));
        assert!(!returning("UPDATE t SET a=1"));
        assert!(!returning("SELECT 'returning'"));
        assert!(!returning("SELECT \"returning\" FROM t"));
        assert!(!returning("UPDATE t SET a=1 -- RETURNING id"));
        assert!(!returning("UPDATE t /* RETURNING id */ SET a=1"));
        assert!(!returning("SELECT returning_id FROM t"));
        assert!(!returning("SELECT * FROM returning_orders"));
    }

    #[test]
    fn returning_scan_matches_every_registry_statement() {
        let mut detected = 0;
        for kind in KINDS
            .iter()
            .chain(crate::adapters::identity_write_generated::GENERATED_KINDS.iter())
        {
            let statement = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            let token = statement.to_lowercase().contains("returning");
            assert_eq!(
                returning(statement),
                token,
                "scan disagrees with the registry token for {kind}"
            );
            if !token {
                continue;
            }
            detected += 1;
            // A detected clause must be the statement's final clause: after the
            // token only a column list may follow, so a false positive would be
            // rejected by PostgreSQL instead of silently wrapping a plain write.
            let index = statement.to_lowercase().find("returning").unwrap();
            let tail = statement[index + "returning".len()..].trim();
            assert!(!tail.is_empty(), "RETURNING needs a column list: {kind}");
            assert!(
                tail.bytes().all(|byte| byte.is_ascii_alphanumeric()
                    || matches!(byte, b'_' | b'"' | b',' | b'*' | b' ')),
                "RETURNING must be the trailing clause of {kind}: {tail:?}"
            );
        }
        assert!(detected > 0, "the registry must contain RETURNING writes");
    }

    #[test]
    fn every_legacy_first_caller_kind_yields_rows() {
        for kind in [
            IAM_THROTTLE_INCREMENT,
            "w_a2e9726082b9",
            "w_b56d93903546",
            "w_44ab5b3afcae",
            "w_ab23e7e4dc0e",
        ] {
            assert!(
                returning(sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"))),
                "{kind} must yield RETURNING rows"
            );
        }
    }

    #[test]
    fn every_hand_kind_has_a_scope_rule() {
        for kind in KINDS {
            assert_ne!(scope_rule(kind), ScopeRule::Generated, "{kind}");
        }
        assert_eq!(scope_rule(INVITATION_INSERT), ScopeRule::CompanyBind(3));
        assert_eq!(scope_rule(IAM_ROLE_UPDATE), ScopeRule::CompanyBind(3));
        assert_eq!(
            scope_rule(INVITATION_DELIVERY_CANCEL_SUPERSEDED),
            ScopeRule::AppendCompany("i.company_id")
        );
        assert_eq!(scope_rule(INVITATION_DELIVERY_CLAIM), ScopeRule::ClaimSweep);
        assert_eq!(scope_rule(DIRECTORY_MEMBERSHIP_DELETE), ScopeRule::Reject);
        assert_eq!(scope_rule(IAM_THROTTLE_INCREMENT), ScopeRule::Global);
        assert_eq!(scope_rule("w_e38263fec07c"), ScopeRule::Reject);
        assert_eq!(scope_rule("w_13b4ed2f8cc9"), ScopeRule::Reject);
        assert_eq!(scope_rule("w_eb1c107068b8"), ScopeRule::Reject);
        assert_eq!(scope_rule("w_b56d93903546"), ScopeRule::PlatformOnly);
        assert_eq!(scope_rule("w_4db5f896c556"), ScopeRule::CompanyBind(1));
    }

    #[test]
    fn company_bind_verification_pins_the_scope_value() {
        let values = vec![
            Value::from("i1"),
            Value::from("tok"),
            Value::from("holding-1"),
            Value::from("company-1"),
            Value::from("person-1"),
        ];
        assert!(verify_company_bind(&values, 3, "company-1").is_ok());
        assert!(verify_company_bind(&values, 3, "company-2").is_err());
        assert!(verify_company_bind(&values, 9, "company-1").is_err());
        let numeric = vec![Value::from(7)];
        assert!(verify_company_bind(&numeric, 0, "7").is_err());
    }

    #[test]
    fn generated_scope_reads_insert_and_predicate_binds() {
        let insert = "INSERT INTO iam_members(company_id,user_id) VALUES(?,?)";
        assert!(generated_scope_ok(insert, &[Value::from("c1"), Value::from("u1")], "c1").is_ok());
        assert!(generated_scope_ok(insert, &[Value::from("c2"), Value::from("u1")], "c1").is_err());
        let dollar = "UPDATE iam_roles SET name=$1 WHERE company_id=$2 AND id=$3";
        assert!(generated_scope_ok(
            dollar,
            &[Value::from("n"), Value::from("c1"), Value::from("r1")],
            "c1"
        )
        .is_ok());
        assert!(generated_scope_ok(
            dollar,
            &[Value::from("n"), Value::from("c2"), Value::from("r1")],
            "c1"
        )
        .is_err());
        let scoped = "UPDATE iam_mappings SET status='revoked' WHERE id=$1 AND company_id=$2";
        assert!(generated_scope_ok(scoped, &[Value::from("m1"), Value::from("c1")], "c1").is_ok());
    }

    #[test]
    fn generated_scope_rejects_unverifiable_company_tables() {
        let unscoped = "UPDATE iam_identities SET user_id=$1 WHERE id=$2";
        assert!(generated_scope_ok(unscoped, &[Value::from("u1"), Value::from("i1")], "c1").is_err());
        let literal = "INSERT INTO iam_audit(id,company_id,actor_id) VALUES(?,'platform',?)";
        assert!(generated_scope_ok(literal, &[Value::from("a1"), Value::from("u1")], "c1").is_err());
        assert!(generated_scope_ok(literal, &[Value::from("a1"), Value::from("u1")], "platform").is_ok());
        let global = "DELETE FROM session WHERE id=? AND \"userId\"=?";
        assert!(generated_scope_ok(global, &[Value::from("s1"), Value::from("u1")], "c1").is_ok());
        let select_company = "INSERT INTO iam_revoked_sessions SELECT DISTINCT ?,company_id FROM assignments WHERE user_id=?";
        assert!(generated_scope_ok(
            select_company,
            &[Value::from("r1"), Value::from("u1")],
            "c1"
        )
        .is_err());
        let membership_delete =
            "DELETE FROM people_directory_membership_sources WHERE application_id=ANY($1::text[])";
        assert!(generated_scope_ok(membership_delete, &[serde_json::json!(["a1"])], "c1").is_err());
        assert!(
            generated_scope_ok(membership_delete, &[serde_json::json!(["a1"])], "platform").is_err()
        );
        let membership_insert =
            "INSERT INTO people_directory_membership_sources VALUES($1,$2,$3,'external',NULL,$4) ON CONFLICT DO NOTHING";
        assert!(generated_scope_ok(
            membership_insert,
            &[
                Value::from("c1"),
                Value::from("g1"),
                Value::from("m1"),
                Value::from(7)
            ],
            "c1"
        )
        .is_err());
        let recovery_claim = "UPDATE account_recovery_delivery_jobs SET state='running',attempts=attempts+1,lease_token=?,lease_until=?,updated_at=? WHERE id=(SELECT id FROM account_recovery_delivery_jobs WHERE state='queued' AND next_attempt_at<=? ORDER BY created_at,id FOR UPDATE SKIP LOCKED LIMIT 1) RETURNING id,user_id,url_ciphertext,attempts,expires_at";
        assert!(generated_scope_ok(
            recovery_claim,
            &[
                Value::from("lease"),
                Value::from(1),
                Value::from(1),
                Value::from(1)
            ],
            "c1"
        )
        .is_err());
        let unknown_table = "INSERT INTO iam_oidc_subjects VALUES(?,?,?,?)";
        assert!(generated_scope_ok(
            unknown_table,
            &[
                Value::from("conn"),
                Value::from("iss"),
                Value::from("sub"),
                Value::from("ext")
            ],
            "c1"
        )
        .is_err());
    }

    #[test]
    fn declared_casts_follow_positional_binds() {
        let casts = declared_casts(
            "DELETE FROM t WHERE a=ANY($1::text[]) AND b=$2::bigint AND c=$3 AND d=$4::jsonb",
            4,
        );
        assert_eq!(casts[0].as_deref(), Some("text[]"));
        assert_eq!(casts[1].as_deref(), Some("bigint"));
        assert_eq!(casts[2], None);
        assert_eq!(casts[3].as_deref(), Some("jsonb"));
        let literal = declared_casts("SELECT '?::int[]', $1::bigint[]", 1);
        assert_eq!(literal[0].as_deref(), Some("bigint[]"));
        let mixed = declared_casts("SELECT $2::text[], ?::int[]", 3);
        assert_eq!(mixed[0], None);
        assert_eq!(mixed[1].as_deref(), Some("text[]"));
        assert_eq!(mixed[2].as_deref(), Some("int[]"));
    }

    #[test]
    fn request_hash_binds_company_actor_kind_and_payload() {
        let values = vec![Value::from("a1")];
        let base = request_hash("c1", "u1", IAM_GRANT_INSERT, &values);
        assert_eq!(base, request_hash("c1", "u1", IAM_GRANT_INSERT, &values));
        assert_ne!(base, request_hash("c2", "u1", IAM_GRANT_INSERT, &values));
        assert_ne!(base, request_hash("c1", "u2", IAM_GRANT_INSERT, &values));
        assert_ne!(base, request_hash("c1", "u1", IAM_REVIEW_INSERT, &values));
        assert_ne!(
            base,
            request_hash("c1", "u1", IAM_GRANT_INSERT, &[Value::from("a2")])
        );
        assert_eq!(base.len(), 64);
    }

    #[test]
    fn stored_outcome_round_trip_pins_the_replay_shape() {
        let result = serde_json::json!({"kind": IAM_GRANT_INSERT, "rows": 1});
        let outcome = stored_outcome(IAM_GRANT_INSERT, &result).unwrap();
        assert_eq!(outcome.rows, 1);
        assert!(outcome.returning.is_empty());
        let with_rows =
            serde_json::json!({"kind": IAM_GRANT_INSERT, "rows": 2, "returning": [{"id": "x"}]});
        let outcome = stored_outcome(IAM_GRANT_INSERT, &with_rows).unwrap();
        assert_eq!(outcome.returning, vec![serde_json::json!({"id": "x"})]);
        assert!(stored_outcome(IAM_REVIEW_INSERT, &result).is_err());
        assert!(stored_outcome(IAM_GRANT_INSERT, &serde_json::json!({})).is_err());
    }

    #[test]
    fn cross_company_upsert_needs_company_guard() {
        let unguarded = "INSERT INTO organization_gpo_rules(id,company_id,version) VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET version=excluded.version";
        let foreign = [
            Value::from("rule-of-other-company"),
            Value::from("c1"),
            Value::from(2),
        ];
        assert!(generated_scope_ok(unguarded, &foreign, "c1").is_err());
        let guarded = format!("{unguarded} WHERE organization_gpo_rules.company_id=excluded.company_id");
        assert!(generated_scope_ok(&guarded, &foreign, "c1").is_ok());
        let targeted = "INSERT INTO iam_members(company_id,user_id) VALUES(?,?) ON CONFLICT(company_id,user_id) DO UPDATE SET user_id=excluded.user_id";
        assert!(generated_scope_ok(
            targeted,
            &[Value::from("c1"), Value::from("u1")],
            "c1"
        )
        .is_ok());
        let registry = sql("w_8b6f1cdbeb4b").unwrap();
        assert!(registry.contains("WHERE organization_gpo_rules.company_id=excluded.company_id"));
        let values = [
            Value::from("rule-of-other-company"),
            Value::from("c1"),
            Value::from("target-kind"),
            Value::from("target-1"),
            Value::from(1),
            Value::from(1),
            Value::from("conn-1"),
            Value::from("gpo-1"),
            Value::from("filter-1"),
            Value::from("ou-1"),
            Value::from("actor-1"),
            Value::from("reason-1"),
            Value::from(7),
        ];
        assert!(generated_scope_ok(registry, &values, "c1").is_ok());
    }

    #[test]
    fn generated_scope_rejects_wildcard_and_foreign_in_binds() {
        let wild = "UPDATE iam_roles SET name=? WHERE company_id IN ('*',?)";
        assert!(generated_scope_ok(
            wild,
            &[Value::from("n"), Value::from("c1")],
            "c1"
        )
        .is_err());
        let dollar_wild = "UPDATE iam_roles SET name=$1 WHERE company_id IN ('*',$2)";
        assert!(generated_scope_ok(
            dollar_wild,
            &[Value::from("n"), Value::from("c1")],
            "c1"
        )
        .is_err());
        let pair = "UPDATE iam_roles SET name=? WHERE company_id IN (?,?)";
        assert!(generated_scope_ok(
            pair,
            &[Value::from("n"), Value::from("c1"), Value::from("c2")],
            "c1"
        )
        .is_err());
        assert!(generated_scope_ok(
            pair,
            &[Value::from("n"), Value::from("c1"), Value::from("c1")],
            "c1"
        )
        .is_ok());
        let dollar_pair = "UPDATE iam_roles SET name=$1 WHERE company_id IN ($2,$3)";
        assert!(generated_scope_ok(
            dollar_pair,
            &[Value::from("n"), Value::from("c1"), Value::from("c2")],
            "c1"
        )
        .is_err());
        assert!(generated_scope_ok(
            dollar_pair,
            &[Value::from("n"), Value::from("c1"), Value::from("c1")],
            "c1"
        )
        .is_ok());
    }

    #[test]
    fn generated_scope_reads_spaced_insert_values() {
        assert_eq!(
            split_top_level_with_offsets("? , ? , ?"),
            vec![
                ("?".to_owned(), 0),
                ("?".to_owned(), 4),
                ("?".to_owned(), 8)
            ]
        );
        let spaced = "INSERT INTO iam_members(user_id,principal_id,company_id) VALUES(? , ? , ?)";
        assert!(generated_scope_ok(
            spaced,
            &[Value::from("u1"), Value::from("p1"), Value::from("c1")],
            "c1"
        )
        .is_ok());
        assert!(generated_scope_ok(
            spaced,
            &[Value::from("u1"), Value::from("p1"), Value::from("c2")],
            "c1"
        )
        .is_err());
    }

    #[test]
    fn bind_value_rejects_cast_array_mismatches() {
        let strings = serde_json::json!(["a", "b"]);
        assert!(bind_value(sqlx::query("SELECT $1"), &strings, Some("bigint[]")).is_err());
        let numbers = serde_json::json!([1, 2]);
        assert!(bind_value(sqlx::query("SELECT $1"), &numbers, Some("bool[]")).is_err());
        assert!(bind_value(sqlx::query("SELECT $1"), &numbers, Some("text[]")).is_err());
        assert!(bind_value(sqlx::query("SELECT $1"), &numbers, Some("bigint[]")).is_ok());
        assert!(bind_value(sqlx::query("SELECT $1"), &strings, Some("text[]")).is_ok());
        let flags = serde_json::json!([true, false]);
        assert!(bind_value(sqlx::query("SELECT $1"), &flags, Some("boolean[]")).is_ok());
    }

    #[test]
    fn returning_wrapper_keeps_the_statement_and_adds_json_rows() {
        let wrapped = returning_statement("UPDATE t SET a=$1 RETURNING id");
        assert!(wrapped.starts_with("WITH erpx_owner AS (UPDATE t SET a=$1 RETURNING id)"));
        assert!(wrapped.contains("count(*)::text"));
        assert!(wrapped.contains("jsonb_agg(to_jsonb(erpx_owner))"));
        assert!(wrapped.ends_with("FROM erpx_owner"));
    }
}
