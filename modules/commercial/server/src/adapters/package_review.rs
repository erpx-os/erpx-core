//! Existing package-lifecycle review wire and HMAC domain. A signed review is
//! never operator authority: the consuming unit must retain current IAM/MFA,
//! Company, catalogue, grant and settlement sources before writing.
use crate::{
    application::grant_batches::{GrantBatch, normalize_grant_batch},
    domain::{collation::package_id_collator, packages::CommercialCatalogue},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use ring::hmac;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const DOMAIN: &str = "erpx-development-commercial-lifecycle-review-v1";
const LIFETIME: i64 = 300_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageReviewActor {
    pub user_id: String,
    pub session_id: String,
    pub assignment_id: String,
    pub role: String,
    pub role_revision: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageReviewClaims {
    pub version: i64,
    pub holding_id: String,
    pub company_id: String,
    pub actor: PackageReviewActor,
    pub request_hash: String,
    pub authority_revision: String,
    pub catalogue_hash: String,
    pub issued_at: i64,
    pub expires_at: i64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
pub struct PackageReview {
    pub token: String,
    pub expires_at: i64,
}
pub struct PackageLifecycleReviewSigner {
    key: hmac::Key,
    domain: &'static str,
}

const LEGACY_DOMAIN: &str = "erpx-development-commercial-review-v1";
fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PACKAGE_REVIEW_INVALID",
        "Preview these Company packages again.",
    )
}
fn digest(value: &[u8]) -> String {
    hex::encode(Sha256::digest(value))
}
fn is_hash(value: &str) -> bool {
    value.chars().count() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn safe(value: i64) -> bool {
    (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&value)
}
fn json<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>, BusinessError> {
    serde_json::to_vec(value).map_err(|_| invalid())
}
fn request_hash(
    catalogue: &CommercialCatalogue,
    input: &GrantBatch,
) -> Result<String, BusinessError> {
    let mut normalized = normalize_grant_batch(catalogue, input)?;
    // Review ordering is package-id only. Application execution additionally
    // sorts bases before addons; those are deliberately different contracts.
    let collator = package_id_collator()?;
    normalized
        .changes
        .sort_by(|a, b| collator.compare(&a.grant.package_id, &b.grant.package_id));
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Request<'a> {
        company_id: &'a str,
        expected_revision: &'a str,
        idempotency_key: &'a str,
        changes: &'a [crate::application::grant_batches::BatchChange],
    }
    Ok(digest(&json(&Request {
        company_id: &input.company_id,
        expected_revision: &input.expected_revision,
        idempotency_key: &input.idempotency_key,
        changes: &normalized.changes,
    })?))
}

/// Public request-hash accessor for composition re-derivation checks: the
/// exact digest the signer binds into review claims.
pub fn package_review_request_hash(
    catalogue: &CommercialCatalogue,
    input: &GrantBatch,
) -> Result<String, BusinessError> {
    request_hash(catalogue, input)
}
impl PackageLifecycleReviewSigner {
    pub fn new(secret: &str) -> Result<Self, BusinessError> {
        Self::with_domain(secret, DOMAIN)
    }
    /// Legacy-migration purpose signer (TS `packageReviewSigner` default
    /// purpose): same claims schema and HMAC construction under the legacy
    /// domain string, so tokens are interoperable with the TS signer.
    pub fn new_legacy_migration(secret: &str) -> Result<Self, BusinessError> {
        Self::with_domain(secret, LEGACY_DOMAIN)
    }
    /// Same signing key under the legacy-migration domain, for composition
    /// backends that already hold a lifecycle signer from configuration.
    pub fn legacy_migration(&self) -> Result<Self, BusinessError> {
        Ok(Self {
            key: self.key.clone(),
            domain: LEGACY_DOMAIN,
        })
    }
    fn with_domain(secret: &str, domain: &'static str) -> Result<Self, BusinessError> {
        if secret.chars().map(char::len_utf16).sum::<usize>() < 32 {
            return Err(BusinessError::invalid(
                "PACKAGE_REVIEW_SECRET_REQUIRED",
                "Configure the package review signing key.",
            ));
        }
        Ok(Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
            domain,
        })
    }
    fn invalid(&self) -> BusinessError {
        if self.domain == LEGACY_DOMAIN {
            BusinessError::new(
                FailureKind::Conflict,
                "PACKAGE_REVIEW_INVALID",
                "Preview this Company migration again.",
            )
        } else {
            invalid()
        }
    }
    pub fn issue(
        &self,
        catalogue: &CommercialCatalogue,
        actor: PackageReviewActor,
        holding: &str,
        input: &GrantBatch,
        authority_revision: &str,
        now: i64,
    ) -> Result<PackageReview, BusinessError> {
        let expires_at = now
            .checked_add(LIFETIME)
            .filter(|n| safe(*n))
            .ok_or_else(invalid)?;
        if holding.is_empty()
            || actor.role_revision < 1
            || !safe(actor.role_revision)
            || !is_hash(authority_revision)
            || !safe(now)
        {
            return Err(invalid());
        }
        let claims = PackageReviewClaims {
            version: 1,
            holding_id: holding.into(),
            company_id: input.company_id.clone(),
            actor,
            request_hash: request_hash(catalogue, input)?,
            authority_revision: authority_revision.into(),
            catalogue_hash: digest(&json(catalogue.definitions())?),
            issued_at: now,
            expires_at,
        };
        let body = URL_SAFE_NO_PAD.encode(json(&claims)?);
        let signature = hmac::sign(&self.key, format!("{}:{body}", self.domain).as_bytes());
        Ok(PackageReview {
            token: format!("{body}.{}", URL_SAFE_NO_PAD.encode(signature.as_ref())),
            expires_at,
        })
    }
    pub fn read(
        &self,
        token: &str,
        catalogue: &CommercialCatalogue,
        actor: &PackageReviewActor,
        holding: &str,
        input: &GrantBatch,
        now: i64,
    ) -> Result<PackageReviewClaims, BusinessError> {
        if token.chars().count() > 8192 || !safe(now) {
            return Err(self.invalid());
        }
        let (body, mac) = token.split_once('.').ok_or_else(|| self.invalid())?;
        let alphabet = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        };
        if !alphabet(body) || mac.chars().count() != 43 || !alphabet(mac) {
            return Err(self.invalid());
        }
        let signature = URL_SAFE_NO_PAD.decode(mac).map_err(|_| self.invalid())?;
        hmac::verify(
            &self.key,
            format!("{}:{body}", self.domain).as_bytes(),
            &signature,
        )
        .map_err(|_| self.invalid())?;
        let claims: PackageReviewClaims =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(body).map_err(|_| self.invalid())?)
                .map_err(|_| self.invalid())?;
        if claims.version != 1
            || claims.actor != *actor
            || claims.actor.role_revision < 1
            || !safe(claims.actor.role_revision)
            || claims.holding_id != holding
            || holding.is_empty()
            || claims.company_id != input.company_id
            || !is_hash(&claims.authority_revision)
            || claims.request_hash != request_hash(catalogue, input).map_err(|_| self.invalid())?
            || claims.catalogue_hash != digest(&json(catalogue.definitions())?)
            || !safe(claims.issued_at)
            || !safe(claims.expires_at)
            || claims.issued_at > now
            || claims.issued_at.checked_add(LIFETIME) != Some(claims.expires_at)
        {
            return Err(self.invalid());
        }
        // Current authority is mandatory even for receipt recovery. Expiry is
        // checked only inside the new-write callback, as in the original path.
        Ok(claims)
    }
    pub fn assert_fresh(
        &self,
        claims: &PackageReviewClaims,
        now: i64,
    ) -> Result<(), BusinessError> {
        if !safe(now) || claims.expires_at <= now {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "PACKAGE_REVIEW_EXPIRED",
                "This preview expired. Preview the current Company again.",
            ));
        }
        Ok(())
    }
    pub fn review_hash(&self, token: &str) -> String {
        digest(token.as_bytes())
    }
}

/// The Commercial-owned review evidence writer used by the existing batch
/// command. Outer composition still owns current operator/MFA authority and
/// the final deferred Finance/source checks in the same Holding unit.
pub struct PgPackageLifecycleReview<'a, C> {
    signer: &'a PackageLifecycleReviewSigner,
    clock: &'a C,
    input: &'a GrantBatch,
    normalized: crate::application::grant_batches::NormalizedGrantBatch,
    claims: PackageReviewClaims,
    review_hash: String,
    unit: Option<(String, i32, String, String)>,
}
impl<'a, C: erpx_platform_shared_server::public::Clock + Sync> PgPackageLifecycleReview<'a, C> {
    pub fn new(
        signer: &'a PackageLifecycleReviewSigner,
        clock: &'a C,
        catalogue: &CommercialCatalogue,
        actor: &PackageReviewActor,
        holding: &str,
        input: &'a GrantBatch,
        token: &str,
    ) -> Result<Self, BusinessError> {
        let claims = signer.read(token, catalogue, actor, holding, input, clock.now().get())?;
        Ok(Self {
            signer,
            clock,
            input,
            normalized: normalize_grant_batch(catalogue, input)?,
            claims,
            review_hash: signer.review_hash(token),
            unit: None,
        })
    }
    fn comparison(
        &self,
        preview: &crate::application::grant_batches::GrantBatchPreview,
    ) -> Result<(), BusinessError> {
        if preview.company_id != self.normalized.company_id
            || preview.expected_revision != self.normalized.expected_revision
            || preview.changes != self.normalized.changes
            || preview.after
                != crate::application::grant_batches::prospective_package_grants(
                    &preview.before,
                    &self.normalized,
                )?
            || crate::application::grant_batches::package_grant_revision(
                &preview.company_id,
                &preview.before,
            )? != self.claims.authority_revision
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "PACKAGE_REVIEW_CHANGED",
                "Company packages changed. Preview them again.",
            ));
        }
        self.signer
            .assert_fresh(&self.claims, self.clock.now().get())
    }
}
impl<C: erpx_platform_shared_server::public::Clock + Sync>
    super::postgres_grant_commands::PgPackageBatchReview for PgPackageLifecycleReview<'_, C>
{
    async fn prepare_sources(
        &mut self,
        c: &mut sqlx::PgConnection,
        input: &crate::application::grant_commands::GrantChange,
    ) -> Result<(), erpx_platform_runtime_server::public::postgres::PgTransactionError<BusinessError>>
    {
        use sqlx::Connection;
        if !c.is_in_transaction()
            || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(c)
                .await?
                != "serializable"
            || !self.normalized.changes.iter().any(|change| {
                change.expected_version == input.expected_version && change.grant == input.grant
            })
        {
            return Err(invalid().into());
        }
        Ok(())
    }
    async fn verify(
        &mut self,
        c: &mut sqlx::PgConnection,
        preview: &crate::application::grant_batches::GrantBatchPreview,
    ) -> Result<(), erpx_platform_runtime_server::public::postgres::PgTransactionError<BusinessError>>
    {
        self.comparison(preview)?;
        if self.unit.is_some() {
            return Err(invalid().into());
        }
        self.unit=Some(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(&mut *c).await?);
        let actor = &self.claims.actor;
        let comparison = serde_json::json!({"source":{"kind":"package-lifecycle","revision":self.claims.authority_revision},"before":preview.before,"after":preview.after});
        sqlx::query("INSERT INTO company_package_review_evidence(change_set_id,company_id,actor_id,assignment_id,role_id,role_revision,authority_revision,catalogue_hash,review_hash,reviewed_at,applied_at,comparison_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)")
            .bind(&self.input.idempotency_key).bind(&preview.company_id).bind(&actor.user_id).bind(&actor.assignment_id).bind(&actor.role).bind(actor.role_revision).bind(&self.claims.authority_revision).bind(&self.claims.catalogue_hash).bind(&self.review_hash).bind(self.claims.issued_at).bind(self.clock.now().get()).bind(comparison).execute(c).await?;
        Ok(())
    }
    async fn retain(
        &mut self,
        c: &mut sqlx::PgConnection,
        preview: &crate::application::grant_batches::GrantBatchPreview,
    ) -> Result<(), erpx_platform_runtime_server::public::postgres::PgTransactionError<BusinessError>>
    {
        let unit:(String,i32,String,String)=sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?;
        if self.unit.as_ref() != Some(&unit) {
            return Err(invalid().into());
        }
        self.comparison(preview)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::package_catalogue::current_package_catalogue;
    use crate::application::grant_batches::BatchChange;

    /// TS oracle: packageCatalogueSnapshot hash over the TS catalogue must
    /// equal the Rust definitions digest for the checked-in catalogue.
    #[test]
    fn catalogue_hash_matches_typescript_snapshot() {
        let catalogue = current_package_catalogue().expect("catalogue");
        assert_eq!(
            digest(&json(catalogue.definitions()).unwrap()),
            "2033ac93b28021d52a6dd1dea5ddbfb3f9a895645ace500a194ec113439865f7"
        );
    }

    /// TS-issued legacy token verifies under the Rust legacy signer, and
    /// Rust issue() reproduces the TS token byte-for-byte (same secret,
    /// actor, request and instant from the bun oracle harness).
    #[test]
    fn legacy_signer_interoperates_with_typescript_tokens() {
        let catalogue = current_package_catalogue().expect("catalogue");
        let signer = PackageLifecycleReviewSigner::new_legacy_migration(
            "g5-legacy-test-secret-0123456789abcdef",
        )
        .unwrap();
        let actor = PackageReviewActor {
            user_id: "user-1".into(),
            session_id: "sess-1".into(),
            assignment_id: "asg-9".into(),
            role: "platform-commercial".into(),
            role_revision: 4,
        };
        let grant = crate::domain::packages::CompanyPackageGrant {
            company_id: "company-1".into(),
            package_id: "sales".into(),
            package_version: 1,
            state: "active".into(),
            starts_at: 1735689500000,
            ends_at: None,
            version: 1,
            reason: "seed".into(),
            evidence: "seed-ev".into(),
        };
        let _ = grant;
        let batch = GrantBatch {
            company_id: "company-1".into(),
            expected_revision: "b".repeat(64),
            idempotency_key: "idem-1234567890ab".into(),
            changes: vec![BatchChange {
                expected_version: 0,
                grant: crate::domain::packages::CompanyPackageGrant {
                    company_id: "company-1".into(),
                    package_id: "sales".into(),
                    package_version: 1,
                    state: "active".into(),
                    starts_at: 1735689600000 - 10000,
                    ends_at: None,
                    version: 1,
                    reason: "seed".into(),
                    evidence: "seed-ev".into(),
                },
            }],
        };
        let claims = signer.read("eyJ2ZXJzaW9uIjoxLCJob2xkaW5nSWQiOiJoMDAzIiwiY29tcGFueUlkIjoiY29tcGFueS0xIiwiYWN0b3IiOnsidXNlcklkIjoidXNlci0xIiwic2Vzc2lvbklkIjoic2Vzcy0xIiwiYXNzaWdubWVudElkIjoiYXNnLTkiLCJyb2xlIjoicGxhdGZvcm0tY29tbWVyY2lhbCIsInJvbGVSZXZpc2lvbiI6NH0sInJlcXVlc3RIYXNoIjoiZWE4MzhjY2JlMjE4NjkwNzA5NDc4NTg2NWNlNTc5NmJhYzk4MzBhYzE1N2U1ZDk5MTYyY2ZjMjlkN2I1NDRjYyIsImF1dGhvcml0eVJldmlzaW9uIjoiYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYSIsImNhdGFsb2d1ZUhhc2giOiIyMDMzYWM5M2IyODAyMWQ1MmE2ZGQxZGVhNWRkYmZiM2Y5YTg5NTY0NWFjZTUwMGExOTRlYzExMzQzOTg2NWY3IiwiaXNzdWVkQXQiOjE3MzU2ODk2MDAwMDAsImV4cGlyZXNBdCI6MTczNTY4OTkwMDAwMH0.gBwutnRDR7tKqt21sRwtYV_BIuoMS5vXTyfqFomXEPE", &catalogue, &actor, "h003", &batch, 1735689600000).expect("ts token verifies");
        assert_eq!(
            claims.request_hash,
            "ea838ccbe2186907094785865ce5796bac9830ac157e5d99162cfc29d7b544cc"
        );
        assert_eq!(claims.authority_revision, "a".repeat(64));
        let issued = signer
            .issue(
                &catalogue,
                actor.clone(),
                "h003",
                &batch,
                &"a".repeat(64),
                1735689600000,
            )
            .expect("issue");
        assert_eq!(
            issued.token,
            "eyJ2ZXJzaW9uIjoxLCJob2xkaW5nSWQiOiJoMDAzIiwiY29tcGFueUlkIjoiY29tcGFueS0xIiwiYWN0b3IiOnsidXNlcklkIjoidXNlci0xIiwic2Vzc2lvbklkIjoic2Vzcy0xIiwiYXNzaWdubWVudElkIjoiYXNnLTkiLCJyb2xlIjoicGxhdGZvcm0tY29tbWVyY2lhbCIsInJvbGVSZXZpc2lvbiI6NH0sInJlcXVlc3RIYXNoIjoiZWE4MzhjY2JlMjE4NjkwNzA5NDc4NTg2NWNlNTc5NmJhYzk4MzBhYzE1N2U1ZDk5MTYyY2ZjMjlkN2I1NDRjYyIsImF1dGhvcml0eVJldmlzaW9uIjoiYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYSIsImNhdGFsb2d1ZUhhc2giOiIyMDMzYWM5M2IyODAyMWQ1MmE2ZGQxZGVhNWRkYmZiM2Y5YTg5NTY0NWFjZTUwMGExOTRlYzExMzQzOTg2NWY3IiwiaXNzdWVkQXQiOjE3MzU2ODk2MDAwMDAsImV4cGlyZXNBdCI6MTczNTY4OTkwMDAwMH0.gBwutnRDR7tKqt21sRwtYV_BIuoMS5vXTyfqFomXEPE"
        );
        assert_eq!(issued.expires_at, 1735689900000);
        // Lifecycle signer must reject the legacy-domain token, and vice versa.
        let lifecycle =
            PackageLifecycleReviewSigner::new("g5-legacy-test-secret-0123456789abcdef").unwrap();
        assert!(lifecycle.read("eyJ2ZXJzaW9uIjoxLCJob2xkaW5nSWQiOiJoMDAzIiwiY29tcGFueUlkIjoiY29tcGFueS0xIiwiYWN0b3IiOnsidXNlcklkIjoidXNlci0xIiwic2Vzc2lvbklkIjoic2Vzcy0xIiwiYXNzaWdubWVudElkIjoiYXNnLTkiLCJyb2xlIjoicGxhdGZvcm0tY29tbWVyY2lhbCIsInJvbGVSZXZpc2lvbiI6NH0sInJlcXVlc3RIYXNoIjoiZWE4MzhjY2JlMjE4NjkwNzA5NDc4NTg2NWNlNTc5NmJhYzk4MzBhYzE1N2U1ZDk5MTYyY2ZjMjlkN2I1NDRjYyIsImF1dGhvcml0eVJldmlzaW9uIjoiYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYSIsImNhdGFsb2d1ZUhhc2giOiIyMDMzYWM5M2IyODAyMWQ1MmE2ZGQxZGVhNWRkYmZiM2Y5YTg5NTY0NWFjZTUwMGExOTRlYzExMzQzOTg2NWY3IiwiaXNzdWVkQXQiOjE3MzU2ODk2MDAwMDAsImV4cGlyZXNBdCI6MTczNTY4OTkwMDAwMH0.gBwutnRDR7tKqt21sRwtYV_BIuoMS5vXTyfqFomXEPE", &catalogue, &actor, "h003", &batch, 1735689600000).is_err());
    }
}
