//! Identity-owned configured binding and current Control source adapter. Static configuration is not a live binding
//! proof, a session, an actor or permission to enter a Holding.
use crate::domain::account_auth::{AccountPolicy, RequestAudience};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use sqlx::{Connection, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
type Error = PgTransactionError<BusinessError>;
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfiguredAccountHolding {
    pub holding_id: HoldingId,
    pub slug: String,
    pub write_binding: String,
    pub read_binding: String,
    pub files_binding: String,
}
#[derive(Clone)]
pub struct ConfiguredHoldingRegistry {
    entries: BTreeMap<String, ConfiguredAccountHolding>,
}
impl ConfiguredHoldingRegistry {
    pub fn new(
        policy: &AccountPolicy,
        configured: Vec<ConfiguredAccountHolding>,
    ) -> Result<Self, BusinessError> {
        policy.validate()?;
        if configured.len() != policy.holdings.len() || configured.len() > 64 {
            return Err(invalid());
        }
        let mut ids = BTreeMap::new();
        let mut slugs = BTreeSet::new();
        let mut bindings = BTreeSet::new();
        for entry in configured {
            if entry.slug.is_empty()
                || entry.slug.chars().count() > 64
                || !entry
                    .slug
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                || !slugs.insert(entry.slug.clone())
                || ids.contains_key(&entry.holding_id)
            {
                return Err(invalid());
            }
            for key in [
                &entry.write_binding,
                &entry.read_binding,
                &entry.files_binding,
            ] {
                if key.is_empty()
                    || key.chars().count() > 128
                    || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                    || !bindings.insert(key.clone())
                {
                    return Err(invalid());
                }
            }
            ids.insert(entry.holding_id.clone(), entry);
        }
        let mut entries = BTreeMap::new();
        for target in &policy.holdings {
            let parts = target.audience.splitn(4, ':').collect::<Vec<_>>();
            let id = HoldingId::new(parts[2]).map_err(|_| invalid())?;
            let entry = ids.remove(&id).ok_or_else(invalid)?;
            if entries.insert(target.audience.clone(), entry).is_some() {
                return Err(invalid());
            }
        }
        if !ids.is_empty() {
            return Err(invalid());
        }
        // Product hosts share the exact configured Holding entry; they never
        // mint a second binding or relax the startup coverage check.
        for target in &policy.products {
            let entry = entries
                .values()
                .find(|entry| entry.holding_id == target.holding_id)
                .cloned()
                .ok_or_else(invalid)?;
            if entries.insert(target.audience.clone(), entry).is_some() {
                return Err(invalid());
            }
        }
        Ok(Self { entries })
    }
    pub fn audience_for_holding(
        &self,
        holding: &HoldingId,
    ) -> Result<RequestAudience, BusinessError> {
        // Product audiences share the exact Holding entry, so BTreeMap order
        // alone can return a product key (for example "admin") instead of
        // the Holding audience a Holding host/session presents. Prefer the
        // Holding audience; the product fallback keeps the lookup total.
        let found = self
            .entries
            .iter()
            .find(|(audience, entry)| {
                &entry.holding_id == holding && is_holding_audience(audience, holding)
            })
            .or_else(|| {
                self.entries
                    .iter()
                    .find(|(_, entry)| &entry.holding_id == holding)
            });
        found
            .map(|(audience, _)| RequestAudience::Holding {
                audience: audience.clone(),
            })
            .ok_or_else(unavailable)
    }
    pub fn configured(&self) -> impl Iterator<Item = &ConfiguredAccountHolding> {
        // Product audiences share the exact Holding entry; yield each
        // configured Holding once, never once per audience.
        let mut seen = BTreeSet::new();
        self.entries
            .values()
            .filter(move |entry| seen.insert(entry.holding_id.clone()))
            .collect::<Vec<_>>()
            .into_iter()
    }
    pub fn expected_for_audience(
        &self,
        audience: &RequestAudience,
    ) -> Result<&ConfiguredAccountHolding, BusinessError> {
        let RequestAudience::Holding { audience } = audience else {
            return Err(unavailable());
        };
        self.entries.get(audience).ok_or_else(unavailable)
    }
    /// Acquire the complete session-first utility bundle before calling this.
    /// The returned source is retained on this SAME Control transaction only.
    pub async fn read_current(
        &self,
        c: &mut PgConnection,
        audience: &RequestAudience,
    ) -> Result<CurrentHoldingBinding, Error> {
        require_transaction(c).await?;
        let expected = self.expected_for_audience(audience)?.clone();
        let actual = read(c, &expected.holding_id)
            .await?
            .ok_or_else(unavailable)?;
        if actual != expected {
            return Err(unavailable().into());
        }
        Ok(CurrentHoldingBinding {
            expected,
            transaction: transaction(c).await?,
        })
    }
    /// Startup only: exact configured coverage, not a request-lifetime authority.
    /// Caller starts its own short Control unit and locks sources BEFORE reads.
    pub async fn verify_startup(&self, c: &mut PgConnection) -> Result<(), Error> {
        require_transaction(c).await?;
        let rows=sqlx::query("SELECT CASE WHEN octet_length(holding_id)<=200 THEN holding_id END id FROM holding_bindings WHERE status='active' ORDER BY holding_id LIMIT 65 FOR SHARE")
   .fetch_all(&mut*c).await?;
        let mut observed = BTreeSet::new();
        for row in rows {
            let id: String = row
                .try_get::<Option<String>, _>("id")?
                .ok_or_else(unavailable)?;
            observed.insert(HoldingId::new(id).map_err(|_| unavailable())?);
        }
        let expected = self
            .entries
            .values()
            .map(|v| v.holding_id.clone())
            .collect::<BTreeSet<_>>();
        if observed != expected {
            return Err(unavailable().into());
        }
        for audience in self.entries.keys() {
            self.read_current(
                c,
                &RequestAudience::Holding {
                    audience: audience.clone(),
                },
            )
            .await?;
        }
        Ok(())
    }
}
#[derive(Eq, PartialEq)]
struct Transaction {
    database: String,
    backend: i32,
    xid: String,
    postmaster: String,
}
/// No public constructor, Clone, Serialize or Deserialize. No actor is minted.
pub struct CurrentHoldingBinding {
    expected: ConfiguredAccountHolding,
    transaction: Transaction,
}
impl CurrentHoldingBinding {
    /// Structural display metadata only; the opaque binding grants no access.
    pub async fn display_name(&self, c: &mut PgConnection) -> Result<String, Error> {
        self.require_current(c).await?;
        let name:Option<String>=sqlx::query_scalar("SELECT CASE WHEN octet_length(display_name)<=8192 THEN display_name END FROM holding_bindings WHERE holding_id=$1").bind(self.holding_id().as_str()).fetch_one(c).await?;
        name.ok_or_else(|| unavailable().into())
    }
    pub fn holding_id(&self) -> &HoldingId {
        &self.expected.holding_id
    }
    pub fn write_binding(&self) -> &str {
        &self.expected.write_binding
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        require_transaction(c).await?;
        if transaction(c).await? != self.transaction
            || read(c, &self.expected.holding_id).await?.as_ref() != Some(&self.expected)
        {
            return Err(changed());
        }
        Ok(())
    }
}
/// Utility only. Session-bearing callers acquire session/device source fences
/// first, then this lock, BEFORE ANY data SELECT fixes a Control snapshot.
/// Queue-only callers have no Account credential/Argon work in this lease.
pub async fn lock_holding_binding_sources(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("ACCOUNT_CONTROL_TRANSACTION_REQUIRED").into());
    }
    sqlx::query("LOCK TABLE holding_bindings IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}
async fn require_transaction(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("ACCOUNT_CONTROL_TRANSACTION_REQUIRED").into());
    }
    let level: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(c)
        .await?;
    if !matches!(level.as_str(), "read committed" | "serializable") {
        return Err(PersistenceError::new("ACCOUNT_CONTROL_ISOLATION_REQUIRED").into());
    }
    Ok(())
}
async fn read(
    c: &mut PgConnection,
    id: &HoldingId,
) -> Result<Option<ConfiguredAccountHolding>, Error> {
    // Do not put active/expected-binding predicates in WHERE. A known row updated
    // after an older SERIALIZABLE snapshot must reach its FOR SHARE tuple fence
    // and raise40001; it must not silently return the old active version.
    let row=sqlx::query("SELECT status,CASE WHEN octet_length(slug)<=64 THEN slug END slug,CASE WHEN octet_length(write_binding)<=128 THEN write_binding END write_binding,CASE WHEN octet_length(read_binding)<=128 THEN read_binding END read_binding,CASE WHEN octet_length(files_binding)<=128 THEN files_binding END files_binding FROM holding_bindings WHERE holding_id=$1 FOR SHARE")
  .bind(id.as_str()).fetch_optional(c).await?;
    let Some(row) = row else { return Ok(None) };
    if row.try_get::<&str, _>("status")? != "active" {
        return Ok(None);
    }
    let get = |name| {
        row.try_get::<Option<String>, _>(name)
            .map_err(Error::from)?
            .ok_or_else(|| PgTransactionError::Business(unavailable()))
    };
    Ok(Some(ConfiguredAccountHolding {
        holding_id: id.clone(),
        slug: get("slug")?,
        write_binding: get("write_binding")?,
        read_binding: get("read_binding")?,
        files_binding: get("files_binding")?,
    }))
}
async fn transaction(c: &mut PgConnection) -> Result<Transaction, Error> {
    let r=sqlx::query("SELECT current_database() d,pg_backend_pid() p,pg_current_xact_id()::text x,pg_postmaster_start_time()::text s").fetch_one(c).await?;
    Ok(Transaction {
        database: r.try_get("d")?,
        backend: r.try_get("p")?,
        xid: r.try_get("x")?,
        postmaster: r.try_get("s")?,
    })
}
fn is_holding_audience(audience: &str, holding: &HoldingId) -> bool {
    // Holding audiences are `holding:{environment}:{holding_id}:{host}` per
    // AccountPolicy::validate; product audiences carry no colon separator.
    let mut parts = audience.splitn(4, ':');
    parts.next() == Some("holding")
        && parts.next().is_some()
        && parts.next() == Some(holding.as_str())
        && parts.next().is_some()
}
fn invalid() -> BusinessError {
    BusinessError::invalid(
        "INVALID_ACCOUNT_HOLDING_REGISTRY",
        "Configure exact distinct Holding identities, slugs and binding keys.",
    )
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "HOLDING_BINDING_UNAVAILABLE",
        "Not found.",
    )
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "HOLDING_BINDING_CHANGED",
        "The current Holding binding changed.",
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::account_auth::{HoldingOrigin, ProductOrigin};

    fn holding(id: &str, slug: &str, suffix: &str) -> ConfiguredAccountHolding {
        ConfiguredAccountHolding {
            holding_id: HoldingId::new(id).unwrap(),
            slug: slug.into(),
            write_binding: format!("HOLDING_{suffix}_DB"),
            read_binding: format!("HOLDING_{suffix}_READ_DB"),
            files_binding: format!("HOLDING_{suffix}_FILES"),
        }
    }
    fn policy(products: Vec<ProductOrigin>) -> AccountPolicy {
        AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![
                HoldingOrigin {
                    origin: "https://acme.example.test".into(),
                    host: "acme.example.test".into(),
                    audience: "holding:development:h001:acme.example.test".into(),
                },
                HoldingOrigin {
                    origin: "https://northstar.example.test".into(),
                    host: "northstar.example.test".into(),
                    audience: "holding:development:h002:northstar.example.test".into(),
                },
            ],
            products,
        }
    }
    fn admin_product(holding_id: &str) -> ProductOrigin {
        ProductOrigin {
            origin: "https://admin.example.test".into(),
            host: "admin.example.test".into(),
            audience: "admin".into(),
            holding_id: HoldingId::new(holding_id).unwrap(),
        }
    }
    fn registry(products: Vec<ProductOrigin>) -> ConfiguredHoldingRegistry {
        ConfiguredHoldingRegistry::new(
            &policy(products),
            vec![
                holding("h001", "acme", "H001"),
                holding("h002", "northstar", "H002"),
            ],
        )
        .unwrap()
    }

    #[test]
    fn account_holding_audience_prefers_holding_audience_over_product_key() {
        // "admin" sorts before every "holding:..." audience in the map.
        let registry = registry(vec![admin_product("h001")]);
        assert_eq!(
            registry
                .audience_for_holding(&HoldingId::new("h001").unwrap())
                .unwrap(),
            RequestAudience::Holding {
                audience: "holding:development:h001:acme.example.test".into(),
            }
        );
        assert_eq!(
            registry
                .audience_for_holding(&HoldingId::new("h999").unwrap())
                .unwrap_err()
                .code,
            "HOLDING_BINDING_UNAVAILABLE"
        );
    }

    #[test]
    fn account_holding_configured_yields_each_holding_once_despite_products() {
        let registry = registry(vec![admin_product("h001")]);
        let slugs: Vec<&str> = registry
            .configured()
            .map(|entry| entry.slug.as_str())
            .collect();
        assert_eq!(slugs, ["acme", "northstar"]);
        // The product audience still resolves to the exact shared entry.
        let shared = registry
            .expected_for_audience(&RequestAudience::Holding {
                audience: "admin".into(),
            })
            .unwrap();
        assert_eq!(shared.holding_id.as_str(), "h001");
        assert_eq!(shared.write_binding, "HOLDING_H001_DB");
        assert_eq!(
            registry
                .expected_for_audience(&RequestAudience::Account)
                .unwrap_err()
                .code,
            "HOLDING_BINDING_UNAVAILABLE"
        );
    }

    #[test]
    fn account_holding_registry_rejects_inexact_configuration() {
        let configured = || {
            vec![
                holding("h001", "acme", "H001"),
                holding("h002", "northstar", "H002"),
            ]
        };
        let cases: Vec<Vec<ConfiguredAccountHolding>> = vec![
            // Count mismatch against the policy holdings.
            vec![holding("h001", "acme", "H001")],
            // Duplicate slug.
            vec![
                holding("h001", "acme", "H001"),
                holding("h002", "acme", "H002"),
            ],
            // Slug outside the exact lowercase shape.
            vec![
                holding("h001", "acme_x", "H001"),
                holding("h002", "northstar", "H002"),
            ],
            // Binding key reused across kinds and holdings.
            {
                let mut entries = configured();
                entries[1].read_binding = entries[0].write_binding.clone();
                entries
            },
            // Holding identity absent from the policy audiences.
            vec![
                holding("h001", "acme", "H001"),
                holding("h999", "northstar", "H002"),
            ],
        ];
        for entries in cases {
            assert_eq!(
                ConfiguredHoldingRegistry::new(&policy(vec![]), entries)
                    .map(|_| ())
                    .unwrap_err()
                    .code,
                "INVALID_ACCOUNT_HOLDING_REGISTRY"
            );
        }
        // A product bound to an unconfigured Holding is also inexact.
        assert_eq!(
            ConfiguredHoldingRegistry::new(&policy(vec![admin_product("h999")]), configured())
                .map(|_| ())
                .unwrap_err()
                .code,
            "INVALID_ACCOUNT_HOLDING_REGISTRY"
        );
    }
}
