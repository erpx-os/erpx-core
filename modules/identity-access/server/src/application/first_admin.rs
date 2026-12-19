use crate::{
    application::account_ports::{AccountFuture, AuthenticationSecrets, PasswordHashing},
    domain::account_auth::{EmailAddress, Password, PasswordHash},
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use std::sync::Arc;

#[derive(Clone)]
pub struct CreateFirstAdmin {
    pub name: String,
    pub email: EmailAddress,
    pub password_hash: PasswordHash,
    pub credential_id: String,
    pub principal_id: String,
    pub event_id: String,
    pub now: i64,
}
#[derive(Clone)]
pub struct CreatedFirstAdmin {
    pub user_id: String,
    pub credential_id: String,
    pub principal_id: String,
    pub assignment_id: String,
    pub created_at: i64,
}
pub trait FirstAdminRepository: Send + Sync {
    fn create_first_admin(&self, input: CreateFirstAdmin) -> AccountFuture<'_, CreatedFirstAdmin>;
}
pub fn first_admin_exists() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIRST_ADMIN_EXISTS",
        "A platform administrator already exists. First administrator bootstrap is unavailable.",
    )
}
pub fn first_admin_email_exists() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIRST_ADMIN_EMAIL_EXISTS",
        "An account with this email already exists. First administrator bootstrap is unavailable.",
    )
}
pub struct FirstAdmin {
    repository: Arc<dyn FirstAdminRepository>,
    passwords: Arc<dyn PasswordHashing>,
    secrets: Arc<dyn AuthenticationSecrets>,
    clock: Arc<dyn Clock + Send + Sync>,
}
impl FirstAdmin {
    pub fn new(
        repository: Arc<dyn FirstAdminRepository>,
        passwords: Arc<dyn PasswordHashing>,
        secrets: Arc<dyn AuthenticationSecrets>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            repository,
            passwords,
            secrets,
            clock,
        }
    }
    pub async fn create(
        &self,
        name: String,
        email: &str,
        password: String,
    ) -> Result<CreatedFirstAdmin, BusinessError> {
        let name = name.trim().to_owned();
        if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
            return Err(BusinessError::invalid(
                "INVALID_ACCOUNT_NAME",
                "Enter a name of at most 100 characters.",
            ));
        }
        let email = EmailAddress::new(email)?;
        let password_hash = self
            .passwords
            .hash(Password::new_credential(password)?)
            .await?;
        self.repository
            .create_first_admin(CreateFirstAdmin {
                name,
                email,
                password_hash,
                credential_id: self.secrets.identifier()?,
                principal_id: self.secrets.identifier()?,
                event_id: self.secrets.identifier()?,
                now: self.clock.now().get(),
            })
            .await
    }
}
