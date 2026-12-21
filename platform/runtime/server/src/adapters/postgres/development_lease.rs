//! The deliberately narrow bootstrap permit for disposable native-worker tests.
//! Endpoint checks happen before any connection; server ownership/lease checks
//! happen before a caller can obtain the pool. It never creates/migrates/drops DBs.
use super::{
    PersistenceError,
    config::DatabaseConfig,
    pool::{DatabasePool, PoolLimits, connect_pool},
};
use sqlx::Row;
#[derive(Clone)]
pub struct LeasedDevelopmentDatabase {
    configuration: DatabaseConfig,
    database: String,
    lease: String,
    token: String,
    slot: Option<String>,
}
impl std::fmt::Debug for LeasedDevelopmentDatabase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LeasedDevelopmentDatabase([REDACTED])")
    }
}
impl LeasedDevelopmentDatabase {
    pub fn parse(url: &str, token: &str) -> Result<Self, PersistenceError> {
        Self::parse_slot(url, token, None)
    }
    pub fn parse_scoped(url: &str, token: &str, slot: &str) -> Result<Self, PersistenceError> {
        Self::parse_slot(url, token, Some(slot))
    }
    fn parse_slot(url: &str, token: &str, slot: Option<&str>) -> Result<Self, PersistenceError> {
        if slot.is_some_and(|slot| {
            slot.is_empty()
                || slot.len() > 32
                || !slot
                    .bytes()
                    .next()
                    .is_some_and(|byte| byte.is_ascii_lowercase())
                || !slot.bytes().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
                })
                || slot.ends_with('_')
        }) {
            return Err(PersistenceError::new(
                "EXACT_LEASED_DEVELOPMENT_DATABASE_REQUIRED",
            ));
        }
        let endpoint = url::Url::parse(url)
            .map_err(|_| PersistenceError::new("EXACT_LEASED_DEVELOPMENT_DATABASE_REQUIRED"))?;
        let expected = format!("erpx_dev_rust_{token}");
        if endpoint.host_str() != Some("127.0.0.1")
            || !matches!(endpoint.port(), Some(5432 | 49152))
            || endpoint.username() != "erpx_test_admin"
            || endpoint.password().is_none_or(str::is_empty)
            || endpoint.path() != format!("/{expected}")
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
        {
            return Err(PersistenceError::new(
                "EXACT_LEASED_DEVELOPMENT_DATABASE_REQUIRED",
            ));
        }
        let mut configuration = DatabaseConfig::from_url(url)?;
        if token.len() != 32
            || !token
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            || configuration.options.get_socket().is_some()
            || configuration.options.get_options().is_some()
            || configuration.options.get_host() != "127.0.0.1"
            || Some(configuration.options.get_port()) != endpoint.port()
            || configuration.options.get_username() != "erpx_test_admin"
            || configuration.options.get_database()
                != Some(format!("erpx_dev_rust_{token}").as_str())
        {
            return Err(PersistenceError::new(
                "EXACT_LEASED_DEVELOPMENT_DATABASE_REQUIRED",
            ));
        }
        configuration.options = configuration
            .options
            .ssl_mode(sqlx::postgres::PgSslMode::Disable)
            .application_name("erpx-leased-development-worker");
        Ok(Self {
            configuration,
            database: format!("erpx_dev_rust_{token}"),
            lease: match slot {
                Some(slot) => format!("erpx-rust-test:{token}:{slot}"),
                None => format!("erpx-rust-test:{token}"),
            },
            token: token.to_owned(),
            slot: slot.map(str::to_owned),
        })
    }
    pub fn database_name(&self) -> &str {
        &self.database
    }
    pub fn lease_token(&self) -> &str {
        &self.token
    }
    pub fn lease_slot(&self) -> Option<&str> {
        self.slot.as_deref()
    }
    pub async fn connect(&self, limits: PoolLimits) -> Result<DatabasePool, PersistenceError> {
        self.connect_named(limits, "erpx-leased-development-worker")
            .await
    }
    /// A generated process identity permits cancellation of only this worker's
    /// queries at shutdown; it changes neither endpoint nor lease authority.
    pub async fn connect_named(
        &self,
        limits: PoolLimits,
        application: &str,
    ) -> Result<DatabasePool, PersistenceError> {
        if application.is_empty()
            || application.len() > 63
            || !application
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'/'))
        {
            return Err(PersistenceError::new("DEVELOPMENT_WORKER_IDENTITY_INVALID"));
        }
        if limits.max_connections > 3 {
            return Err(PersistenceError::new("DEVELOPMENT_WORKER_POOL_LIMIT"));
        }
        let mut configuration = self.configuration.clone();
        configuration.options = configuration.options.application_name(application);
        let pool = connect_pool(&configuration, limits).await?;
        let result=async{
            let row=sqlx::query("SELECT current_database() database,current_user::text role,session_user::text session_role,pg_get_userbyid(d.datdba)::text owner,shobj_description(d.oid,'pg_database') lease,r.rolsuper,r.rolcreaterole FROM pg_database d JOIN pg_roles r ON r.rolname=current_user WHERE d.datname=current_database()").fetch_one(pool.raw()).await?;
            if row.try_get::<String,_>("database")?!=self.database||row.try_get::<String,_>("role")?!="erpx_test_admin"||row.try_get::<String,_>("session_role")?!="erpx_test_admin"||row.try_get::<String,_>("owner")?!="erpx_test_admin"||row.try_get::<Option<String>,_>("lease")?.as_deref()!=Some(self.lease.as_str())||row.try_get::<bool,_>("rolsuper")?||row.try_get::<bool,_>("rolcreaterole")?{
                return Err(PersistenceError::new("DEVELOPMENT_DATABASE_LEASE_NOT_CURRENT"));
            }Ok(())
        }.await;
        if let Err(error) = result {
            pool.close().await;
            return Err(error);
        }
        Ok(pool)
    }
}

#[test]
fn leased_development_ports_require_exact_loopback_identity() {
    let token = "0123456789abcdef0123456789abcdef";
    let parse = |host: &str, port: u16, database: &str| {
        let url = format!("postgres://erpx_test_admin:fixture@{host}:{port}/{database}");
        LeasedDevelopmentDatabase::parse(&url, token).is_ok()
    };
    let name = format!("erpx_dev_rust_{token}");
    for port in [5432, 49152] {
        assert!(parse("127.0.0.1", port, &name));
        assert!(!parse("192.0.2.1", port, &name));
        assert!(!parse("127.0.0.1", port, "erpx_dev_control"));
    }
    assert!(!parse("127.0.0.1", 49153, &name));
    let leased = LeasedDevelopmentDatabase::parse(
        &format!("postgres://erpx_test_admin:fixture@127.0.0.1:5432/{name}"),
        token,
    )
    .unwrap();
    assert_eq!(leased.database_name(), name);
    assert_eq!(leased.lease_token(), token);
    assert!(
        LeasedDevelopmentDatabase::parse(
            &format!("postgres://erpx_test_admin:fixture@127.0.0.1:5432/{name}"),
            "bbbb0000000000000000000000000000",
        )
        .is_err()
    );
}

#[test]
fn scoped_lease_requires_exact_slot_comment_and_hides_metadata() {
    let token = "0123456789abcdef0123456789abcdef";
    let url = format!("postgres://erpx_test_admin:fixture@127.0.0.1:5432/erpx_dev_rust_{token}");
    let unscoped = LeasedDevelopmentDatabase::parse(&url, token).unwrap();
    assert_eq!(unscoped.lease.as_str(), format!("erpx-rust-test:{token}"));
    assert_eq!(unscoped.lease_slot(), None);
    let scoped = LeasedDevelopmentDatabase::parse_scoped(&url, token, "h001_db").unwrap();
    assert_eq!(
        scoped.lease.as_str(),
        format!("erpx-rust-test:{token}:h001_db")
    );
    assert_eq!(scoped.lease_slot(), Some("h001_db"));
    let swapped = LeasedDevelopmentDatabase::parse_scoped(&url, token, "h002_db").unwrap();
    assert_ne!(scoped.lease, swapped.lease);
    assert_ne!(
        scoped.lease.as_str(),
        format!("erpx-rust-test:{token}:h002_db")
    );
    let shown = format!("{scoped:?}");
    assert_eq!(shown, "LeasedDevelopmentDatabase([REDACTED])");
    assert!(!shown.contains(token));
    assert!(!shown.contains("h001_db"));
    assert!(
        LeasedDevelopmentDatabase::parse_scoped(
            &url,
            "bbbb0000000000000000000000000000",
            "h001_db"
        )
        .is_err()
    );
    for slot in [
        "",
        "H001_db",
        "h001-db",
        "h001:db",
        "h001/db",
        " h001_db",
        "h001_db ",
        "h001_db_",
        "_h001_db",
        "1h001_db",
    ] {
        assert!(
            LeasedDevelopmentDatabase::parse_scoped(&url, token, slot).is_err(),
            "{slot:?}"
        );
    }
    assert!(LeasedDevelopmentDatabase::parse_scoped(&url, token, &"a".repeat(33)).is_err());
    assert!(LeasedDevelopmentDatabase::parse_scoped(&url, token, "control_read_db").is_ok());
}
