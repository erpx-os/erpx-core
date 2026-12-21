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
            Self::Leased(_) => None,
            Self::Durable { configuration, .. } => configuration.database_name(),
        }
    }
    pub(crate) async fn connect(
        &self,
        limits: PoolLimits,
    ) -> Result<DatabasePool, PersistenceError> {
        match self {
            Self::Leased(database) => database.connect(limits).await,
            Self::Durable { configuration, .. } => connect_pool(configuration, limits).await,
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
            Self::Durable { configuration, .. } => {
                connect_pool(&configuration.with_application_name(application)?, limits).await
            }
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

pub(crate) const ISOLATED_FILES_DATABASE_IDENTITIES: [(&str, &str); 1] = [
    ("erpx_dev_files", "erpx_dev_files_app"),
];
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
        let canonical_path = format!("/{expected_database}");
        let canonical_suffix = format!("@127.0.0.1:5432/{expected_database}");
        let endpoint = url::Url::parse(url).map_err(|_| PersistenceError::new(INVALID))?;
        if !matches!(endpoint.scheme(), "postgres" | "postgresql")
            || endpoint.host_str() != Some("127.0.0.1")
            || endpoint.port() != Some(5432)
            || endpoint.username() != expected_role
            || endpoint.password().is_none_or(str::is_empty)
            || endpoint.path() != canonical_path.as_str()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
            || !url.ends_with(&canonical_suffix)
        {
            return Err(PersistenceError::new(INVALID));
        }
        let configuration =
            DatabaseConfig::from_url(url).map_err(|_| PersistenceError::new(INVALID))?;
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
    pub(crate) fn database(&self) -> &RuntimeDatabase {
        &self.database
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
            left == right || left.eq_ignore_ascii_case(right)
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
            assert_eq!(isolated_files_identity(database, role), None, "{database} {role}");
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
            files.require_distinct_from(&same_database).unwrap_err().code,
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
            identity: ("erpx_dev_files".to_owned(), "erpx_dev_h001_write_app".to_owned()),
        };
        assert_eq!(
            files.require_distinct_from(&forged_identity).unwrap_err().code,
            "ISOLATED_DATABASE_NOT_DISTINCT"
        );
    }
}
