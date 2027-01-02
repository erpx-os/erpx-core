//! Explicit database selections shared by the private API and Files workers.
//! A selection is either a disposable leased development database or a durable
//! private production database. Both expose the same bounded pool operations.
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, LeasedDevelopmentDatabase, PersistenceError, PoolLimits,
    connect_pool,
};
use std::fmt;

#[derive(Clone)]
pub(crate) enum RuntimeDatabase {
    Leased(LeasedDevelopmentDatabase),
    #[allow(dead_code)]
    Durable {
        configuration: DatabaseConfig,
        identity: (String, String),
    },
}
impl fmt::Debug for RuntimeDatabase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RuntimeDatabase([REDACTED])")
    }
}
impl RuntimeDatabase {
    pub(crate) fn database_name(&self) -> Option<&str> {
        match self {
            Self::Leased(database) => Some(database.database_name()),
            Self::Durable { configuration, .. } => configuration.database_name(),
        }
    }
    pub(crate) async fn connect(
        &self,
        limits: PoolLimits,
    ) -> Result<DatabasePool, PersistenceError> {
        match self {
            Self::Leased(database) => database.connect(limits).await,
            Self::Durable {
                configuration,
                identity,
            } if configuration.database_name() == Some(identity.0.as_str()) => {
                Self::attest(connect_pool(configuration, limits).await?, identity).await
            }
            Self::Durable { .. } => {
                Err(PersistenceError::new("RUNTIME_DATABASE_IDENTITY_INVALID"))
            }
        }
    }
    #[allow(dead_code)]
    pub(crate) async fn connect_named(
        &self,
        limits: PoolLimits,
        application: &str,
    ) -> Result<DatabasePool, PersistenceError> {
        match self {
            Self::Leased(database) => database.connect_named(limits, application).await,
            Self::Durable {
                configuration,
                identity,
            } if configuration.database_name() == Some(identity.0.as_str()) => {
                Self::attest(
                    connect_pool(&configuration.with_application_name(application)?, limits)
                        .await?,
                    identity,
                )
                .await
            }
            Self::Durable { .. } => {
                Err(PersistenceError::new("RUNTIME_DATABASE_IDENTITY_INVALID"))
            }
        }
    }
    async fn attest(
        pool: DatabasePool,
        identity: &(String, String),
    ) -> Result<DatabasePool, PersistenceError> {
        const INVALID: &str = "RUNTIME_DATABASE_IDENTITY_INVALID";
        use sqlx::Row as _;
        let row = sqlx::query(
            "SELECT current_database()::text AS database,current_user::text AS role,session_user::text AS session_role",
        )
        .fetch_one(pool.raw())
        .await
        .map_err(|_| PersistenceError::new(INVALID))?;
        let database: String = row
            .try_get("database")
            .map_err(|_| PersistenceError::new(INVALID))?;
        let role: String = row
            .try_get("role")
            .map_err(|_| PersistenceError::new(INVALID))?;
        let session_role: String = row
            .try_get("session_role")
            .map_err(|_| PersistenceError::new(INVALID))?;
        if durable_session_matches(identity, &role, &session_role, &database) {
            Ok(pool)
        } else {
            Err(PersistenceError::new(INVALID))
        }
    }
    /// Durable databases expose the exact configured database/role identity.
    /// Leased development databases keep their disposable lease validation.
    pub(crate) fn durable_identity(&self) -> Option<&(String, String)> {
        match self {
            Self::Leased(_) => None,
            Self::Durable { identity, .. } => Some(identity),
        }
    }
}

fn durable_session_matches(
    identity: &(String, String),
    role: &str,
    session_role: &str,
    database: &str,
) -> bool {
    !identity.0.is_empty()
        && !identity.1.is_empty()
        && identity.0.len() <= MAX_PG_IDENTIFIER
        && identity.1.len() <= MAX_PG_IDENTIFIER
        && identity.0.as_str() == database
        && identity.1.as_str() == role
        && identity.1.as_str() == session_role
}

fn pg_alias_eq(left: &str, right: &str) -> bool {
    let left = &left.as_bytes()[..left.len().min(MAX_PG_IDENTIFIER)];
    let right = &right.as_bytes()[..right.len().min(MAX_PG_IDENTIFIER)];
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
}

pub(crate) const ISOLATED_FILES_DATABASE: &str = "erpx_dev_files";
pub(crate) const ISOLATED_FILES_ROLE: &str = "erpx_dev_files_app";
pub(crate) const ISOLATED_FILES_DATABASE_IDENTITIES: [(&str, &str); 1] =
    [(ISOLATED_FILES_DATABASE, ISOLATED_FILES_ROLE)];
pub(crate) fn isolated_files_identity(
    database: &str,
    role: &str,
) -> Option<(&'static str, &'static str)> {
    ISOLATED_FILES_DATABASE_IDENTITIES
        .into_iter()
        .find(|(candidate_database, candidate_role)| {
            *candidate_database == database && *candidate_role == role
        })
}

#[derive(Clone)]
pub(crate) struct IsolatedDatabaseBinding {
    database: RuntimeDatabase,
    expected: (String, String),
}
impl fmt::Debug for IsolatedDatabaseBinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IsolatedDatabaseBinding([REDACTED])")
    }
}
impl PartialEq for IsolatedDatabaseBinding {
    fn eq(&self, other: &Self) -> bool {
        self.expected == other.expected
            && self.database.durable_identity() == other.database.durable_identity()
            && self.database.database_name() == other.database.database_name()
    }
}
impl IsolatedDatabaseBinding {
    #[allow(dead_code)]
    pub(crate) fn new(
        database: RuntimeDatabase,
        expected_database: &str,
        expected_role: &str,
    ) -> Result<Self, PersistenceError> {
        if expected_database.is_empty() || expected_role.is_empty() {
            return Err(PersistenceError::new("ISOLATED_DATABASE_IDENTITY_INVALID"));
        }
        if isolated_files_identity(expected_database, expected_role).is_none() {
            return Err(PersistenceError::new("ISOLATED_DATABASE_IDENTITY_INVALID"));
        }
        let RuntimeDatabase::Durable {
            configuration,
            identity,
        } = &database
        else {
            return Err(PersistenceError::new("ISOLATED_DATABASE_IDENTITY_INVALID"));
        };
        if identity.0.as_str() != expected_database
            || identity.1.as_str() != expected_role
            || configuration.database_name() != Some(expected_database)
        {
            return Err(PersistenceError::new("ISOLATED_DATABASE_IDENTITY_INVALID"));
        }
        Ok(Self {
            database,
            expected: (expected_database.to_owned(), expected_role.to_owned()),
        })
    }
    pub(crate) fn from_exact_url(
        url: &str,
        expected_database: &str,
        expected_role: &str,
    ) -> Result<Self, PersistenceError> {
        const INVALID: &str = "ISOLATED_DATABASE_IDENTITY_INVALID";
        if expected_database.is_empty() || expected_role.is_empty() {
            return Err(PersistenceError::new(INVALID));
        }
        if isolated_files_identity(expected_database, expected_role).is_none() {
            return Err(PersistenceError::new(INVALID));
        }
        let configuration =
            exact_loopback_configuration(url, expected_database, expected_role, INVALID)?;
        Self::new(
            RuntimeDatabase::Durable {
                configuration,
                identity: (expected_database.to_owned(), expected_role.to_owned()),
            },
            expected_database,
            expected_role,
        )
    }
    #[allow(dead_code)]
    pub(crate) fn trusted_files(
        database: RuntimeDatabase,
    ) -> Result<Self, PersistenceError> {
        Self::new(database, ISOLATED_FILES_DATABASE, ISOLATED_FILES_ROLE)
    }
    #[allow(dead_code)]
    pub(crate) fn trusted_files_from_exact_url(
        url: &str,
    ) -> Result<Self, PersistenceError> {
        Self::from_exact_url(url, ISOLATED_FILES_DATABASE, ISOLATED_FILES_ROLE)
    }
    #[allow(dead_code)]
    pub(crate) fn database(&self) -> &RuntimeDatabase {
        &self.database
    }
    #[allow(dead_code)]
    pub(crate) async fn connect(
        &self,
        limits: PoolLimits,
    ) -> Result<DatabasePool, PersistenceError> {
        self.database.connect(limits).await
    }
    #[allow(dead_code)]
    pub(crate) async fn connect_named(
        &self,
        limits: PoolLimits,
        application: &str,
    ) -> Result<DatabasePool, PersistenceError> {
        self.database.connect_named(limits, application).await
    }
    pub(crate) fn expected_identity(&self) -> &(String, String) {
        &self.expected
    }
    pub(crate) fn database_name(&self) -> Option<&str> {
        self.database.database_name()
    }
    pub(crate) fn require_distinct_from(
        &self,
        other: &RuntimeDatabase,
    ) -> Result<(), PersistenceError> {
        fn alias_eq(left: &str, right: &str) -> bool {
            pg_alias_eq(left, right)
        }
        let same_name = match (self.database_name(), other.database_name()) {
            (Some(a), Some(b)) => alias_eq(a, b),
            _ => false,
        };
        let same_identity_database =
            match (self.database.durable_identity(), other.durable_identity()) {
                (Some((a, _)), Some((b, _))) => alias_eq(a, b),
                _ => false,
            };
        let same_role = match (self.database.durable_identity(), other.durable_identity()) {
            (Some((_, a)), Some((_, b))) => alias_eq(a, b),
            _ => false,
        };
        if same_name || same_identity_database || same_role {
            return Err(PersistenceError::new("ISOLATED_DATABASE_NOT_DISTINCT"));
        }
        Ok(())
    }
}

pub(crate) fn require_isolated_database<'a>(
    selection: Option<&'a IsolatedDatabaseBinding>,
    expected_database: &str,
    expected_role: &str,
) -> Result<&'a IsolatedDatabaseBinding, PersistenceError> {
    let Some(selection) = selection else {
        return Err(PersistenceError::new("ISOLATED_DATABASE_REQUIRED"));
    };
    if isolated_files_identity(expected_database, expected_role).is_none()
        || selection.expected.0.as_str() != expected_database
        || selection.expected.1.as_str() != expected_role
    {
        return Err(PersistenceError::new("ISOLATED_DATABASE_IDENTITY_MISMATCH"));
    }
    let Some((identity_database, identity_role)) = selection.database.durable_identity() else {
        return Err(PersistenceError::new("ISOLATED_DATABASE_IDENTITY_MISMATCH"));
    };
    if identity_database.as_str() != expected_database
        || identity_role.as_str() != expected_role
        || selection.database_name() != Some(expected_database)
    {
        return Err(PersistenceError::new("ISOLATED_DATABASE_IDENTITY_MISMATCH"));
    }
    Ok(selection)
}

#[allow(dead_code)]
pub(crate) fn require_trusted_files_database<'a>(
    selection: Option<&'a IsolatedDatabaseBinding>,
    owners: &[&RuntimeDatabase],
) -> Result<&'a IsolatedDatabaseBinding, PersistenceError> {
    let binding = require_isolated_database(
        selection,
        ISOLATED_FILES_DATABASE,
        ISOLATED_FILES_ROLE,
    )?;
    for owner in owners {
        binding.require_distinct_from(owner)?;
    }
    Ok(binding)
}

fn exact_loopback_configuration(
    url: &str,
    database: &str,
    role: &str,
    invalid: &'static str,
) -> Result<DatabaseConfig, PersistenceError> {
    let canonical_path = format!("/{database}");
    let canonical_suffix = format!("@127.0.0.1:5432/{database}");
    let endpoint = url::Url::parse(url).map_err(|_| PersistenceError::new(invalid))?;
    let authority = url.split("://").nth(1).unwrap_or("");
    let authority = authority
        .split(|ch| matches!(ch, '/' | '?' | '#'))
        .next()
        .unwrap_or("");
    let userinfo = authority.split('@').next().unwrap_or("");
    if url.bytes().any(|byte| byte <= b' ' || byte == 0x7f)
        || authority.matches('@').count() != 1
        || userinfo.contains('%')
        || !(url.starts_with("postgres://") || url.starts_with("postgresql://"))
        || endpoint.host_str() != Some("127.0.0.1")
        || endpoint.port() != Some(5432)
        || endpoint.username() != role
        || endpoint.password().is_none_or(str::is_empty)
        || endpoint.path() != canonical_path.as_str()
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
        || !url.ends_with(&canonical_suffix)
    {
        return Err(PersistenceError::new(invalid));
    }
    DatabaseConfig::from_url(url).map_err(|_| PersistenceError::new(invalid))
}

const MAX_PG_IDENTIFIER: usize = 63;

fn canonical_tenant(tenant: &str) -> bool {
    !tenant.is_empty()
        && !tenant.starts_with('_')
        && !tenant.ends_with('_')
        && !tenant.contains("__")
        && tenant
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn canonical_database(tenant: &str, product: &str) -> String {
    format!("erpx_dev_{tenant}_{product}")
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ProductDatabaseScope {
    tenant: String,
    product: String,
    database: String,
    role: String,
}
impl ProductDatabaseScope {
    #[allow(dead_code)]
    pub(crate) fn configured(
        tenant: &str,
        product: &str,
        database: &str,
        role: &str,
    ) -> Result<Self, PersistenceError> {
        const INVALID: &str = "SCOPED_PRODUCT_DATABASE_INVALID";
        if tenant.is_empty() || product.is_empty() || database.is_empty() || role.is_empty() {
            return Err(PersistenceError::new(INVALID));
        }
        if crate::module_assembly::canonical_product_modules(product).is_none() {
            return Err(PersistenceError::new(INVALID));
        }
        if !canonical_tenant(tenant)
            || !product.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            || database.len() > MAX_PG_IDENTIFIER
            || role.len() > MAX_PG_IDENTIFIER
        {
            return Err(PersistenceError::new(INVALID));
        }
        if role != format!("{database}_app").as_str() {
            return Err(PersistenceError::new(INVALID));
        }
        if database != canonical_database(tenant, product) {
            return Err(PersistenceError::new(INVALID));
        }
        if isolated_files_identity(database, role).is_some() {
            return Err(PersistenceError::new(INVALID));
        }
        Ok(Self {
            tenant: tenant.to_owned(),
            product: product.to_owned(),
            database: database.to_owned(),
            role: role.to_owned(),
        })
    }
    #[allow(dead_code)]
    pub(crate) fn tenant(&self) -> &str {
        &self.tenant
    }
    #[allow(dead_code)]
    pub(crate) fn product(&self) -> &str {
        &self.product
    }
    #[allow(dead_code)]
    pub(crate) fn database(&self) -> &str {
        &self.database
    }
    #[allow(dead_code)]
    pub(crate) fn role(&self) -> &str {
        &self.role
    }
}

#[derive(Clone)]
pub(crate) struct ScopedProductDatabaseBinding {
    database: RuntimeDatabase,
    scope: ProductDatabaseScope,
}
impl fmt::Debug for ScopedProductDatabaseBinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ScopedProductDatabaseBinding([REDACTED])")
    }
}
impl ScopedProductDatabaseBinding {
    #[allow(dead_code)]
    pub(crate) fn new(
        database: RuntimeDatabase,
        scope: ProductDatabaseScope,
    ) -> Result<Self, PersistenceError> {
        const INVALID: &str = "SCOPED_PRODUCT_DATABASE_INVALID";
        if !canonical_tenant(&scope.tenant)
            || !scope
                .product
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            || scope.database.len() > MAX_PG_IDENTIFIER
            || scope.role.len() > MAX_PG_IDENTIFIER
            || scope.database != canonical_database(&scope.tenant, &scope.product)
            || scope.role != format!("{}_app", scope.database)
            || crate::module_assembly::canonical_product_modules(&scope.product).is_none()
        {
            return Err(PersistenceError::new(INVALID));
        }
        let RuntimeDatabase::Durable {
            configuration,
            identity,
        } = &database
        else {
            return Err(PersistenceError::new(INVALID));
        };
        if identity.0.as_str() != scope.database
            || identity.1.as_str() != scope.role
            || configuration.database_name() != Some(scope.database.as_str())
        {
            return Err(PersistenceError::new(INVALID));
        }
        Ok(Self { database, scope })
    }
    #[allow(dead_code)]
    pub(crate) fn from_exact_url(
        url: &str,
        scope: ProductDatabaseScope,
    ) -> Result<Self, PersistenceError> {
        const INVALID: &str = "SCOPED_PRODUCT_DATABASE_INVALID";
        let configuration =
            exact_loopback_configuration(url, &scope.database, &scope.role, INVALID)?;
        Self::new(
            RuntimeDatabase::Durable {
                configuration,
                identity: (scope.database.clone(), scope.role.clone()),
            },
            scope,
        )
    }
    #[allow(dead_code)]
    pub(crate) fn scope(&self) -> &ProductDatabaseScope {
        &self.scope
    }
    #[allow(dead_code)]
    pub(crate) fn database(&self) -> &RuntimeDatabase {
        &self.database
    }
    pub(crate) fn database_name(&self) -> Option<&str> {
        self.database.database_name()
    }
    #[allow(dead_code)]
    pub(crate) async fn connect(
        &self,
        limits: PoolLimits,
    ) -> Result<DatabasePool, PersistenceError> {
        self.database.connect(limits).await
    }
    #[allow(dead_code)]
    pub(crate) async fn connect_named(
        &self,
        limits: PoolLimits,
        application: &str,
    ) -> Result<DatabasePool, PersistenceError> {
        self.database.connect_named(limits, application).await
    }
    #[allow(dead_code)]
    pub(crate) fn require_distinct_from(
        &self,
        other: &RuntimeDatabase,
    ) -> Result<(), PersistenceError> {
        fn alias_eq(left: &str, right: &str) -> bool {
            pg_alias_eq(left, right)
        }
        let same_name = match (self.database_name(), other.database_name()) {
            (Some(a), Some(b)) => alias_eq(a, b),
            _ => false,
        };
        let same_database = match (self.database.durable_identity(), other.durable_identity()) {
            (Some((a, _)), Some((b, _))) => alias_eq(a, b),
            _ => false,
        };
        let same_role = match (self.database.durable_identity(), other.durable_identity()) {
            (Some((_, a)), Some((_, b))) => alias_eq(a, b),
            _ => false,
        };
        if same_name || same_database || same_role {
            return Err(PersistenceError::new(
                "SCOPED_PRODUCT_DATABASE_NOT_DISTINCT",
            ));
        }
        Ok(())
    }
}

#[allow(dead_code)]
pub(crate) fn require_scoped_product_database<'a>(
    selection: Option<&'a ScopedProductDatabaseBinding>,
    tenant: &str,
    product: &str,
    database: &str,
    role: &str,
) -> Result<&'a ScopedProductDatabaseBinding, PersistenceError> {
    let Some(selection) = selection else {
        return Err(PersistenceError::new("SCOPED_PRODUCT_DATABASE_REQUIRED"));
    };
    let expected = ProductDatabaseScope::configured(tenant, product, database, role)
        .map_err(|_| PersistenceError::new("SCOPED_PRODUCT_DATABASE_MISMATCH"))?;
    if selection.scope != expected {
        return Err(PersistenceError::new("SCOPED_PRODUCT_DATABASE_MISMATCH"));
    }
    let Some((identity_database, identity_role)) = selection.database.durable_identity() else {
        return Err(PersistenceError::new("SCOPED_PRODUCT_DATABASE_MISMATCH"));
    };
    if identity_database.as_str() != database
        || identity_role.as_str() != role
        || selection.database_name() != Some(database)
    {
        return Err(PersistenceError::new("SCOPED_PRODUCT_DATABASE_MISMATCH"));
    }
    Ok(selection)
}

pub(crate) fn resolve_scoped_product_database<'a>(
    selection: Option<&'a ScopedProductDatabaseBinding>,
    isolated: bool,
    tenant: &str,
    product: &str,
    database: &str,
    role: &str,
) -> Result<Option<&'a ScopedProductDatabaseBinding>, PersistenceError> {
    if isolated {
        return require_scoped_product_database(selection, tenant, product, database, role)
            .map(Some);
    }
    match selection {
        None => Ok(None),
        Some(_) => {
            require_scoped_product_database(selection, tenant, product, database, role).map(Some)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn durable(database: &str, role: &str) -> RuntimeDatabase {
        RuntimeDatabase::Durable {
            configuration: DatabaseConfig::from_url(&format!(
                "postgres://{role}:pw@127.0.0.1:5432/{database}"
            ))
            .unwrap(),
            identity: (database.to_owned(), role.to_owned()),
        }
    }

    fn binding(database: &str, role: &str) -> IsolatedDatabaseBinding {
        IsolatedDatabaseBinding::new(durable(database, role), database, role).unwrap()
    }

    fn scope(tenant: &str, product: &str, database: &str, role: &str) -> ProductDatabaseScope {
        ProductDatabaseScope::configured(tenant, product, database, role).unwrap()
    }

    fn scoped(
        tenant: &str,
        product: &str,
        database: &str,
        role: &str,
    ) -> ScopedProductDatabaseBinding {
        ScopedProductDatabaseBinding::new(
            durable(database, role),
            scope(tenant, product, database, role),
        )
        .unwrap()
    }

    #[test]
    fn binding_new_requires_matching_durable_identity() {
        assert!(
            binding("erpx_dev_files", "erpx_dev_files_app")
                .database()
                .durable_identity()
                .is_some()
        );
        let mismatched = IsolatedDatabaseBinding::new(
            durable("erpx_dev_files", "erpx_dev_files_app"),
            "erpx_dev_h001_write",
            "erpx_dev_files_app",
        );
        assert_eq!(
            mismatched.unwrap_err().code,
            "ISOLATED_DATABASE_IDENTITY_INVALID"
        );
        let wrong_role = IsolatedDatabaseBinding::new(
            durable("erpx_dev_files", "erpx_dev_files_app"),
            "erpx_dev_files",
            "erpx_dev_h001_write_app",
        );
        assert_eq!(
            wrong_role.unwrap_err().code,
            "ISOLATED_DATABASE_IDENTITY_INVALID"
        );
        let empty = IsolatedDatabaseBinding::new(
            durable("erpx_dev_files", "erpx_dev_files_app"),
            "",
            "erpx_dev_files_app",
        );
        assert_eq!(
            empty.unwrap_err().code,
            "ISOLATED_DATABASE_IDENTITY_INVALID"
        );
        let config_mismatch = RuntimeDatabase::Durable {
            configuration: DatabaseConfig::from_url(
                "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_other",
            )
            .unwrap(),
            identity: ("erpx_dev_files".to_owned(), "erpx_dev_files_app".to_owned()),
        };
        assert_eq!(
            IsolatedDatabaseBinding::new(config_mismatch, "erpx_dev_files", "erpx_dev_files_app")
                .unwrap_err()
                .code,
            "ISOLATED_DATABASE_IDENTITY_INVALID"
        );
    }

    #[test]
    fn binding_equality_uses_expected_and_durable_identity() {
        let binding = binding("erpx_dev_files", "erpx_dev_files_app");
        assert_eq!(binding.clone(), binding);
        let forged_expected = IsolatedDatabaseBinding {
            database: durable("erpx_dev_files", "erpx_dev_files_app"),
            expected: (
                "erpx_dev_files".to_owned(),
                "erpx_dev_h001_write_app".to_owned(),
            ),
        };
        assert_ne!(binding, forged_expected);
        let forged_identity = IsolatedDatabaseBinding {
            database: durable("erpx_dev_h001_write", "erpx_dev_h001_write_app"),
            expected: binding.expected_identity().clone(),
        };
        assert_ne!(binding, forged_identity);
        assert!(matches!(
            Ok::<Option<IsolatedDatabaseBinding>, &str>(None),
            Ok(None)
        ));
    }

    #[test]
    fn binding_new_rejects_leased_database() {
        let token = "0123456789abcdef0123456789abcdef";
        let leased = RuntimeDatabase::Leased(
            LeasedDevelopmentDatabase::parse(
                &format!("postgres://erpx_test_admin:pw@127.0.0.1:5432/erpx_dev_rust_{token}"),
                token,
            )
            .unwrap(),
        );
        assert_eq!(
            IsolatedDatabaseBinding::new(leased, "erpx_dev_files", "erpx_dev_files_app")
                .unwrap_err()
                .code,
            "ISOLATED_DATABASE_IDENTITY_INVALID"
        );
    }

    #[test]
    fn require_isolated_database_fails_closed_on_missing_or_mismatch() {
        assert_eq!(
            require_isolated_database(None, "erpx_dev_files", "erpx_dev_files_app")
                .unwrap_err()
                .code,
            "ISOLATED_DATABASE_REQUIRED"
        );
        let exact = binding("erpx_dev_files", "erpx_dev_files_app");
        assert!(
            require_isolated_database(Some(&exact), "erpx_dev_files", "erpx_dev_files_app").is_ok()
        );
        assert_eq!(exact.database_name(), Some("erpx_dev_files"));
        assert_eq!(
            exact.expected_identity(),
            &("erpx_dev_files".to_owned(), "erpx_dev_files_app".to_owned())
        );
        assert_eq!(
            exact.database().durable_identity(),
            Some(&("erpx_dev_files".to_owned(), "erpx_dev_files_app".to_owned()))
        );
        let wrong_database = IsolatedDatabaseBinding {
            database: durable("erpx_dev_h001_write", "erpx_dev_h001_write_app"),
            expected: (
                "erpx_dev_h001_write".to_owned(),
                "erpx_dev_h001_write_app".to_owned(),
            ),
        };
        assert_eq!(
            require_isolated_database(
                Some(&wrong_database),
                "erpx_dev_files",
                "erpx_dev_files_app"
            )
            .unwrap_err()
            .code,
            "ISOLATED_DATABASE_IDENTITY_MISMATCH"
        );
        let wrong_role = binding("erpx_dev_files", "erpx_dev_files_app");
        assert_eq!(
            require_isolated_database(
                Some(&wrong_role),
                "erpx_dev_files",
                "erpx_dev_h001_write_app"
            )
            .unwrap_err()
            .code,
            "ISOLATED_DATABASE_IDENTITY_MISMATCH"
        );
    }

    #[test]
    fn binding_new_rejects_configuration_username_mismatch() {
        for url in [
            "postgres://erpx_dev_h001_write_app:pw@127.0.0.1:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@db.example.test:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5433/erpx_dev_files",
            "postgres://erpx_dev_files_app:@127.0.0.1:5432/erpx_dev_files",
        ] {
            assert_eq!(
                IsolatedDatabaseBinding::from_exact_url(
                    url,
                    "erpx_dev_files",
                    "erpx_dev_files_app",
                )
                .unwrap_err()
                .code,
                "ISOLATED_DATABASE_IDENTITY_INVALID",
                "{url}"
            );
        }
    }

    #[test]
    fn isolated_files_identity_rejects_non_files_database_binding() {
        assert_eq!(
            isolated_files_identity("erpx_dev_files", "erpx_dev_files_app"),
            Some(("erpx_dev_files", "erpx_dev_files_app"))
        );
        assert_eq!(
            isolated_files_identity("erpx_dev_h001_write", "erpx_dev_h001_write_app"),
            None
        );
        assert_eq!(
            isolated_files_identity("erpx_dev_control", "erpx_dev_control_app"),
            None
        );
        for (database, role) in [
            ("ERPX_DEV_FILES", "erpx_dev_files_app"),
            ("erpx_dev_files", "ERPX_DEV_FILES_APP"),
            ("erpx_dev_files/", "erpx_dev_files_app"),
            (" erpx_dev_files", "erpx_dev_files_app"),
            ("erpx_dev_files", "erpx_dev_files_app "),
            ("erpx_dev_files_app", "erpx_dev_files"),
            ("", ""),
        ] {
            assert_eq!(
                isolated_files_identity(database, role),
                None,
                "{database} {role}"
            );
        }
    }

    #[test]
    fn binding_require_distinct_from_rejects_same_database() {
        let files = binding("erpx_dev_files", "erpx_dev_files_app");
        let same = durable("erpx_dev_files", "erpx_dev_files_app");
        assert_eq!(
            files.require_distinct_from(&same).unwrap_err().code,
            "ISOLATED_DATABASE_NOT_DISTINCT"
        );
        let holding = durable("erpx_dev_h001_write", "erpx_dev_h001_write_app");
        assert!(files.require_distinct_from(&holding).is_ok());
        let token = "0123456789abcdef0123456789abcdef";
        let leased = RuntimeDatabase::Leased(
            LeasedDevelopmentDatabase::parse(
                &format!("postgres://erpx_test_admin:pw@127.0.0.1:5432/erpx_dev_rust_{token}"),
                token,
            )
            .unwrap(),
        );
        assert!(files.require_distinct_from(&leased).is_ok());
    }

    #[test]
    fn binding_new_rejects_non_files_product_identity() {
        for (database, role) in [
            ("erpx_dev_h001_write", "erpx_dev_h001_write_app"),
            ("erpx_dev_control", "erpx_dev_control_app"),
            ("ERPX_DEV_FILES", "erpx_dev_files_app"),
            ("erpx_dev_files", "ERPX_DEV_FILES_APP"),
            ("erpx_dev_files", "erpx_dev_files_app "),
            ("erpx_dev_files/", "erpx_dev_files_app"),
            ("erpx_dev_files_app", "erpx_dev_files"),
        ] {
            let candidate = RuntimeDatabase::Durable {
                configuration: DatabaseConfig::from_url(
                    "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_files",
                )
                .unwrap(),
                identity: (database.to_owned(), role.to_owned()),
            };
            assert_eq!(
                IsolatedDatabaseBinding::new(candidate, database, role)
                    .unwrap_err()
                    .code,
                "ISOLATED_DATABASE_IDENTITY_INVALID",
                "{database} {role}"
            );
        }
    }

    #[test]
    fn from_exact_url_rejects_non_files_product_binding() {
        for (url, database, role) in [
            (
                "postgres://erpx_dev_h001_write_app:pw@127.0.0.1:5432/erpx_dev_h001_write",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_app",
            ),
            (
                "postgres://erpx_dev_control_app:pw@127.0.0.1:5432/erpx_dev_control",
                "erpx_dev_control",
                "erpx_dev_control_app",
            ),
            (
                "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/ERPX_DEV_FILES",
                "ERPX_DEV_FILES",
                "erpx_dev_files_app",
            ),
            (
                "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_files",
                "erpx_dev_files_app",
                "erpx_dev_files",
            ),
        ] {
            assert_eq!(
                IsolatedDatabaseBinding::from_exact_url(url, database, role)
                    .unwrap_err()
                    .code,
                "ISOLATED_DATABASE_IDENTITY_INVALID",
                "{url}"
            );
        }
    }

    #[test]
    fn from_exact_url_rejects_alias_collisions() {
        for url in [
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_files/",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432//erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx%5Fdev%5Ffiles",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/%65rpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_files%2Fextra",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/./erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/../erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev\t_files",
            "postgres://erpx_dev_files_app:pw@127.1:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@localhost:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@[::1]:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1.:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@2130706433:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@0x7f000001:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:05432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1/erpx_dev_files",
            "postgres://%65rpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_files",
            "POSTGRES://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_files",
        ] {
            assert_eq!(
                IsolatedDatabaseBinding::from_exact_url(
                    url,
                    "erpx_dev_files",
                    "erpx_dev_files_app",
                )
                .unwrap_err()
                .code,
                "ISOLATED_DATABASE_IDENTITY_INVALID",
                "{url}"
            );
        }
    }

    #[test]
    fn from_exact_url_accepts_canonical_postgresql_scheme() {
        let binding = IsolatedDatabaseBinding::from_exact_url(
            "postgresql://erpx_dev_files_app:synthetic@127.0.0.1:5432/erpx_dev_files",
            "erpx_dev_files",
            "erpx_dev_files_app",
        )
        .unwrap();
        assert_eq!(binding.database_name(), Some("erpx_dev_files"));
        assert_eq!(
            binding.expected_identity(),
            &("erpx_dev_files".to_owned(), "erpx_dev_files_app".to_owned())
        );
    }

    #[test]
    fn require_isolated_database_rejects_forged_underlying_identity() {
        let forged_database = IsolatedDatabaseBinding {
            database: durable("erpx_dev_h001_write", "erpx_dev_h001_write_app"),
            expected: ("erpx_dev_files".to_owned(), "erpx_dev_files_app".to_owned()),
        };
        assert_eq!(
            require_isolated_database(
                Some(&forged_database),
                "erpx_dev_files",
                "erpx_dev_files_app",
            )
            .unwrap_err()
            .code,
            "ISOLATED_DATABASE_IDENTITY_MISMATCH"
        );
        let forged_configuration = IsolatedDatabaseBinding {
            database: RuntimeDatabase::Durable {
                configuration: DatabaseConfig::from_url(
                    "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_other",
                )
                .unwrap(),
                identity: ("erpx_dev_files".to_owned(), "erpx_dev_files_app".to_owned()),
            },
            expected: ("erpx_dev_files".to_owned(), "erpx_dev_files_app".to_owned()),
        };
        assert_eq!(
            require_isolated_database(
                Some(&forged_configuration),
                "erpx_dev_files",
                "erpx_dev_files_app",
            )
            .unwrap_err()
            .code,
            "ISOLATED_DATABASE_IDENTITY_MISMATCH"
        );
    }

    #[test]
    fn binding_require_distinct_from_rejects_alias_collisions() {
        let files = binding("erpx_dev_files", "erpx_dev_files_app");
        let same_role = durable("erpx_dev_h001_write", "erpx_dev_files_app");
        assert_eq!(
            files.require_distinct_from(&same_role).unwrap_err().code,
            "ISOLATED_DATABASE_NOT_DISTINCT"
        );
        let same_database = durable("erpx_dev_files", "erpx_dev_h001_write_app");
        assert_eq!(
            files
                .require_distinct_from(&same_database)
                .unwrap_err()
                .code,
            "ISOLATED_DATABASE_NOT_DISTINCT"
        );
        let case_alias = durable("ERPX_DEV_FILES", "erpx_dev_files_app");
        assert_eq!(
            files.require_distinct_from(&case_alias).unwrap_err().code,
            "ISOLATED_DATABASE_NOT_DISTINCT"
        );
        let forged_identity = RuntimeDatabase::Durable {
            configuration: DatabaseConfig::from_url(
                "postgres://erpx_dev_h001_write_app:pw@127.0.0.1:5432/erpx_dev_h001_write",
            )
            .unwrap(),
            identity: (
                "erpx_dev_files".to_owned(),
                "erpx_dev_h001_write_app".to_owned(),
            ),
        };
        assert_eq!(
            files
                .require_distinct_from(&forged_identity)
                .unwrap_err()
                .code,
            "ISOLATED_DATABASE_NOT_DISTINCT"
        );
    }

    #[tokio::test]
    #[ignore = "requires ERPX_TEST_ADMIN_URL with erpx_test_restore_src and erpx_test_restore_dst fixture roles"]
    async fn arch03_restore_fixture_principals_reciprocal_access() {
        use sqlx::{Connection, Row};
        use std::str::FromStr as _;
        let admin_url = std::env::var("ERPX_TEST_ADMIN_URL").expect("ERPX_TEST_ADMIN_URL required");
        let admin_options =
            sqlx::postgres::PgConnectOptions::from_str(&admin_url).expect("invalid admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert!(matches!(admin_options.get_port(), 5432 | 49152));
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let mut admin = sqlx::postgres::PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        let flags = sqlx::query(
            "SELECT rolsuper,rolcreatedb,rolcreaterole FROM pg_roles WHERE rolname=current_user",
        )
        .fetch_one(&mut admin)
        .await
        .unwrap();
        assert!(!flags.try_get::<bool, _>("rolsuper").unwrap());
        assert!(flags.try_get::<bool, _>("rolcreatedb").unwrap());
        assert!(!flags.try_get::<bool, _>("rolcreaterole").unwrap());
        let pair = [
            (uuid::Uuid::new_v4().simple().to_string(), "arch03_a"),
            (uuid::Uuid::new_v4().simple().to_string(), "arch03_b"),
        ];
        let names: Vec<String> = pair
            .iter()
            .map(|(token, _)| format!("erpx_dev_rust_{token}"))
            .collect();
        let mut created: Vec<String> = Vec::new();
        let mut setup_error: Option<sqlx::Error> = None;
        for ((token, slot), name) in pair.iter().zip(&names) {
            match sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                "CREATE DATABASE \"{name}\" TEMPLATE template0"
            )))
            .execute(&mut admin)
            .await
            {
                Ok(_) => created.push(name.clone()),
                Err(error) => {
                    setup_error = Some(error);
                    break;
                }
            }
            if let Err(error) = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS 'erpx-rust-test:{token}:{slot}'"
            )))
            .execute(&mut admin)
            .await
            {
                setup_error = Some(error);
                break;
            }
        }
        if let Some(error) = setup_error {
            for name in &created {
                let _ = sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                    .execute(&mut admin)
                    .await;
            }
            panic!("fixture setup failed: {error:?}");
        }
        let name_a = names[0].clone();
        let name_b = names[1].clone();
        let opts = admin_options.clone();
        let run = tokio::spawn(async move {
            let pool_a = connect_pool(
                &DatabaseConfig::from_options(opts.clone().database(&name_a)).unwrap(),
                PoolLimits {
                    max_connections: 2,
                    acquire_timeout: std::time::Duration::from_secs(5),
                },
            )
            .await
            .unwrap();
            let pool_b = connect_pool(
                &DatabaseConfig::from_options(opts.clone().database(&name_b)).unwrap(),
                PoolLimits {
                    max_connections: 2,
                    acquire_timeout: std::time::Duration::from_secs(5),
                },
            )
            .await
            .unwrap();
            for pool in [&pool_a, &pool_b] {
                sqlx::query("CREATE TABLE arch03_probe(value text NOT NULL)")
                    .execute(pool.raw())
                    .await
                    .unwrap();
                sqlx::query("INSERT INTO arch03_probe VALUES('sentinel')")
                    .execute(pool.raw())
                    .await
                    .unwrap();
                sqlx::query("REVOKE ALL ON TABLE arch03_probe FROM PUBLIC")
                    .execute(pool.raw())
                    .await
                    .unwrap();
            }
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                "GRANT CONNECT ON DATABASE \"{name_a}\" TO erpx_test_restore_src; GRANT USAGE ON SCHEMA public TO erpx_test_restore_src; GRANT SELECT ON TABLE arch03_probe TO erpx_test_restore_src"
            )))
            .execute(pool_a.raw())
            .await
            .unwrap();
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                "GRANT CONNECT ON DATABASE \"{name_b}\" TO erpx_test_restore_dst; GRANT USAGE ON SCHEMA public TO erpx_test_restore_dst; GRANT SELECT ON TABLE arch03_probe TO erpx_test_restore_dst"
            )))
            .execute(pool_b.raw())
            .await
            .unwrap();
            const ACCESS_SQL: &str = "SELECT has_database_privilege('erpx_test_restore_src', $1, 'CONNECT') AS src_a_connect, has_database_privilege('erpx_test_restore_dst', $1, 'CONNECT') AS dst_a_connect, has_database_privilege('erpx_test_restore_src', $2, 'CONNECT') AS src_b_connect, has_database_privilege('erpx_test_restore_dst', $2, 'CONNECT') AS dst_b_connect, has_table_privilege('erpx_test_restore_src', 'arch03_probe', 'SELECT') AS src_probe_select, has_table_privilege('erpx_test_restore_dst', 'arch03_probe', 'SELECT') AS dst_probe_select";
            let access_a = sqlx::query(ACCESS_SQL)
                .bind(&name_a)
                .bind(&name_b)
                .fetch_one(pool_a.raw())
                .await
                .unwrap();
            assert!(access_a.try_get::<bool, _>("src_a_connect").unwrap());
            assert!(!access_a.try_get::<bool, _>("dst_a_connect").unwrap());
            assert!(!access_a.try_get::<bool, _>("src_b_connect").unwrap());
            assert!(access_a.try_get::<bool, _>("dst_b_connect").unwrap());
            assert!(access_a.try_get::<bool, _>("src_probe_select").unwrap());
            assert!(!access_a.try_get::<bool, _>("dst_probe_select").unwrap());
            let access_b = sqlx::query(ACCESS_SQL)
                .bind(&name_a)
                .bind(&name_b)
                .fetch_one(pool_b.raw())
                .await
                .unwrap();
            assert!(access_b.try_get::<bool, _>("dst_b_connect").unwrap());
            assert!(!access_b.try_get::<bool, _>("src_b_connect").unwrap());
            assert!(!access_b.try_get::<bool, _>("dst_a_connect").unwrap());
            assert!(access_b.try_get::<bool, _>("src_a_connect").unwrap());
            assert!(access_b.try_get::<bool, _>("dst_probe_select").unwrap());
            assert!(!access_b.try_get::<bool, _>("src_probe_select").unwrap());
            pool_a.close().await;
            pool_b.close().await;
        })
        .await;
        for ((token, slot), name) in pair.iter().zip(&names) {
            let own = sqlx::query("SELECT pg_get_userbyid(datdba)::text AS owner,shobj_description(oid,'pg_database') AS lease FROM pg_database WHERE datname=$1")
                .bind(name)
                .fetch_one(&mut admin)
                .await
                .unwrap();
            assert_eq!(
                own.try_get::<String, _>("owner").unwrap(),
                "erpx_test_admin"
            );
            assert_eq!(
                own.try_get::<String, _>("lease").unwrap(),
                format!("erpx-rust-test:{token}:{slot}")
            );
            for attempt in 0..30 {
                match sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                    .execute(&mut admin)
                    .await
                {
                    Ok(_) => break,
                    Err(e)
                        if e.as_database_error().and_then(|d| d.code()).as_deref()
                            == Some("55006")
                            && attempt < 29 =>
                    {
                        tokio::time::sleep(std::time::Duration::from_millis(100)).await
                    }
                    Err(e) => panic!(
                        "cleanup failed: {:?}",
                        e.as_database_error().and_then(|d| d.code())
                    ),
                }
            }
        }
        if let Err(e) = run {
            if e.is_panic() {
                std::panic::resume_unwind(e.into_panic());
            }
            panic!("restore principals test cancelled");
        }
    }

    #[test]
    fn scoped_product_binding_accepts_two_products() {
        let finance = scoped(
            "h001",
            "finance",
            "erpx_dev_h001_finance",
            "erpx_dev_h001_finance_app",
        );
        assert_eq!(finance.scope().tenant(), "h001");
        assert_eq!(finance.scope().product(), "finance");
        assert_eq!(finance.scope().database(), "erpx_dev_h001_finance");
        assert_eq!(finance.scope().role(), "erpx_dev_h001_finance_app");
        assert_eq!(finance.database_name(), Some("erpx_dev_h001_finance"));
        assert!(
            require_scoped_product_database(
                Some(&finance),
                "h001",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app"
            )
            .is_ok()
        );
        let pos = scoped("h002", "pos", "erpx_dev_h002_pos", "erpx_dev_h002_pos_app");
        assert_eq!(pos.scope().product(), "pos");
        assert_eq!(pos.database_name(), Some("erpx_dev_h002_pos"));
        assert!(
            require_scoped_product_database(
                Some(&pos),
                "h002",
                "pos",
                "erpx_dev_h002_pos",
                "erpx_dev_h002_pos_app"
            )
            .is_ok()
        );
        let from_url = ScopedProductDatabaseBinding::from_exact_url(
            "postgresql://erpx_dev_h001_finance_app:synthetic@127.0.0.1:5432/erpx_dev_h001_finance",
            scope(
                "h001",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app",
            ),
        )
        .unwrap();
        assert_eq!(from_url.database_name(), Some("erpx_dev_h001_finance"));
    }

    #[test]
    fn scoped_product_from_exact_url_rejects_options_and_encoded_credentials() {
        let accepted = ScopedProductDatabaseBinding::from_exact_url(
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance",
            scope(
                "h001",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app",
            ),
        )
        .unwrap();
        assert_eq!(accepted.database_name(), Some("erpx_dev_h001_finance"));
        for url in [
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance?options=-c%20search_path%3Devil",
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance?options[search_path]=evil",
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance?options[synchronous_commit]=off&options[search_path]=evil",
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance?user=erpx_test_admin",
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance?dbname=erpx_dev_control",
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance?host=db.example.test",
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance?hostaddr=8.8.8.8",
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance?port=9999",
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance?password=evil",
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance?application_name=evil",
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance?sslmode=require",
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance#options=-c%20search_path%3Devil",
            "postgres://%65rpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx%5Fdev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx_dev_h001_finance_app%40evil:pw@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx_dev_h001_finance_app%3Aevil:pw@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://%2565rpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx_dev_h001_finance_app:pw%40evil@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx_dev_h001_finance_app:pw%3Foptions%3D-c%20search_path%3Devil@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx_dev_h001_finance_app:pw%23evil@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx_dev_h001_finance_app:pw%2Fevil@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx_dev_h001_finance_app:p%3Aw@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx_dev_h001_finance_app:p@w@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx_dev_h001_finance\t_app:pw@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx_dev_h001_finance\n_app:pw@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx_dev_h001_finance_app:p\tw@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx_dev_h001_finance_app:p w@127.0.0.1:5432/erpx_dev_h001_finance",
            "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance%3Foptions%3Devil",
        ] {
            assert_eq!(
                ScopedProductDatabaseBinding::from_exact_url(
                    url,
                    scope(
                        "h001",
                        "finance",
                        "erpx_dev_h001_finance",
                        "erpx_dev_h001_finance_app",
                    ),
                )
                .unwrap_err()
                .code,
                "SCOPED_PRODUCT_DATABASE_INVALID",
                "{url}"
            );
        }
    }

    #[test]
    fn scoped_product_scope_rejects_role_mismatch_and_unknown_product() {
        for (tenant, product, database, role) in [
            (
                "h001",
                "finance",
                "erpx_dev_h001_write",
                "erpx_dev_h001_read_app",
            ),
            (
                "h001",
                "finance",
                "erpx_dev_h001_write",
                "erpx_dev_h002_write_app",
            ),
            (
                "h001",
                "finance",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write",
            ),
            ("h001", "finance", "erpx_dev_h001_write", ""),
            (
                "h001",
                "files",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_app",
            ),
            (
                "h001",
                "unknown-product",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_app",
            ),
            (
                "h001",
                "Finance",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_app",
            ),
            (
                "",
                "finance",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_app",
            ),
        ] {
            assert_eq!(
                ProductDatabaseScope::configured(tenant, product, database, role)
                    .err()
                    .expect("invalid scope should be rejected")
                    .code,
                "SCOPED_PRODUCT_DATABASE_INVALID",
                "{tenant} {product} {database} {role}"
            );
        }
        let wrong_role = ScopedProductDatabaseBinding::new(
            durable("erpx_dev_h001_write", "erpx_dev_files_app"),
            scope(
                "h001",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app",
            ),
        );
        assert_eq!(
            wrong_role.unwrap_err().code,
            "SCOPED_PRODUCT_DATABASE_INVALID"
        );
        for url in [
            "postgres://erpx_dev_h002_write_app:pw@127.0.0.1:5432/erpx_dev_h001_write",
            "postgres://erpx_dev_h001_write_app:pw@127.0.0.1:5432/erpx_dev_h002_write",
            "postgres://erpx_dev_h001_write_app:pw@127.0.0.1:5432/erpx_dev_h001_write?sslmode=require",
            "postgres://erpx_dev_h001_write_app:@127.0.0.1:5432/erpx_dev_h001_write",
        ] {
            assert_eq!(
                ScopedProductDatabaseBinding::from_exact_url(
                    url,
                    scope(
                        "h001",
                        "finance",
                        "erpx_dev_h001_finance",
                        "erpx_dev_h001_finance_app"
                    ),
                )
                .unwrap_err()
                .code,
                "SCOPED_PRODUCT_DATABASE_INVALID",
                "{url}"
            );
        }
    }

    #[test]
    fn scoped_product_binding_rejects_shared_fallback() {
        for (tenant, product, database, role) in [
            (
                "control",
                "finance",
                "erpx_dev_control",
                "erpx_dev_control_app",
            ),
            ("h001", "finance", "erpx_dev_files", "erpx_dev_files_app"),
            ("files", "finance", "erpx_dev_files", "erpx_dev_files_app"),
            (
                "h002",
                "finance",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_app",
            ),
        ] {
            assert_eq!(
                ProductDatabaseScope::configured(tenant, product, database, role)
                    .err()
                    .expect("invalid scope should be rejected")
                    .code,
                "SCOPED_PRODUCT_DATABASE_INVALID",
                "{tenant} {product} {database} {role}"
            );
        }
        assert_eq!(
            require_scoped_product_database(
                None,
                "h001",
                "finance",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_app"
            )
            .unwrap_err()
            .code,
            "SCOPED_PRODUCT_DATABASE_REQUIRED"
        );
        let token = "0123456789abcdef0123456789abcdef";
        let leased = RuntimeDatabase::Leased(
            LeasedDevelopmentDatabase::parse(
                &format!("postgres://erpx_test_admin:pw@127.0.0.1:5432/erpx_dev_rust_{token}"),
                token,
            )
            .unwrap(),
        );
        assert_eq!(
            ScopedProductDatabaseBinding::new(
                leased,
                scope(
                    "h001",
                    "finance",
                    "erpx_dev_h001_finance",
                    "erpx_dev_h001_finance_app"
                ),
            )
            .unwrap_err()
            .code,
            "SCOPED_PRODUCT_DATABASE_INVALID"
        );
    }

    #[test]
    fn scoped_product_scope_rejects_reassigned_identical_dsn() {
        for (tenant, product, database, role) in [
            (
                "h001",
                "pos",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app",
            ),
            (
                "h001",
                "finance",
                "erpx_dev_h001_pos",
                "erpx_dev_h001_pos_app",
            ),
            (
                "h002",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app",
            ),
            (
                "h001",
                "finance",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_app",
            ),
            (
                "h001",
                "pos",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_app",
            ),
            (
                "control",
                "finance",
                "erpx_dev_control",
                "erpx_dev_control_app",
            ),
            ("h001", "finance", "erpx_dev_files", "erpx_dev_files_app"),
        ] {
            assert_eq!(
                ProductDatabaseScope::configured(tenant, product, database, role)
                    .err()
                    .expect("reassigned or shared scope should be rejected")
                    .code,
                "SCOPED_PRODUCT_DATABASE_INVALID",
                "{tenant} {product} {database} {role}"
            );
        }
        let forged = ProductDatabaseScope {
            tenant: "h001".to_owned(),
            product: "pos".to_owned(),
            database: "erpx_dev_h001_finance".to_owned(),
            role: "erpx_dev_h001_finance_app".to_owned(),
        };
        assert_eq!(
            ScopedProductDatabaseBinding::new(
                durable("erpx_dev_h001_finance", "erpx_dev_h001_finance_app"),
                forged,
            )
            .unwrap_err()
            .code,
            "SCOPED_PRODUCT_DATABASE_INVALID"
        );
        assert_eq!(
            ScopedProductDatabaseBinding::from_exact_url(
                "postgres://erpx_dev_h001_finance_app:pw@127.0.0.1:5432/erpx_dev_h001_finance",
                scope("h001", "pos", "erpx_dev_h001_pos", "erpx_dev_h001_pos_app"),
            )
            .unwrap_err()
            .code,
            "SCOPED_PRODUCT_DATABASE_INVALID"
        );
    }

    #[test]
    fn require_scoped_product_database_rejects_cross_binding() {
        let finance = scoped(
            "h001",
            "finance",
            "erpx_dev_h001_finance",
            "erpx_dev_h001_finance_app",
        );
        for (tenant, product, database, role) in [
            (
                "h001",
                "pos",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_app",
            ),
            (
                "h002",
                "finance",
                "erpx_dev_h002_write",
                "erpx_dev_h002_write_app",
            ),
            (
                "h001",
                "finance",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_jobs",
            ),
            (
                "h001",
                "unknown-product",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_app",
            ),
        ] {
            assert_eq!(
                require_scoped_product_database(Some(&finance), tenant, product, database, role)
                    .unwrap_err()
                    .code,
                "SCOPED_PRODUCT_DATABASE_MISMATCH",
                "{tenant} {product} {database} {role}"
            );
        }
        let forged = ScopedProductDatabaseBinding {
            database: durable("erpx_dev_h002_write", "erpx_dev_h002_write_app"),
            scope: scope(
                "h001",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app",
            ),
        };
        assert_eq!(
            require_scoped_product_database(
                Some(&forged),
                "h001",
                "finance",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_app"
            )
            .unwrap_err()
            .code,
            "SCOPED_PRODUCT_DATABASE_MISMATCH"
        );
        let same = durable("erpx_dev_h001_finance", "erpx_dev_h001_finance_app");
        assert_eq!(
            finance.require_distinct_from(&same).unwrap_err().code,
            "SCOPED_PRODUCT_DATABASE_NOT_DISTINCT"
        );
        let other = durable("erpx_dev_h002_pos", "erpx_dev_h002_pos_app");
        assert!(finance.require_distinct_from(&other).is_ok());
    }

    #[test]
    fn resolve_scoped_product_database_fails_closed_in_isolated_mode() {
        let finance = scoped(
            "h001",
            "finance",
            "erpx_dev_h001_finance",
            "erpx_dev_h001_finance_app",
        );
        let exact = resolve_scoped_product_database(
            Some(&finance),
            true,
            "h001",
            "finance",
            "erpx_dev_h001_finance",
            "erpx_dev_h001_finance_app",
        )
        .unwrap();
        assert_eq!(exact.unwrap().scope().product(), "finance");
        assert_eq!(
            resolve_scoped_product_database(
                None,
                true,
                "h001",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app",
            )
            .unwrap_err()
            .code,
            "SCOPED_PRODUCT_DATABASE_REQUIRED"
        );
        assert_eq!(
            resolve_scoped_product_database(
                Some(&finance),
                true,
                "h001",
                "pos",
                "erpx_dev_h001_pos",
                "erpx_dev_h001_pos_app",
            )
            .unwrap_err()
            .code,
            "SCOPED_PRODUCT_DATABASE_MISMATCH"
        );
        assert_eq!(
            resolve_scoped_product_database(
                Some(&finance),
                true,
                "h001",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_pos_app",
            )
            .unwrap_err()
            .code,
            "SCOPED_PRODUCT_DATABASE_MISMATCH"
        );
        let forged = ScopedProductDatabaseBinding {
            database: durable("erpx_dev_h002_finance", "erpx_dev_h002_finance_app"),
            scope: scope(
                "h001",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app",
            ),
        };
        assert_eq!(
            resolve_scoped_product_database(
                Some(&forged),
                true,
                "h001",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app",
            )
            .unwrap_err()
            .code,
            "SCOPED_PRODUCT_DATABASE_MISMATCH"
        );
        assert!(
            resolve_scoped_product_database(
                None,
                false,
                "h001",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app",
            )
            .unwrap()
            .is_none()
        );
        assert!(
            resolve_scoped_product_database(
                None,
                false,
                "h001",
                "finance",
                "erpx_dev_h001_write",
                "erpx_dev_h001_write_app",
            )
            .unwrap()
            .is_none()
        );
        let shared_exact = resolve_scoped_product_database(
            Some(&finance),
            false,
            "h001",
            "finance",
            "erpx_dev_h001_finance",
            "erpx_dev_h001_finance_app",
        )
        .unwrap();
        assert_eq!(shared_exact.unwrap().scope().database(), "erpx_dev_h001_finance");
        assert_eq!(
            resolve_scoped_product_database(
                Some(&finance),
                false,
                "h001",
                "pos",
                "erpx_dev_h001_pos",
                "erpx_dev_h001_pos_app",
            )
            .unwrap_err()
            .code,
            "SCOPED_PRODUCT_DATABASE_MISMATCH"
        );
        assert_eq!(
            resolve_scoped_product_database(
                Some(&forged),
                false,
                "h001",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app",
            )
            .unwrap_err()
            .code,
            "SCOPED_PRODUCT_DATABASE_MISMATCH"
        );
    }

    #[test]
    fn leased_database_name_is_visible_for_distinctness() {
        let token = "0123456789abcdef0123456789abcdef";
        let leased = RuntimeDatabase::Leased(
            LeasedDevelopmentDatabase::parse(
                &format!("postgres://erpx_test_admin:pw@127.0.0.1:5432/erpx_dev_rust_{token}"),
                token,
            )
            .unwrap(),
        );
        assert_eq!(
            leased.database_name(),
            Some(format!("erpx_dev_rust_{token}").as_str())
        );
        let finance = scoped(
            "h001",
            "finance",
            "erpx_dev_h001_finance",
            "erpx_dev_h001_finance_app",
        );
        assert!(finance.require_distinct_from(&leased).is_ok());
    }

    #[tokio::test]
    async fn durable_connect_rejects_identity_configuration_mismatch() {
        let limits = PoolLimits {
            max_connections: 1,
            acquire_timeout: std::time::Duration::from_secs(1),
        };
        let forged = RuntimeDatabase::Durable {
            configuration: DatabaseConfig::from_url(
                "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_control",
            )
            .unwrap(),
            identity: ("erpx_dev_files".to_owned(), "erpx_dev_files_app".to_owned()),
        };
        assert_eq!(
            forged
                .connect(limits)
                .await
                .err()
                .expect("forged durable pool should be rejected")
                .code,
            "RUNTIME_DATABASE_IDENTITY_INVALID"
        );
        assert_eq!(
            forged
                .connect_named(limits, "worker")
                .await
                .err()
                .expect("forged durable named pool should be rejected")
                .code,
            "RUNTIME_DATABASE_IDENTITY_INVALID"
        );
        let forged_isolated = IsolatedDatabaseBinding {
            database: RuntimeDatabase::Durable {
                configuration: DatabaseConfig::from_url(
                    "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_control",
                )
                .unwrap(),
                identity: ("erpx_dev_files".to_owned(), "erpx_dev_files_app".to_owned()),
            },
            expected: ("erpx_dev_files".to_owned(), "erpx_dev_files_app".to_owned()),
        };
        assert_eq!(
            forged_isolated
                .connect(limits)
                .await
                .err()
                .expect("forged isolated pool should be rejected")
                .code,
            "RUNTIME_DATABASE_IDENTITY_INVALID"
        );
        let forged_scoped = ScopedProductDatabaseBinding {
            database: RuntimeDatabase::Durable {
                configuration: DatabaseConfig::from_url(
                    "postgres://erpx_dev_h001_write_app:pw@127.0.0.1:5432/erpx_dev_h002_write",
                )
                .unwrap(),
                identity: (
                    "erpx_dev_h001_write".to_owned(),
                    "erpx_dev_h001_write_app".to_owned(),
                ),
            },
            scope: scope(
                "h001",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app",
            ),
        };
        assert_eq!(
            forged_scoped
                .connect_named(limits, "worker")
                .await
                .err()
                .expect("forged scoped pool should be rejected")
                .code,
            "RUNTIME_DATABASE_IDENTITY_INVALID"
        );
    }

    #[test]
    fn durable_session_matches_rejects_forged_owner_role() {
        let identity = (
            "erpx_dev_files".to_owned(),
            "erpx_dev_files_app".to_owned(),
        );
        assert!(durable_session_matches(
            &identity,
            "erpx_dev_files_app",
            "erpx_dev_files_app",
            "erpx_dev_files"
        ));
        for (role, session_role, database) in [
            ("erpx_test_admin", "erpx_test_admin", "erpx_dev_files"),
            ("postgres", "postgres", "erpx_dev_files"),
            ("erpx_dev_h001_write_app", "erpx_dev_h001_write_app", "erpx_dev_files"),
            ("erpx_dev_files_app", "erpx_dev_files_app", "erpx_dev_h001_write"),
            ("", "", "erpx_dev_files"),
            ("erpx_dev_files_app", "erpx_dev_files_app", ""),
            ("erpx_dev_files_app", "erpx_test_admin", "erpx_dev_files"),
            ("erpx_dev_files_app", "postgres", "erpx_dev_files"),
            (
                "erpx_dev_files_app",
                "erpx_dev_h001_write_app",
                "erpx_dev_files",
            ),
            ("erpx_test_admin", "erpx_dev_files_app", "erpx_dev_files"),
            ("erpx_dev_files_app", "", "erpx_dev_files"),
        ] {
            assert!(
                !durable_session_matches(&identity, role, session_role, database),
                "{role} {session_role} {database}"
            );
        }
        let scoped_identity = (
            "erpx_dev_h001_write".to_owned(),
            "erpx_dev_h001_write_app".to_owned(),
        );
        assert!(!durable_session_matches(
            &scoped_identity,
            "erpx_test_admin",
            "erpx_test_admin",
            "erpx_dev_h001_write"
        ));
        assert!(!durable_session_matches(
            &scoped_identity,
            "erpx_dev_h001_write_app",
            "erpx_test_admin",
            "erpx_dev_h001_write"
        ));
        assert!(!durable_session_matches(
            &("".to_owned(), "erpx_dev_files_app".to_owned()),
            "erpx_dev_files_app",
            "erpx_dev_files_app",
            "",
        ));
    }

    #[test]
    fn scoped_product_scope_accepts_longest_valid_identity() {
        let tenant = "a".repeat(42);
        let database = format!("erpx_dev_{tenant}_finance");
        let role = format!("{database}_app");
        assert_eq!(database.len(), 59);
        assert_eq!(role.len(), 63);
        let valid = scope(&tenant, "finance", &database, &role);
        assert_eq!(valid.database(), database);
        assert_eq!(valid.role(), role);
        let bound = scoped(&tenant, "finance", &database, &role);
        assert!(require_scoped_product_database(
            Some(&bound),
            &tenant,
            "finance",
            &database,
            &role
        )
        .is_ok());
        let tenant = "b".repeat(36);
        let database = format!("erpx_dev_{tenant}_manufacturing");
        let role = format!("{database}_app");
        assert_eq!(database.len(), 59);
        assert_eq!(role.len(), 63);
        assert!(ProductDatabaseScope::configured(&tenant, "manufacturing", &database, &role).is_ok());
    }

    #[test]
    fn scoped_product_scope_rejects_identifier_overflow() {
        for (tenant_len, product) in [(43, "finance"), (47, "finance"), (37, "manufacturing")] {
            let tenant = "a".repeat(tenant_len);
            let database = format!("erpx_dev_{tenant}_{product}");
            let role = format!("{database}_app");
            assert!(role.len() > 63, "{tenant_len} {product}");
            match ProductDatabaseScope::configured(&tenant, product, &database, &role) {
                Err(error) => assert_eq!(
                    error.code,
                    "SCOPED_PRODUCT_DATABASE_INVALID",
                    "{tenant_len} {product}"
                ),
                Ok(_) => panic!("invalid scope should be rejected: {tenant_len} {product}"),
            }
            let forged = ProductDatabaseScope {
                tenant: tenant.clone(),
                product: product.to_owned(),
                database: database.clone(),
                role: role.clone(),
            };
            assert_eq!(
                ScopedProductDatabaseBinding::new(durable(&database, &role), forged)
                    .unwrap_err()
                    .code,
                "SCOPED_PRODUCT_DATABASE_INVALID",
                "{tenant_len} {product}"
            );
        }
        let tenant = "a".repeat(42);
        let database = format!("erpx_dev_{tenant}_finance");
        let overlong_role = format!("{database}_appx");
        assert_eq!(overlong_role.len(), 64);
        match ProductDatabaseScope::configured(&tenant, "finance", &database, &overlong_role) {
            Err(error) => assert_eq!(error.code, "SCOPED_PRODUCT_DATABASE_INVALID"),
            Ok(_) => panic!("invalid scope should be rejected"),
        }
    }

    #[test]
    fn scoped_product_scope_rejects_noncanonical_tenant() {
        for tenant in ["_h001", "h001_", "h__001", "_", "h001__", "__h001", "H001"] {
            let database = format!("erpx_dev_{tenant}_finance");
            let role = format!("{database}_app");
            match ProductDatabaseScope::configured(tenant, "finance", &database, &role) {
                Err(error) => assert_eq!(
                    error.code,
                    "SCOPED_PRODUCT_DATABASE_INVALID",
                    "{tenant}"
                ),
                Ok(_) => panic!("invalid scope should be rejected: {tenant}"),
            }
            let forged = ProductDatabaseScope {
                tenant: tenant.to_owned(),
                product: "finance".to_owned(),
                database: database.clone(),
                role: role.clone(),
            };
            assert_eq!(
                ScopedProductDatabaseBinding::new(durable(&database, &role), forged)
                    .unwrap_err()
                    .code,
                "SCOPED_PRODUCT_DATABASE_INVALID",
                "{tenant}"
            );
        }
        assert!(ProductDatabaseScope::configured(
            "h_001",
            "finance",
            "erpx_dev_h_001_finance",
            "erpx_dev_h_001_finance_app"
        )
        .is_ok());
    }

    #[test]
    fn distinctness_rejects_truncation_collisions() {
        let prefix = format!("erpx_dev_{}", "a".repeat(54));
        assert_eq!(prefix.len(), 63);
        let first = format!("{prefix}b");
        let second = format!("{prefix}c");
        assert!(pg_alias_eq(&first, &second));
        assert!(pg_alias_eq(&first, &format!("{prefix}b_extra")));
        assert!(!pg_alias_eq(
            &first,
            &format!("erpx_dev_{}b", "c".repeat(54))
        ));
        let forged = ScopedProductDatabaseBinding {
            database: durable(&first, &format!("{first}_app")),
            scope: scope(
                "h001",
                "finance",
                "erpx_dev_h001_finance",
                "erpx_dev_h001_finance_app",
            ),
        };
        assert_eq!(
            forged
                .require_distinct_from(&durable(&second, &format!("{second}_app")))
                .unwrap_err()
                .code,
            "SCOPED_PRODUCT_DATABASE_NOT_DISTINCT"
        );
        let overlong_identity = (first.clone(), format!("{first}_app"));
        assert!(!durable_session_matches(
            &overlong_identity,
            &overlong_identity.1,
            &overlong_identity.1,
            &overlong_identity.0
        ));
    }

    #[test]
    fn trusted_files_binding_accepts_canonical_files_identity() {
        let binding = IsolatedDatabaseBinding::trusted_files(durable(
            ISOLATED_FILES_DATABASE,
            ISOLATED_FILES_ROLE,
        ))
        .unwrap();
        assert_eq!(binding.database_name(), Some(ISOLATED_FILES_DATABASE));
        assert_eq!(
            binding.expected_identity(),
            &(
                ISOLATED_FILES_DATABASE.to_owned(),
                ISOLATED_FILES_ROLE.to_owned()
            )
        );
        for url in [
            "postgres://erpx_dev_files_app:synthetic@127.0.0.1:5432/erpx_dev_files",
            "postgresql://erpx_dev_files_app:synthetic@127.0.0.1:5432/erpx_dev_files",
        ] {
            let binding = IsolatedDatabaseBinding::trusted_files_from_exact_url(url).unwrap();
            assert_eq!(binding.database_name(), Some(ISOLATED_FILES_DATABASE), "{url}");
            assert_eq!(
                binding.expected_identity(),
                &(
                    ISOLATED_FILES_DATABASE.to_owned(),
                    ISOLATED_FILES_ROLE.to_owned()
                ),
                "{url}"
            );
        }
    }

    #[test]
    fn trusted_files_binding_rejects_alias_and_forged_identities() {
        for (database, role) in [
            ("erpx_dev_control", "erpx_dev_control_app"),
            ("erpx_dev_h001_write", "erpx_dev_h001_write_app"),
            ("erpx_dev_h001_finance", "erpx_dev_h001_finance_app"),
            ("ERPX_DEV_FILES", "erpx_dev_files_app"),
            ("erpx_dev_files", "ERPX_DEV_FILES_APP"),
            ("erpx_dev_files", "erpx_dev_control_app"),
            ("erpx_dev_control", "erpx_dev_files_app"),
        ] {
            assert_eq!(
                IsolatedDatabaseBinding::trusted_files(durable(database, role))
                    .unwrap_err()
                    .code,
                "ISOLATED_DATABASE_IDENTITY_INVALID",
                "{database} {role}"
            );
        }
        let config_mismatch = RuntimeDatabase::Durable {
            configuration: DatabaseConfig::from_url(
                "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_control",
            )
            .unwrap(),
            identity: (
                ISOLATED_FILES_DATABASE.to_owned(),
                ISOLATED_FILES_ROLE.to_owned(),
            ),
        };
        assert_eq!(
            IsolatedDatabaseBinding::trusted_files(config_mismatch)
                .unwrap_err()
                .code,
            "ISOLATED_DATABASE_IDENTITY_INVALID"
        );
        let token = "0123456789abcdef0123456789abcdef";
        let leased = RuntimeDatabase::Leased(
            LeasedDevelopmentDatabase::parse(
                &format!("postgres://erpx_test_admin:pw@127.0.0.1:5432/erpx_dev_rust_{token}"),
                token,
            )
            .unwrap(),
        );
        assert_eq!(
            IsolatedDatabaseBinding::trusted_files(leased)
                .unwrap_err()
                .code,
            "ISOLATED_DATABASE_IDENTITY_INVALID"
        );
        for url in [
            "POSTGRES://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_files",
            "PostgreSQL://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_files",
            "postgres://ERPX_DEV_FILES_APP:pw@127.0.0.1:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/ERPX_DEV_FILES",
            "postgres://%65rpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx%5Fdev%5Ffiles",
            "postgres://erpx_dev_files_app:p%40evil@127.0.0.1:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:p@w@127.0.0.1:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@localhost:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@[::1]:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.1:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1.:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@2130706433:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:05432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_files/",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432//erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_files?sslmode=require",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_files#frag",
            "postgres://erpx_dev_files_app:@127.0.0.1:5432/erpx_dev_files",
            "postgres://erpx_test_admin:pw@127.0.0.1:5432/erpx_dev_files",
            "postgres://erpx_dev_files_app:pw@127.0.0.1:5432/erpx_dev_control",
        ] {
            assert_eq!(
                IsolatedDatabaseBinding::trusted_files_from_exact_url(url)
                    .unwrap_err()
                    .code,
                "ISOLATED_DATABASE_IDENTITY_INVALID",
                "{url}"
            );
        }
    }

    #[test]
    fn require_trusted_files_database_fails_closed() {
        assert_eq!(
            require_trusted_files_database(None, &[]).unwrap_err().code,
            "ISOLATED_DATABASE_REQUIRED"
        );
        let exact = binding(ISOLATED_FILES_DATABASE, ISOLATED_FILES_ROLE);
        let control = durable("erpx_dev_control", "erpx_dev_control_app");
        let holding = durable("erpx_dev_h001_write", "erpx_dev_h001_write_app");
        let finance = durable("erpx_dev_h001_finance", "erpx_dev_h001_finance_app");
        let token = "0123456789abcdef0123456789abcdef";
        let leased = RuntimeDatabase::Leased(
            LeasedDevelopmentDatabase::parse(
                &format!("postgres://erpx_test_admin:pw@127.0.0.1:5432/erpx_dev_rust_{token}"),
                token,
            )
            .unwrap(),
        );
        let verified = require_trusted_files_database(
            Some(&exact),
            &[&control, &holding, &finance, &leased],
        )
        .unwrap();
        assert_eq!(verified.database_name(), Some(ISOLATED_FILES_DATABASE));
        assert_eq!(
            verified.expected_identity(),
            &(
                ISOLATED_FILES_DATABASE.to_owned(),
                ISOLATED_FILES_ROLE.to_owned()
            )
        );
        let forged = IsolatedDatabaseBinding {
            database: durable("erpx_dev_control", "erpx_dev_control_app"),
            expected: (
                ISOLATED_FILES_DATABASE.to_owned(),
                ISOLATED_FILES_ROLE.to_owned(),
            ),
        };
        assert_eq!(
            require_trusted_files_database(Some(&forged), &[&holding])
                .unwrap_err()
                .code,
            "ISOLATED_DATABASE_IDENTITY_MISMATCH"
        );
        for owner in [
            durable(ISOLATED_FILES_DATABASE, ISOLATED_FILES_ROLE),
            durable("erpx_dev_other", ISOLATED_FILES_ROLE),
            durable(ISOLATED_FILES_DATABASE, "erpx_dev_other_app"),
            durable("ERPX_DEV_FILES", "erpx_dev_other_app"),
            durable("erpx_dev_other", "ERPX_DEV_FILES_APP"),
        ] {
            assert_eq!(
                require_trusted_files_database(Some(&exact), &[&owner])
                    .unwrap_err()
                    .code,
                "ISOLATED_DATABASE_NOT_DISTINCT"
            );
        }
    }
}
