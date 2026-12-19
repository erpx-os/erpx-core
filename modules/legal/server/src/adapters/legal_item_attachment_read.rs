//! Legal-owned `legal_item` attachment-read authorization for the Files
//! content authority, on the caller's already-open connection.
//!
//! This is the Rust facade for the TypeScript oracle
//! `legalAccess(actor, id, "legal.read")`
//! (`modules/files/.../attachments/policy.ts` -> `legal/access.ts` ->
//! `application/access.ts`): `legal.read` permission, current
//! selected-work scope, and Legal visibility (company, branch/department
//! selection, `internal` classification or membership, and the
//! `legal_requester` own-request rule). Visibility itself is the existing
//! owner read plan (`LEGAL_RD_VISIBLE_ITEM` /
//! `LEGAL_RD_VISIBLE_ITEM_REQUEST`, planned via `plan_legal_read`); no SQL
//! is duplicated here -- the planned `?` binds are only renumbered to
//! Postgres `$n` for `sqlx`.
//!
//! Boundaries the composition authority still owns on this same connection:
//! current-assignment freshness (its `SelectedAssignment` authorizer),
//! the purchased-capability / scheduled-release gate that the TypeScript
//! `access()` applies after visibility (`requireLegalItemPurchasedRead`),
//! Files route/source witness rechecks, and the audit row. An active Legal
//! hold does not deny an otherwise authorized read (holds preserve
//! content; they block destruction, see `domain/record_policy.rs`).
//! The caller connection must be in a SERIALIZABLE transaction, as for
//! the other Legal owner reads; no transaction is opened or committed here.
use crate::{
    adapters::native_read_plan::{
        LEGAL_RD_VISIBLE_ITEM, LEGAL_RD_VISIBLE_ITEM_REQUEST, plan_legal_read,
    },
    domain::record_policy::LegalRecordActor,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Contract version of this attachment-read facade.
pub const CONTRACT_VERSION: &str = "legal.legal-item-attachment-read.v1";

/// Files target type this facade authorizes.
pub const TARGET_TYPE: &str = "legal_item";

/// Purposes registered for `legal_item` attachments (Files policy registry).
pub const REGISTERED_PURPOSES: &[&str] = &["legal_document", "legal_portal_submission"];

/// Exact `legal_items` facts proven by the visibility read for one content
/// read. `version` is the target version the Files scope must carry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalItemAttachmentReadFacts {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub kind: String,
    pub classification: String,
    pub created_by: String,
    pub state: String,
    pub version: i64,
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_NOT_FOUND",
        "Legal record is unavailable in your current scope.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_FILE_READ_CHANGED",
        "The private file routing, evidence or current authority changed while it was being read.",
    )
}

/// Whether `purpose` is a registered `legal_item` attachment purpose.
pub fn is_registered_legal_item_attachment_purpose(purpose: &str) -> bool {
    REGISTERED_PURPOSES.contains(&purpose)
}

/// Registered Files component kind for `purpose`, if any:
/// `legal_document` is a `record`, `legal_portal_submission` is an `action`.
pub fn registered_component_kind(purpose: &str) -> Option<&'static str> {
    match purpose {
        "legal_document" => Some("record"),
        "legal_portal_submission" => Some("action"),
        _ => None,
    }
}

/// Pure permission/purpose decision, mirroring the retained oracle order:
/// the Files policy resolution rejects an unregistered purpose first
/// (422 `ATTACHMENT_POLICY_UNKNOWN`), then `legalAccess` requires
/// `legal.read` (403 `PERMISSION_REQUIRED`). Row visibility is not decided
/// here; it is the SQL predicate in the executed owner read plan.
pub fn authorize_legal_item_attachment_purpose(
    actor: &LegalRecordActor,
    purpose: &str,
) -> Result<(), BusinessError> {
    if !is_registered_legal_item_attachment_purpose(purpose) {
        return Err(BusinessError::invalid(
            "ATTACHMENT_POLICY_UNKNOWN",
            "This file purpose is not registered for the selected record and context.",
        ));
    }
    if !actor.permissions.contains("legal.read") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        ));
    }
    Ok(())
}

fn visible_kind(role: &str) -> &'static str {
    if role == "legal_requester" {
        LEGAL_RD_VISIBLE_ITEM_REQUEST
    } else {
        LEGAL_RD_VISIBLE_ITEM
    }
}

/// Positional binds of the visible-item plans, in owner-plan order:
/// `[id, company, branch, branch, department, department, user]`, plus a
/// trailing `user` (the `created_by` bind) for `legal_requester`.
fn bind_values(actor: &LegalRecordActor, id: &str) -> Vec<Value> {
    let branch = actor
        .branch_id
        .as_ref()
        .map_or(Value::Null, |v| json!(v.as_str()));
    let department = actor
        .department_id
        .as_ref()
        .map_or(Value::Null, |v| json!(v.as_str()));
    let mut values = vec![
        json!(id),
        json!(actor.company_id.as_str()),
        branch.clone(),
        branch,
        department.clone(),
        department,
        json!(actor.user_id.as_str()),
    ];
    if actor.role == "legal_requester" {
        values.push(json!(actor.user_id.as_str()));
    }
    values
}

/// Renumber the owner plan's `?` placeholders to Postgres `$n`.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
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

async fn require_transaction(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("LEGAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("LEGAL_SERIALIZABLE_TRANSACTION_REQUIRED").into());
    }
    Ok(())
}

fn facts_from_row(row: &sqlx::postgres::PgRow) -> Result<LegalItemAttachmentReadFacts, Error> {
    Ok(LegalItemAttachmentReadFacts {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        kind: row.try_get("kind")?,
        classification: row.try_get("classification")?,
        created_by: row.try_get("created_by")?,
        state: row.try_get("state")?,
        version: i64::from(row.try_get::<i32, _>("version")?),
    })
}

/// Visibility read only: the existing owner plan, whose predicate is the
/// retained `visibility()` rule. `None` means missing, foreign, out of
/// selected scope, non-member confidential, or (for `legal_requester`)
/// not the actor's own request.
async fn read_visible_facts(
    connection: &mut PgConnection,
    actor: &LegalRecordActor,
    id: &str,
) -> Result<Option<LegalItemAttachmentReadFacts>, Error> {
    let planned = plan_legal_read(visible_kind(&actor.role), &bind_values(actor, id))
        .map_err(Error::Business)?;
    let sql = positional(&planned.sql);
    let mut query = sqlx::query(AssertSqlSafe(sql.as_str()));
    for value in &planned.values {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Null => query.bind(Option::<String>::None),
            Value::Number(number) => query.bind(number.as_i64().unwrap_or_default()),
            _ => {
                return Err(Error::Business(BusinessError::new(
                    FailureKind::Unavailable,
                    "LEGAL_ITEM_ATTACHMENT_SOURCE_INVALID",
                    "The current Legal source is invalid.",
                )));
            }
        };
    }
    let row = query.fetch_optional(&mut *connection).await?;
    row.map(|row| facts_from_row(&row)).transpose()
}

/// Authorize one `legal_item` attachment *read* on the caller's connection
/// and return the exact proven target facts.
///
/// Failures: unregistered purpose is InvalidInput
/// `ATTACHMENT_POLICY_UNKNOWN`; a selected actor without `legal.read` is
/// Forbidden `PERMISSION_REQUIRED`; a missing or invisible item is
/// NotFound `LEGAL_NOT_FOUND` (the retained `legalAccess` outcome); a
/// non-serializable caller unit is a Persistence error
/// (`LEGAL_OWNER_TRANSACTION_REQUIRED` /
/// `LEGAL_SERIALIZABLE_TRANSACTION_REQUIRED`).
pub async fn authorize_legal_item_attachment_read(
    connection: &mut PgConnection,
    actor: &LegalRecordActor,
    id: &str,
    purpose: &str,
) -> Result<LegalItemAttachmentReadFacts, Error> {
    authorize_legal_item_attachment_purpose(actor, purpose)?;
    require_transaction(connection).await?;
    read_visible_facts(connection, actor, id)
        .await?
        .ok_or_else(|| Error::Business(not_found()))
}

/// Revalidate `facts` on the caller's connection after deferred effects,
/// before commit: the visible row must still be exactly the proven tuple
/// (id, company, branch, department, kind, classification, created_by,
/// state, version). Any drift, including the row leaving visibility,
/// fails with Conflict `ATTACHMENT_FILE_READ_CHANGED`, mirroring the
/// retained canonical deferred check.
pub async fn require_legal_item_attachment_read_current(
    connection: &mut PgConnection,
    actor: &LegalRecordActor,
    facts: &LegalItemAttachmentReadFacts,
) -> Result<(), Error> {
    require_transaction(connection).await?;
    match read_visible_facts(connection, actor, &facts.id).await? {
        Some(current) if &current == facts => Ok(()),
        _ => Err(Error::Business(changed())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_plan::legal_read_plan_sql;
    use erpx_platform_shared_server::public::{CompanyId, HoldingId, RecordId, UserId};
    use std::collections::BTreeSet;

    fn actor(
        role: &str,
        permissions: &[&str],
        branch: Option<&str>,
        department: Option<&str>,
    ) -> LegalRecordActor {
        LegalRecordActor {
            holding_id: HoldingId::new("holding").unwrap(),
            company_id: CompanyId::new("co1").unwrap(),
            user_id: UserId::new("reader1").unwrap(),
            branch_id: branch.map(|v| RecordId::new(v).unwrap()),
            department_id: department.map(|v| RecordId::new(v).unwrap()),
            role: role.into(),
            permissions: permissions
                .iter()
                .map(|v| (*v).to_owned())
                .collect::<BTreeSet<_>>(),
        }
    }

    fn reader() -> LegalRecordActor {
        actor("legal_counsel", &["legal.read"], Some("br1"), Some("de1"))
    }

    #[test]
    fn purposes_are_the_registered_legal_item_pair() {
        assert_eq!(TARGET_TYPE, "legal_item");
        assert!(is_registered_legal_item_attachment_purpose(
            "legal_document"
        ));
        assert!(is_registered_legal_item_attachment_purpose(
            "legal_portal_submission"
        ));
        assert!(!is_registered_legal_item_attachment_purpose("legal_export"));
        assert_eq!(registered_component_kind("legal_document"), Some("record"));
        assert_eq!(
            registered_component_kind("legal_portal_submission"),
            Some("action")
        );
        assert_eq!(registered_component_kind(""), None);
    }

    #[test]
    fn pure_decision_requires_registered_purpose_then_legal_read() {
        assert!(authorize_legal_item_attachment_purpose(&reader(), "legal_document").is_ok());
        assert!(
            authorize_legal_item_attachment_purpose(&reader(), "legal_portal_submission").is_ok()
        );
        let denied = authorize_legal_item_attachment_purpose(
            &actor("legal_counsel", &[], Some("br1"), Some("de1")),
            "legal_document",
        )
        .unwrap_err();
        assert_eq!(denied.kind, FailureKind::Forbidden);
        assert_eq!(denied.code, "PERMISSION_REQUIRED");
        let unknown = authorize_legal_item_attachment_purpose(&reader(), "other").unwrap_err();
        assert_eq!(unknown.kind, FailureKind::InvalidInput);
        assert_eq!(unknown.code, "ATTACHMENT_POLICY_UNKNOWN");
        // Purpose resolution precedes the permission check (Files oracle).
        let unknown_first = authorize_legal_item_attachment_purpose(
            &actor("legal_counsel", &[], None, None),
            "other",
        )
        .unwrap_err();
        assert_eq!(unknown_first.code, "ATTACHMENT_POLICY_UNKNOWN");
    }

    #[test]
    fn visible_kind_binds_and_plan_reuse_match_visibility_sql() {
        assert_eq!(visible_kind("legal_counsel"), LEGAL_RD_VISIBLE_ITEM);
        assert_eq!(
            visible_kind("legal_requester"),
            LEGAL_RD_VISIBLE_ITEM_REQUEST
        );
        let a = reader();
        let values = bind_values(&a, "item1");
        assert_eq!(
            values,
            vec![
                json!("item1"),
                json!("co1"),
                json!("br1"),
                json!("br1"),
                json!("de1"),
                json!("de1"),
                json!("reader1")
            ]
        );
        let planned =
            plan_legal_read(visible_kind(&a.role), &values).expect("visible plan must validate");
        assert_eq!(
            planned.sql,
            legal_read_plan_sql(LEGAL_RD_VISIBLE_ITEM).unwrap()
        );
        assert!(
            planned
                .sql
                .contains("(i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members")
        );
        let requester = actor("legal_requester", &["legal.read"], None, None);
        let values = bind_values(&requester, "item1");
        assert_eq!(values.len(), 8);
        assert_eq!(values[2], Value::Null);
        assert_eq!(values[4], Value::Null);
        assert_eq!(values[7], json!("reader1"));
        let planned = plan_legal_read(visible_kind(&requester.role), &values)
            .expect("request visible plan must validate");
        assert!(planned.sql.contains("i.kind='request' AND i.created_by=?"));
        assert_eq!(
            positional("a=? AND (?::text IS NULL OR b=?)"),
            "a=$1 AND ($2::text IS NULL OR b=$3)"
        );
    }

    fn code(error: &Error) -> &'static str {
        match error {
            Error::Business(error) => error.code,
            Error::Persistence(error) => error.code,
        }
    }

    #[tokio::test]
    async fn postgres_authorize_allow_and_deny_under_visibility() {
        let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            eprintln!("skipping legal item attachment read: ERPX_TEST_ADMIN_URL absent");
            return;
        };
        use sqlx::postgres::PgConnectOptions;
        use std::str::FromStr;
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert!(
            matches!(admin_options.get_port(), 5432 | 49152),
            "only the shared or ERPX macOS development PostgreSQL port is authorized"
        );
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let token = format!(
            "{:x}{:x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            std::process::id()
        );
        let name = format!("erpx_dev_rust_{token}");
        let mut admin = PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let run = async {
            let mut conn = PgConnection::connect_with(&admin_options.database(&name))
                .await
                .unwrap();
            sqlx::raw_sql(
                "CREATE TABLE legal_items(id text PRIMARY KEY,company_id text NOT NULL,branch_id text,department_id text,kind text NOT NULL,classification text NOT NULL,created_by text NOT NULL,state text NOT NULL,version integer NOT NULL);\
                 CREATE TABLE legal_members(item_id text NOT NULL,user_id text NOT NULL,access text NOT NULL);\
                 INSERT INTO legal_items VALUES\
                  ('item1','co1','br1','de1','contract','confidential','creator','draft',3),\
                  ('item2','co1','br1','de1','matter','internal','creator','draft',4),\
                  ('secret','co1','br1','de1','contract','confidential','creator','draft',5),\
                  ('ownreq','co1',NULL,NULL,'request','internal','reader1','draft',6),\
                  ('ownmatter','co1',NULL,NULL,'matter','internal','reader1','draft',7),\
                  ('otherreq','co1',NULL,NULL,'request','internal','someone','draft',8);\
                 INSERT INTO legal_members VALUES('item1','reader1','read')",
            )
            .execute(&mut conn)
            .await
            .unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let allowed = authorize_legal_item_attachment_read(
                &mut tx,
                &reader(),
                "item1",
                "legal_document",
            )
            .await;
            let portal = authorize_legal_item_attachment_read(
                &mut tx,
                &reader(),
                "item1",
                "legal_portal_submission",
            )
            .await
            .map(|facts| facts.version)
            .map_err(|e| code(&e));
            let internal = authorize_legal_item_attachment_read(
                &mut tx,
                &reader(),
                "item2",
                "legal_document",
            )
            .await
            .map(|facts| facts.version)
            .map_err(|e| code(&e));
            let no_perm = code(
                &authorize_legal_item_attachment_read(
                    &mut tx,
                    &actor("legal_counsel", &[], Some("br1"), Some("de1")),
                    "item1",
                    "legal_document",
                )
                .await
                .unwrap_err(),
            );
            let unknown = code(
                &authorize_legal_item_attachment_read(&mut tx, &reader(), "item1", "other")
                    .await
                    .unwrap_err(),
            );
            let non_member = code(
                &authorize_legal_item_attachment_read(&mut tx, &reader(), "secret", "legal_document")
                    .await
                    .unwrap_err(),
            );
            let wrong_branch = code(
                &authorize_legal_item_attachment_read(
                    &mut tx,
                    &actor("legal_counsel", &["legal.read"], Some("brX"), Some("de1")),
                    "item1",
                    "legal_document",
                )
                .await
                .unwrap_err(),
            );
            let wrong_company = code(
                &authorize_legal_item_attachment_read(
                    &mut tx,
                    &LegalRecordActor {
                        company_id: CompanyId::new("coX").unwrap(),
                        ..reader()
                    },
                    "item1",
                    "legal_document",
                )
                .await
                .unwrap_err(),
            );
            let requester_base = actor("legal_requester", &["legal.read"], None, None);
            let own_req = authorize_legal_item_attachment_read(
                &mut tx,
                &requester_base,
                "ownreq",
                "legal_document",
            )
            .await
            .map(|facts| facts.version)
            .map_err(|e| code(&e));
            let own_matter = code(
                &authorize_legal_item_attachment_read(
                    &mut tx,
                    &requester_base,
                    "ownmatter",
                    "legal_document",
                )
                .await
                .unwrap_err(),
            );
            let other_req = code(
                &authorize_legal_item_attachment_read(
                    &mut tx,
                    &requester_base,
                    "otherreq",
                    "legal_document",
                )
                .await
                .unwrap_err(),
            );
            let facts = allowed.as_ref().expect("allowed facts retained").clone();
            let current_before = require_legal_item_attachment_read_current(&mut tx, &reader(), &facts)
                .await
                .map_err(|e| code(&e));
            sqlx::query("UPDATE legal_items SET version=4 WHERE id='item1'")
                .execute(&mut *tx)
                .await
                .unwrap();
            let current_after = code(
                &require_legal_item_attachment_read_current(&mut tx, &reader(), &facts)
                    .await
                    .unwrap_err(),
            );
            tx.rollback().await.unwrap();
            conn.close().await.unwrap();
            (
                allowed,
                portal,
                internal,
                no_perm,
                unknown,
                non_member,
                wrong_branch,
                wrong_company,
                own_req,
                own_matter,
                other_req,
                current_before,
                current_after,
            )
        }
        .await;
        sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
            .unwrap();
        admin.close().await.unwrap();
        let (
            allowed,
            portal,
            internal,
            no_perm,
            unknown,
            non_member,
            wrong_branch,
            wrong_company,
            own_req,
            own_matter,
            other_req,
            current_before,
            current_after,
        ) = run;
        let facts = allowed.expect("confidential member read is allowed");
        assert_eq!(facts.id, "item1");
        assert_eq!(facts.company_id, "co1");
        assert_eq!(facts.branch_id.as_deref(), Some("br1"));
        assert_eq!(facts.department_id.as_deref(), Some("de1"));
        assert_eq!(facts.kind, "contract");
        assert_eq!(facts.classification, "confidential");
        assert_eq!(facts.created_by, "creator");
        assert_eq!(facts.state, "draft");
        assert_eq!(facts.version, 3);
        assert_eq!(portal, Ok(3));
        assert_eq!(internal, Ok(4));
        assert_eq!(no_perm, "PERMISSION_REQUIRED");
        assert_eq!(unknown, "ATTACHMENT_POLICY_UNKNOWN");
        assert_eq!(non_member, "LEGAL_NOT_FOUND");
        assert_eq!(wrong_branch, "LEGAL_NOT_FOUND");
        assert_eq!(wrong_company, "LEGAL_NOT_FOUND");
        assert_eq!(own_req, Ok(6));
        assert_eq!(own_matter, "LEGAL_NOT_FOUND");
        assert_eq!(other_req, "LEGAL_NOT_FOUND");
        assert_eq!(current_before, Ok(()));
        assert_eq!(current_after, "ATTACHMENT_FILE_READ_CHANGED");
    }
}
