use crate::adapters::account_postgres::{TxResult, finish, options};
use crate::adapters::account_sessions::lock_session_writes;
use crate::{
    application::account_ports::AccountFuture,
    domain::environment::valid_environment,
    public::first_admin::{
        CreateFirstAdmin, CreatedFirstAdmin, FirstAdminRepository, first_admin_email_exists,
        first_admin_exists,
    },
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgUnitOfWork};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use sqlx::PgConnection;
use std::sync::Arc;

const VALIDITY_MS: i64 = 365 * 86_400_000;
const MODULES: &[&str] = &[
    "brand",
    "commercial",
    "identity_access",
    "organization",
    "platform_administration",
    "customer_360",
    "customer_authority",
    "support",
    "finance",
    "pos",
    "sales",
    "assets",
    "inventory",
    "maintenance",
    "operations",
    "procurement",
    "quality",
    "legal",
    "people_payroll",
    "crm",
    "marketing",
    "manufacturing",
    "planning",
    "projects",
    "ecommerce",
    "benefits",
    "learning",
    "talent",
    "field_service",
    "agent",
    "collaboration",
    "pms",
    "manage_erpx",
];

pub struct PostgresFirstAdmin {
    unit: PgUnitOfWork,
    clock: Arc<dyn Clock + Send + Sync>,
}
impl PostgresFirstAdmin {
    pub fn from_control_database(
        pool: DatabasePool,
        environment: String,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, BusinessError> {
        if !valid_environment(&environment) {
            return Err(BusinessError::invalid(
                "ACCOUNT_ENVIRONMENT_UNAVAILABLE",
                "The Account environment has not been enabled.",
            ));
        }
        Ok(Self {
            unit: PgUnitOfWork::new(pool),
            clock,
        })
    }
}
async fn locks(connection: &mut PgConnection) -> TxResult<()> {
    lock_session_writes(connection).await?;
    sqlx::query("LOCK TABLE account,platform_assignments,iam_members,native_account_proofs,native_account_mail_outbox,native_account_credential_events,account_invitations,account_invitation_claims,holding_bindings IN SHARE ROW EXCLUSIVE MODE").execute(connection).await?;
    Ok(())
}
impl FirstAdminRepository for PostgresFirstAdmin {
    fn create_first_admin(&self, input: CreateFirstAdmin) -> AccountFuture<'_, CreatedFirstAdmin> {
        Box::pin(async move {
            let result = self.unit.run(options(), |connection| {
                let input = input.clone();
                let clock = self.clock.clone();
                Box::pin(async move {
                    locks(connection).await?;
                    let now = clock.now().get();
                    let admin_exists: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM platform_assignments WHERE role='platform_admin' AND iam_assignment_active(id,$1))",
                    )
                    .bind(now)
                    .fetch_one(&mut *connection)
                    .await?;
                    if admin_exists {
                        return Err(first_admin_exists().into());
                    }
                    let email_exists: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM \"user\" WHERE lower(email)=$1)",
                    )
                    .bind(input.email.as_str())
                    .fetch_one(&mut *connection)
                    .await?;
                    if email_exists {
                        return Err(first_admin_email_exists().into());
                    }
                    let valid_until = now.checked_add(VALIDITY_MS).ok_or_else(|| {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "FIRST_ADMIN_VALIDITY_UNAVAILABLE",
                            "First administrator bootstrap is unavailable.",
                        )
                    })?;
                    let user_id = format!("usr_first_admin_{}", input.credential_id);
                    let assignment_id = format!("bootstrap-admin-{user_id}");
                    let modules_json = serde_json::json!(MODULES).to_string();
                    sqlx::query("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") VALUES($1,$2,$3,1,$4,$4)")
                        .bind(&user_id)
                        .bind(&input.name)
                        .bind(input.email.as_str())
                        .bind(now)
                        .execute(&mut *connection)
                        .await?;
                    sqlx::query("INSERT INTO account(id,\"accountId\",\"providerId\",issuer,\"userId\",password,\"createdAt\",\"updatedAt\") VALUES($1,$2,'credential','local:credential',$2,$3,$4,$4)")
                        .bind(&input.credential_id)
                        .bind(&user_id)
                        .bind(input.password_hash.as_str())
                        .bind(now)
                        .execute(&mut *connection)
                        .await?;
                    sqlx::query("INSERT INTO principals(id,user_id,display_name,status,created_at) VALUES($1,$2,$3,'active',$4)")
                        .bind(&input.principal_id)
                        .bind(&user_id)
                        .bind(&input.name)
                        .bind(now)
                        .execute(&mut *connection)
                        .await?;
                    sqlx::query("INSERT INTO platform_assignments(id,user_id,role,modules_json,valid_from,valid_until,version) VALUES($1,$2,'platform_admin',$3,$4,$5,1)")
                        .bind(&assignment_id)
                        .bind(&user_id)
                        .bind(modules_json)
                        .bind(now)
                        .bind(valid_until)
                        .execute(&mut *connection)
                        .await?;
                    sqlx::query("INSERT INTO iam_members(company_id,user_id,principal_id) VALUES('platform',$1,$2) ON CONFLICT(company_id,user_id) DO NOTHING")
                        .bind(&user_id)
                        .bind(&input.principal_id)
                        .execute(&mut *connection)
                        .await?;
                    sqlx::query("INSERT INTO native_account_credential_events(id,user_id,action,proof_id,created_at) VALUES($1,$2,'first_admin_created',NULL,$3)")
                        .bind(&input.event_id)
                        .bind(&user_id)
                        .bind(now)
                        .execute(&mut *connection)
                        .await?;
                    Ok(CreatedFirstAdmin {
                        user_id,
                        credential_id: input.credential_id,
                        principal_id: input.principal_id,
                        assignment_id,
                        created_at: now,
                    })
                })
            })
            .await;
            finish(result)
        })
    }
}
