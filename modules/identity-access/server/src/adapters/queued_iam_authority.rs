//! Owner-local steps 6–7 of `requireQueuedCommandAuthority`
//! (`adapters/queued-command-authority.ts`): the `loadIamAuthority`
//! re-read and its captured-field comparisons (step 6), then the
//! `hasPermission` registry re-check against the freshly loaded
//! authority (step 7). Executes the registered
//! [`SQL_IAM_AUTHORITY_COMPANY`] / [`SQL_IAM_AUTHORITY_PLATFORM`]
//! plan verbatim (renumbered) on the caller's connection — the
//! platform plan is selected exactly when `company_id == "platform"`,
//! as in `readIamAuthorityFacts` — binds
//! `[company_id, user_id, role_id, session_id?, observed_now]`, and
//! applies the `createIamAuthority` denials over the decoded facts
//! in retained order (`ROLE_UNAVAILABLE` → `IDENTITY_SUSPENDED` →
//! `DIRECTORY_ACCESS_UNAVAILABLE` → `EMERGENCY_ACCESS_REQUIRED`),
//! then the pure step-6/7 decisions in
//! `crate::domain::queued_iam_authority`.
//!
//! Pairing with the landed queued steps 1–2/8
//! (`require_queued_permission_authority_pre_version` /
//! `require_queued_account_authority_pre_version`, then
//! `queued_assignment_version`): composition runs this fn in
//! retained order between the pre-version phase and the version
//! stamp, giving exact TS precedence (plan → context → IAM fields
//! → permission → version). The combined landed fns keep their
//! landed plan → context → version order for existing callers.
use super::control_read_plan::{SQL_IAM_AUTHORITY_COMPANY, SQL_IAM_AUTHORITY_PLATFORM, renumber};
use super::deployment_edition::queued_deployment_edition;
use super::permission_catalog::permission_catalog;
use crate::domain::effective_authority::effective_authority_permissions;
use crate::domain::queued_iam_authority::{
    CapturedIamAuthority, CurrentIamAuthority, compare_queued_iam_fields, queued_fresh_until,
    queued_person_user_ids, require_queued_permission_in_edition,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Inputs of the retained steps 6–7: the queued actor's identity
/// projection plus its captured IAM snapshot, the optional named
/// permission (permission branch only; the account branch passes
/// `None` and step 7 is skipped, exactly as TS), and the workspace
/// scope kind `hasPermission` evaluates (`scope.kind ??
/// assignmentScope`).
#[derive(Clone, Copy, Debug)]
pub struct QueuedIamAuthority<'a> {
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub role: &'a str,
    pub session_id: Option<&'a str>,
    pub captured: CapturedIamAuthority,
    pub permission: Option<&'a str>,
    pub scope: Option<&'a str>,
}

fn denied(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

fn text<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field).and_then(Value::as_str)
}

fn int(value: &Value, field: &str) -> Option<i64> {
    value.get(field).and_then(Value::as_i64)
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        // TS `iamJsonList` also accepts a JSON-encoded string.
        Some(Value::String(encoded)) => {
            serde_json::from_str::<Vec<String>>(encoded).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// Steps 6–7 of `requireQueuedCommandAuthority` on the caller's
/// connection. Returns the freshly loaded current authority (its
/// effective permission list included) for the caller to stamp
/// with the queued assignment version, mirroring the retained
/// `{...actor, iam: {...current, queuedAssignmentVersion}}`.
///
/// The returned snapshot is the full `loadIamAuthority` shape
/// (person ids/principal/freshness/grantable included, from the
/// same plan row — no extra reads).
///
/// Load denials mirror `createIamAuthority` exactly, in order:
/// missing role `403 ROLE_UNAVAILABLE`; member present but not
/// active `403 IDENTITY_SUSPENDED`; directory login stale/disabled
/// `403 DIRECTORY_ACCESS_UNAVAILABLE`; emergency login without a
/// live elevation for this session `403
/// EMERGENCY_ACCESS_REQUIRED`. A hypothetically rowless plan read
/// is `IAM_AUTHORITY_UNAVAILABLE` (TS `500`; here the `Unavailable`
/// kind — unreachable in practice because the requested CTE always
/// yields one row).
pub async fn require_queued_iam_authority(
    connection: &mut PgConnection,
    input: &QueuedIamAuthority<'_>,
    now: i64,
) -> Result<CurrentIamAuthority, Error> {
    let sql = if input.company_id == "platform" {
        SQL_IAM_AUTHORITY_PLATFORM
    } else {
        SQL_IAM_AUTHORITY_COMPANY
    };
    let row = sqlx::query(sqlx::AssertSqlSafe(renumber(sql)))
        .bind(input.company_id)
        .bind(input.user_id)
        .bind(input.role)
        .bind(input.session_id)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "IAM_AUTHORITY_UNAVAILABLE",
            "Unable to read current authority.",
        )
        .into());
    };
    let role: Option<Value> = row.try_get("role")?;
    let member: Option<Value> = row.try_get("member")?;
    let person_id: Option<String> = row.try_get("person_id")?;
    let aliases: Option<Value> = row.try_get("aliases")?;
    let emergency: Option<Value> = row.try_get("emergency")?;
    let hr_appointment: Option<Value> = row.try_get("hr_appointment")?;

    // createIamAuthority denials, in retained order.
    let Some(role) = role.filter(|role| !role.is_null()) else {
        return Err(denied("ROLE_UNAVAILABLE", "This role is unavailable."));
    };
    if let Some(member) = &member {
        if text(member, "status") != Some("active") {
            return Err(denied(
                "IDENTITY_SUSPENDED",
                "This identity no longer has access to this company.",
            ));
        }
        if text(member, "login_policy") == Some("directory")
            && (member.get("enabled").and_then(Value::as_bool) != Some(true)
                || text(member, "connection_status") != Some("active")
                || int(member, "observed_at").is_none_or(|observed| observed <= now - 300_000))
        {
            return Err(denied(
                "DIRECTORY_ACCESS_UNAVAILABLE",
                "Your directory access needs a successful refresh. Contact your administrator.",
            ));
        }
    }
    let mut emergency_until: Option<i64> = None;
    if member
        .as_ref()
        .is_some_and(|m| text(m, "login_policy") == Some("emergency"))
    {
        // `facts.emergency` counts only while unexpired for this session.
        let elevation = emergency
            .as_ref()
            .filter(|value| !value.is_null())
            .and_then(|value| int(value, "expires_at"))
            .filter(|expires_at| *expires_at > now);
        let Some(expires_at) = elevation else {
            return Err(denied(
                "EMERGENCY_ACCESS_REQUIRED",
                "Verify MFA and activate a temporary emergency session in account security.",
            ));
        };
        emergency_until = Some(expires_at);
    }
    let hr_version = if input.company_id == "platform" {
        None
    } else {
        hr_appointment
            .as_ref()
            .filter(|value| !value.is_null())
            .and_then(|value| int(value, "version"))
    };
    let current = CurrentIamAuthority {
        identity_version: member.as_ref().and_then(|m| int(m, "version")).unwrap_or(0),
        role_revision: int(&role, "revision").unwrap_or(0),
        hr_appointment_version: hr_version,
        emergency_until,
        permissions: effective_authority_permissions(
            input.role,
            &string_list(role.get("permissions")),
            hr_version.is_some(),
        ),
        // Full-snapshot fields, verbatim from the plan row exactly as
        // `createIamAuthority` projects them (grantable is never
        // HR-adjusted; person ids dedupe user-first).
        grantable_permissions: string_list(role.get("grantablePermissions")),
        principal_id: member
            .as_ref()
            .and_then(|m| text(m, "principal_id"))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("local:{}", input.user_id)),
        person_id,
        person_user_ids: queued_person_user_ids(input.user_id, &string_list(aliases.as_ref())),
        fresh_until: queued_fresh_until(
            member.as_ref().and_then(|m| text(m, "login_policy")),
            member.as_ref().and_then(|m| int(m, "observed_at")),
        ),
    };
    compare_queued_iam_fields(&input.captured, &current)?;
    if let Some(permission) = input.permission {
        let deployment_edition =
            queued_deployment_edition(&mut *connection, input.company_id).await?;
        require_queued_permission_in_edition(
            permission_catalog()?,
            &current,
            permission,
            input.scope,
            !input.user_id.is_empty(),
            deployment_edition,
        )?;
    }
    if input.company_id != "platform" {
        let owned: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM assignments WHERE company_id=$1 AND user_id=$2 AND role=$3 AND revoked_at IS NULL AND valid_from<=$4 AND valid_until>$5)",
        )
        .bind(input.company_id)
        .bind(input.user_id)
        .bind(input.role)
        .bind(now)
        .bind(now)
        .fetch_one(&mut *connection)
        .await?;
        if !owned {
            return Err(denied(
                "QUEUED_AUTHORITY_CHANGED",
                "The original queued assignment is unavailable.",
            ));
        }
    }
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people_fixture as fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use std::time::{SystemTime, UNIX_EPOCH};

    fn now_ms() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64
    }

    fn business(error: Error) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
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
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','queued-iam-counter','Queued IAM counter',false,2,'active'),\
             ('*','queued-iam-reader','Queued IAM reader',false,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','queued-iam-counter',2,'[\"inventory.read\"]','[\"inventory.write\"]','[\"holding\",\"branch\",\"department\"]','fixture',0),\
             ('*','queued-iam-reader',1,'[\"records.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO iam_members(company_id,user_id,status,login_policy,version,principal_id,person_id) VALUES \
             ('company','user-1','active','local',5,'principal-1','person-1'),\
             ('company','user-1-alias','active','local',5,'principal-1-alias','person-1'),\
             ('company','user-suspended','suspended','local',5,'principal-2',NULL);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,preferred_name,email,phone,country_code,status,version,created_by,created_at,updated_at,merged_into_id,work_email,work_phone) VALUES \
             ('person-hr','user-1','company','Worker One',NULL,NULL,NULL,'TH','active',1,'fixture',0,0,NULL,NULL,NULL);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at,pay_group_id,level_id,position_id,self_service_top_level) VALUES \
             ('eng-hr','person-hr','company',NULL,NULL,'employee','salaried','active','2000-01-01',NULL,NULL,'Worker','THB',1,'fixture',0,0,NULL,NULL,NULL,false);\
             INSERT INTO authority_seats(company_id,kind,scope_id,version,position_id,person_id,effective_at) VALUES \
             ('company','hr','company',7,NULL,'person-hr',0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('queued-a-counter','user-1','queued-iam-counter','[]','company',NULL,0,9999999999999,NULL,3,'holding',NULL,NULL,'manual',NULL),\
             ('queued-a-reader','user-1','queued-iam-reader','[]','company',NULL,0,9999999999999,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('queued-a-nomember','user-nomember','queued-iam-counter','[]','company',NULL,0,9999999999999,NULL,1,'holding',NULL,NULL,'manual',NULL)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn input<'a>(role: &'a str, user_id: &'a str) -> QueuedIamAuthority<'a> {
        QueuedIamAuthority {
            company_id: "company",
            user_id,
            role,
            session_id: None,
            captured: CapturedIamAuthority {
                identity_version: Some(5),
                role_revision: Some(2),
                hr_appointment_version: None,
                emergency_until: Some(None),
            },
            permission: Some("inventory.read"),
            scope: Some("holding"),
        }
    }

    #[tokio::test]
    async fn steps6_and7_authorized_and_denials_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let now = now_ms();

            // Authorized: load matches captured fields, permission granted.
            let current = require_queued_iam_authority(
                &mut connection,
                &input("queued-iam-counter", "user-1"),
                now,
            )
            .await
            .unwrap();
            assert_eq!(current.identity_version, 5);
            assert_eq!(current.role_revision, 2);
            // HR appointment (seeded seat) adjusts effective
            // permissions only; grantable stays verbatim.
            assert_eq!(current.hr_appointment_version, Some(7));
            assert_eq!(
                current.permissions,
                vec![
                    "inventory.read".to_string(),
                    "people.read".to_string(),
                    "people.manage".to_string(),
                    "leave.policy.manage".to_string(),
                    "module.people_payroll.read".to_string(),
                ]
            );
            // Typed projection carries the same snapshot field-for-field.
            let metadata = current.command_iam_metadata(Some(now + 3_600_000)).unwrap();
            assert_eq!(metadata.hr_appointment_version, Some(7));
            assert_eq!(metadata.permissions, current.permissions);
            assert_eq!(
                metadata.grantable_permissions,
                current.grantable_permissions
            );
            assert_eq!(metadata.principal_id, current.principal_id);
            assert_eq!(
                metadata.person_user_ids.len(),
                current.person_user_ids.len()
            );
            // Full snapshot fields from the same plan row.
            assert_eq!(
                current.grantable_permissions,
                vec!["inventory.write".to_string()]
            );
            assert_eq!(current.principal_id, "principal-1");
            assert_eq!(current.person_id.as_deref(), Some("person-1"));
            assert_eq!(
                current.person_user_ids.first().map(String::as_str),
                Some("user-1")
            );
            assert_eq!(current.person_user_ids.len(), 2);
            assert!(
                current
                    .person_user_ids
                    .iter()
                    .any(|id| id == "user-1-alias")
            );
            assert_eq!(current.fresh_until, None);

            // Step 6: each captured-field mismatch, exact code/message.
            let mut stale = input("queued-iam-counter", "user-1");
            stale.captured.identity_version = Some(4);
            let error = business(
                require_queued_iam_authority(&mut connection, &stale, now)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
            assert_eq!(error.message, "The original queued IAM authority changed.");

            let mut stale = input("queued-iam-counter", "user-1");
            stale.captured.role_revision = Some(1);
            let error = business(
                require_queued_iam_authority(&mut connection, &stale, now)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
            assert_eq!(error.message, "The original queued IAM authority changed.");

            // Captured hr version vs current undefined denies.
            let mut stale = input("queued-iam-counter", "user-1");
            stale.captured.hr_appointment_version = Some(9);
            let error = business(
                require_queued_iam_authority(&mut connection, &stale, now)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
            assert_eq!(error.message, "The original queued IAM authority changed.");

            // Captured emergency expiry vs current null denies.
            let mut stale = input("queued-iam-counter", "user-1");
            stale.captured.emergency_until = Some(Some(now + 60_000));
            let error = business(
                require_queued_iam_authority(&mut connection, &stale, now)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
            assert_eq!(error.message, "The original queued IAM authority changed.");

            // Undefined captured fields skip step 6 entirely.
            let mut open = input("queued-iam-counter", "user-1");
            open.captured = CapturedIamAuthority::default();
            assert!(
                require_queued_iam_authority(&mut connection, &open, now)
                    .await
                    .is_ok()
            );

            // Same-person alias without its own assignment is not the owner.
            let alias = input("queued-iam-counter", "user-1-alias");
            let error = business(
                require_queued_iam_authority(&mut connection, &alias, now)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
            assert_eq!(
                error.message,
                "The original queued assignment is unavailable."
            );

            // Step 7: permission not granted by current authority.
            let denied = input("queued-iam-reader", "user-1");
            let mut denied = denied;
            denied.captured.role_revision = Some(1);
            let error = business(
                require_queued_iam_authority(&mut connection, &denied, now)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
            assert_eq!(
                error.message,
                "The original queued permission is unavailable."
            );

            // Step 7: identity-based definition authorizes on presence.
            let mut identity = input("queued-iam-reader", "user-1");
            identity.captured.role_revision = Some(1);
            identity.permission = Some("iam.self");
            assert!(
                require_queued_iam_authority(&mut connection, &identity, now)
                    .await
                    .is_ok()
            );

            // Step 7: permitted-scope gate (inventory.read is holding/branch).
            let mut scoped = input("queued-iam-counter", "user-1");
            scoped.scope = Some("department");
            let error = business(
                require_queued_iam_authority(&mut connection, &scoped, now)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
            assert_eq!(
                error.message,
                "The original queued permission is unavailable."
            );

            // Account branch (no named permission) skips step 7.
            let mut account = input("queued-iam-reader", "user-1");
            account.captured.role_revision = Some(1);
            account.permission = None;
            assert!(
                require_queued_iam_authority(&mut connection, &account, now)
                    .await
                    .is_ok()
            );

            // Memberless actor: identity 0, `local:` principal fallback,
            // single person id, no freshness deadline.
            let mut nomember = input("queued-iam-counter", "user-nomember");
            nomember.captured.identity_version = Some(0);
            let current = require_queued_iam_authority(&mut connection, &nomember, now)
                .await
                .unwrap();
            assert_eq!(current.identity_version, 0);
            assert_eq!(current.principal_id, "local:user-nomember");
            assert_eq!(current.person_id, None);
            assert_eq!(current.person_user_ids, vec!["user-nomember".to_string()]);
            assert_eq!(current.fresh_until, None);

            // Platform plan variant: `*` roles resolve, HR is always
            // absent, member stays null across companies.
            let mut platform = input("queued-iam-counter", "user-1");
            platform.company_id = "platform";
            platform.captured.identity_version = Some(0);
            platform.scope = Some("holding");
            let current = require_queued_iam_authority(&mut connection, &platform, now)
                .await
                .unwrap();
            assert_eq!(current.hr_appointment_version, None);
            assert_eq!(current.principal_id, "local:user-1");
            assert_eq!(current.person_id, None);
            assert_eq!(
                current.grantable_permissions,
                vec!["inventory.write".to_string()]
            );

            // Load denials precede step 6, in retained order.
            let error = business(
                require_queued_iam_authority(
                    &mut connection,
                    &input("no-such-role", "user-1"),
                    now,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "ROLE_UNAVAILABLE");
            assert_eq!(error.message, "This role is unavailable.");

            let mut suspended = input("queued-iam-counter", "user-suspended");
            suspended.captured = CapturedIamAuthority::default();
            let error = business(
                require_queued_iam_authority(&mut connection, &suspended, now)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "IDENTITY_SUSPENDED");
            assert_eq!(
                error.message,
                "This identity no longer has access to this company."
            );
        })
        .await;
    }
}
