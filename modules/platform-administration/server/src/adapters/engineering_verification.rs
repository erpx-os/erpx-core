//! Rust port of the retained TypeScript `engineering-verification.ts`
//! predicate/context generators (`engineeringVerificationContext`,
//! `engineeringVerificationPredicate`).
//!
//! The context is read from the process environment at call time and
//! the sealed on-disk attestation is observed through the existing
//! bounded capture (`capture_attested_native_roster_snapshot`): the
//! run directory, release manifest digest, artifact binding and, when
//! a native lease is declared, the private roster seal are all
//! rechecked exactly as the TS `readAttestation` gateway branch does.
//! An absent or invalid context renders the predicate `FALSE`.
//!
//! The TS native-service *child* profile (PORT 3213) is ported in
//! `super::native_service_child`: on top of the same bounded
//! attestation capture, a child environment additionally requires
//! the private `native-service-child.json` descriptor seal, its
//! nonce against `ERPX_ENGINEERING_SERVICE_NONCE`, both resource
//! roots resolving to the release directory, and the service-entry
//! manifest recheck against this process's invoked-entry argument
//! (TS `process.argv[1]`; see `process_entry_argv1`). Every deviation
//! is fail-closed (`None` → predicate `FALSE`), exactly as retained.
//! No Rust binary runs as the 3213 service child today — the child
//! entry is the TS `apps/service/entry.mjs` — so composition binds
//! no child entry yet; the capture is ready for the first Rust
//! child consumer and is exercised by the fixture tests below.
//!
//! This module only renders strings and observes the attestation; the
//! database-identity fence it renders is evaluated by PostgreSQL in
//! the caller's transaction, and nothing here grants authority. The
//! fence bytes live once in the Rust-owned
//! `engineering-verification-sources.json` contract bound below; the
//! retained TS generator fills the same template.

use crate::adapters::legal_release::EngineeringReadConfiguration;
use crate::adapters::native_roster_snapshot::capture_attested_native_roster_snapshot;
use crate::adapters::native_service_child::capture_native_service_child_snapshot;
use crate::adapters::release_predicate::{current_artifact_version, release_table_exists_sql};
use erpx_platform_runtime_server::public::native_engineering_roster::NativeEngineeringRoster;
use std::path::{Component, Path, PathBuf};

/// Same bounded attestation budget the composition engineering
/// readers use (16 MiB per file).
const MAX_ATTESTATION_BYTES: usize = 16 * 1024 * 1024;

/// `EngineeringAttestation` from the TS domain: the sealed identity
/// fields plus the privately observed native roster when a lease is
/// declared. Constructible only from a validated capture or by
/// trusted test/composition code holding the same fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineeringVerificationContext {
    run: String,
    source_fingerprint: String,
    software_version: String,
    file_manifest_sha256: String,
    native_roster: Option<NativeEngineeringRoster>,
}

impl EngineeringVerificationContext {
    pub fn new(
        run: String,
        source_fingerprint: String,
        software_version: String,
        file_manifest_sha256: String,
        native_roster: Option<NativeEngineeringRoster>,
    ) -> Self {
        Self {
            run,
            source_fingerprint,
            software_version,
            file_manifest_sha256,
            native_roster,
        }
    }

    pub fn run(&self) -> &str {
        &self.run
    }
    pub fn source_fingerprint(&self) -> &str {
        &self.source_fingerprint
    }
    pub fn software_version(&self) -> &str {
        &self.software_version
    }
    pub fn file_manifest_sha256(&self) -> &str {
        &self.file_manifest_sha256
    }
    pub fn native_roster(&self) -> Option<&NativeEngineeringRoster> {
        self.native_roster.as_ref()
    }
}

/// This process's invoked-entry argument, the Rust mirror of TS
/// `process.argv[1]` for the child entry recheck: the first
/// argument after the binary path (`std::env::args_os().nth(1)`),
/// lossily decoded. A child-profile process launched by its harness
/// receives the release entry path there; a gateway process never
/// consults it.
fn process_entry_argv1() -> Option<String> {
    std::env::args_os()
        .nth(1)
        .map(|arg| arg.to_string_lossy().into_owned())
}

/// `engineeringVerificationContext()` with the process environment
/// read at call time and the compiled artifact version.
pub fn engineering_verification_context() -> Option<EngineeringVerificationContext> {
    engineering_verification_context_with_artifact(
        &|name| std::env::var(name).ok(),
        current_artifact_version(),
        process_entry_argv1().as_deref(),
    )
}

/// Environment-injected core of `engineeringVerificationContext()`.
/// `env` is consulted for the TS env names at call time; the child
/// entry argument is this process's invoked-entry argument.
pub fn engineering_verification_context_from_env(
    env: &dyn Fn(&str) -> Option<String>,
) -> Option<EngineeringVerificationContext> {
    engineering_verification_context_with_artifact(
        env,
        current_artifact_version(),
        process_entry_argv1().as_deref(),
    )
}

/// Environment- and entry-injected core: `entry_argv1` is the
/// invoked-entry string the child profile rechecks against
/// `release/apps/service/entry.mjs` (TS `process.argv[1]`, supplied
/// here by composition/test callers instead of the process argv).
pub fn engineering_verification_context_from_env_and_entry(
    env: &dyn Fn(&str) -> Option<String>,
    entry_argv1: Option<&str>,
) -> Option<EngineeringVerificationContext> {
    engineering_verification_context_with_artifact(env, current_artifact_version(), entry_argv1)
}

pub(crate) fn engineering_verification_context_with_artifact(
    env: &dyn Fn(&str) -> Option<String>,
    artifact: &str,
    entry_argv1: Option<&str>,
) -> Option<EngineeringVerificationContext> {
    let run = env("ERPX_ENGINEERING_VERIFICATION_RUN")?;
    if !hexadecimal(&run, 12)
        || env("ERPX_ENVIRONMENT").as_deref() != Some("local")
        || env("ERPX_BROWSER_SIMULATION_PORT").as_deref() != Some("3104")
    {
        return None;
    }
    let gateway = env("PORT").as_deref() == Some("3104");
    let child = env("NODE_ENV").as_deref() == Some("production")
        && env("ERPX_PRODUCT_ENVIRONMENT").as_deref() == Some("development")
        && env("PORT").as_deref() == Some("3213")
        && env("ERPX_APP_ID").as_deref() == Some("service")
        && env("ERPX_APP_PORT").as_deref() == Some("3213")
        && env("HOSTNAME").as_deref() == Some("127.0.0.1");
    if !gateway && !child {
        return None;
    }
    let data_directory = PathBuf::from(env("ERPX_DATA_DIR").unwrap_or_default());
    // The bounded attestation core is gateway-shaped (its `port`
    // field is the 3104 simulation identity the retained
    // `readAttestation` never sees as the profile `PORT`); the
    // child profile's 3213 identity is verified by the env profile
    // above plus the descriptor/entry recheck below, exactly as
    // retained. A child data directory must already be canonical
    // (`resolve(input) === realpath(input)`), never an alias.
    let configuration = if child {
        EngineeringReadConfiguration {
            run: run.clone(),
            environment: env("ERPX_ENVIRONMENT").unwrap_or_default(),
            port: "3104".to_owned(),
            browser_simulation_port: env("ERPX_BROWSER_SIMULATION_PORT").unwrap_or_default(),
            data_directory: child_directory(&data_directory)?,
        }
    } else {
        EngineeringReadConfiguration {
            run,
            environment: env("ERPX_ENVIRONMENT").unwrap_or_default(),
            port: env("PORT").unwrap_or_default(),
            browser_simulation_port: env("ERPX_BROWSER_SIMULATION_PORT").unwrap_or_default(),
            data_directory,
        }
    };
    let (attestation, roster) =
        capture_attested_native_roster_snapshot(&configuration, artifact, MAX_ATTESTATION_BYTES)?;
    if child {
        // Retained child gates beyond the gateway capture: a native
        // roster must be present, the release scope must be the
        // isolated service child, and the private descriptor +
        // nonce + roots + entry manifest must recheck against the
        // attestation seal (see `native_service_child`).
        if roster.is_none()
            || attestation.release_scope() != Some("isolated-engineering-service-only")
        {
            return None;
        }
        let seal = attestation.native_service_child_sha256()?;
        let directory = std::fs::canonicalize(&configuration.data_directory).ok()?;
        capture_native_service_child_snapshot(
            &directory,
            seal,
            attestation.run(),
            attestation.source_fingerprint(),
            attestation.file_manifest_sha256(),
            env("ERPX_ENGINEERING_SERVICE_NONCE").as_deref(),
            env("ERPX_RESOURCE_ROOT").as_deref(),
            env("ERPX_REPOSITORY_ROOT").as_deref(),
            entry_argv1,
        )?;
    }
    Some(EngineeringVerificationContext {
        run: attestation.run().to_owned(),
        source_fingerprint: attestation.source_fingerprint().to_owned(),
        software_version: attestation.software_version().to_owned(),
        file_manifest_sha256: attestation.file_manifest_sha256().to_owned(),
        native_roster: roster.map(|snapshot| snapshot.roster().clone()),
    })
}

/// `engineeringVerificationPredicate(companyExpression)`; `FALSE`
/// when no engineering context is present in the process environment.
pub fn engineering_verification_predicate(company_expression: &str) -> String {
    match engineering_verification_context() {
        Some(context) => engineering_verification_predicate_with_context(company_expression, &context),
        None => "FALSE".to_owned(),
    }
}

/// Explicit-context core of `engineeringVerificationPredicate`.
pub fn engineering_verification_predicate_with_context(
    company_expression: &str,
    context: &EngineeringVerificationContext,
) -> String {
    let identity = match &context.native_roster {
        Some(roster) => native_engineering_identity_predicate(roster),
        None => {
            let run = &context.run;
            format!(
                "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
            )
        }
    };
    format!(
        "({identity} AND {})",
        release_table_exists_sql(
            "engineering_verification_contexts engineering",
            &format!(
                "engineering.company_id={company_expression} AND engineering.run_id='{}' AND engineering.source_fingerprint='{}' AND engineering.software_version='{}' AND engineering.release_manifest_sha256='{}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
                context.run,
                context.source_fingerprint,
                context.software_version,
                context.file_manifest_sha256,
            ),
        )
    )
}

/// Rust-owned pg_catalog fence template contract: the fence bytes formerly
/// inlined in the TS generator live once in
/// `engineering-verification-sources.json`; the retained TS generator fills
/// the same template, so the byte-carrying text has a single owner.
pub const ENGINEERING_VERIFICATION_SOURCES_JSON: &str =
    include_str!("engineering-verification-sources.json");

#[derive(serde::Deserialize)]
struct EngineeringVerificationSources {
    #[serde(rename = "nativeEngineeringIdentityFence")]
    native_engineering_identity_fence: String,
}

static FENCE_TEMPLATE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// The frozen pg_catalog identity fence template.
pub fn native_engineering_identity_fence_template() -> &'static str {
    FENCE_TEMPLATE
        .get_or_init(|| {
            serde_json::from_str::<EngineeringVerificationSources>(
                ENGINEERING_VERIFICATION_SOURCES_JSON,
            )
            .expect("platform administration engineering fence contract must be valid JSON")
            .native_engineering_identity_fence
        })
        .as_str()
}

/// `nativeEngineeringIdentityPredicate(roster)` from the TS adapter:
/// only the H00[1-3] write bindings are admitted, in roster order.
fn native_engineering_identity_predicate(roster: &NativeEngineeringRoster) -> String {
    let allowed = roster
        .entries()
        .iter()
        .filter(|entry| is_write_binding(entry.binding()))
        .map(|entry| {
            format!(
                "(d.datname='erpx_dev_rust_{}' AND d.oid={}::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:{}')",
                entry.token(),
                entry.oid(),
                entry.token()
            )
        })
        .collect::<Vec<_>>()
        .join(" OR ");
    native_engineering_identity_fence_template()
        .replace("{postmasterStartedMs}", &roster.postmaster_started_ms().to_string())
        .replace("{allowed}", &allowed)
}

fn is_write_binding(binding: &str) -> bool {
    // /^H00[1-3]_DB$/
    let bytes = binding.as_bytes();
    binding.chars().count() == 7
        && binding.starts_with("H00")
        && matches!(bytes.get(3), Some(b'1' | b'2' | b'3'))
        && binding.ends_with("_DB")
}

/// TS `resolve(input)` lexical absolutisation/whether `input` is
/// relative: join the process working directory, then normalise
/// `.`/`..` components lexically (no filesystem access).
fn resolve_lexical(path: &Path) -> Option<PathBuf> {
    let mut resolved = if path.is_absolute() {
        PathBuf::from("/")
    } else {
        std::env::current_dir().ok()?
    };
    for component in path.components() {
        match component {
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            Component::Normal(name) => resolved.push(name),
            Component::Prefix(_) => return None,
        }
    }
    Some(resolved)
}

/// Retained child-branch directory rule (`child && resolve(input)
/// !== directory` refuses): the data directory must already be its
/// own canonical path — a symlinked alias, `.`/`..` detour or
/// relative spelling that canonicalises elsewhere never verifies.
fn child_directory(input: &Path) -> Option<PathBuf> {
    let resolved = resolve_lexical(input)?;
    let directory = std::fs::canonicalize(&resolved).ok()?;
    (directory == resolved).then_some(directory)
}

/// `isEngineeringVerificationOrigin(url, context)` from the TS
/// domain: a context is present, the URL is plain `http:` on the
/// explicit simulation port `3104`, and the host is loopback
/// (`127.0.0.1` or `localhost`) or a `dev-*.localhost` browser host.
/// Absolute-URL parsing follows JS `URL` normalisation for the
/// parts this check reads (scheme and host lower-cased, explicit
/// port verbatim); anything malformed refuses.
pub fn is_engineering_verification_origin(url: &str, has_context: bool) -> bool {
    if !has_context {
        return false;
    }
    let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("HTTP://"))
    else {
        return false;
    };
    if rest.is_empty()
        || rest.bytes().any(|b| b <= b' ' || b == 0x7f)
    {
        return false;
    }
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if authority.is_empty() {
        return false;
    }
    // Strip any userinfo; the host:port tail is what URL exposes.
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let (host, port) = match host_port.rsplit_once(':') {
        Some((host, port)) if !host.starts_with('[') => (host, Some(port)),
        _ if host_port.starts_with('[') => {
            // IPv6 literal: hostname never matches the allowed set,
            // but keep the port rule intact for completeness.
            match host_port.rsplit_once("]:") {
                Some((host, port)) => (host, Some(port)),
                None => (host_port, None),
            }
        }
        _ => (host_port, None),
    };
    if port != Some("3104") || host.is_empty() {
        return false;
    }
    let host = host.to_ascii_lowercase();
    if host == "127.0.0.1" || host == "localhost" {
        return true;
    }
    // /^dev-[a-z0-9-]+\.localhost$/
    let Some(middle) = host
        .strip_prefix("dev-")
        .and_then(|rest| rest.strip_suffix(".localhost"))
    else {
        return false;
    };
    !middle.is_empty()
        && middle
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn hexadecimal(value: &str, length: usize) -> bool {
    value.chars().count() == length
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::native_engineering_roster::validate_native_engineering_roster;
    use sha2::{Digest, Sha256};
    use std::collections::HashMap;

    fn sha(value: &str) -> String {
        hex::encode(Sha256::digest(value.as_bytes()))
    }

    const RUN: &str = "0123456789ab";
    const SOURCE: &str =
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const MANIFEST: &str =
        "0ea201a8391a8e229ccc1db7bc7b862eefec9db85012b0e4e992448e669b584c";

    fn plain_context() -> EngineeringVerificationContext {
        EngineeringVerificationContext::new(
            RUN.into(),
            SOURCE.into(),
            format!("release-{SOURCE}"),
            MANIFEST.into(),
            None,
        )
    }

    fn roster() -> NativeEngineeringRoster {
        let bindings = [
            "CONTROL_DB",
            "CONTROL_READ_DB",
            "H001_DB",
            "H001_READ_DB",
            "H002_DB",
            "H002_READ_DB",
            "H003_DB",
            "H003_READ_DB",
        ];
        let value = serde_json::json!({
            "version": 1,
            "run": RUN,
            "sourceFingerprint": SOURCE,
            "fileManifestSha256": MANIFEST,
            "postmasterStartedMs": 1700000000000_i64,
            "entries": bindings.iter().enumerate().map(|(i, binding)| serde_json::json!({
                "binding": binding,
                "token": format!("{i:032x}", i = i + 1),
                "oid": 1000 + i,
            })).collect::<Vec<_>>(),
        });
        validate_native_engineering_roster(&value, RUN, SOURCE, MANIFEST)
            .expect("roster fixture must validate")
    }

    #[test]
    fn plain_predicate_is_byte_identical_to_typescript() {
        let rendered =
            engineering_verification_predicate_with_context("c.id", &plain_context());
        assert_eq!(
            rendered,
            "(current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=c.id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='0ea201a8391a8e229ccc1db7bc7b862eefec9db85012b0e4e992448e669b584c' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))"
        );
        assert_eq!(rendered.len(), 703);
        assert_eq!(
            sha(&rendered),
            "bb17dcbdd3ed3f9dca3ab5017de6cbfc4695421f3e00ee2c3e7fc8a759ed311a"
        );
        // Subject expression substitutes verbatim (oracle hash).
        let subject = engineering_verification_predicate_with_context(
            "engineering_subject.company_id",
            &plain_context(),
        );
        assert_eq!(
            sha(&subject),
            "0d2928f1d3a05f15e20f079376fee113fe40f775302ec5a5fcf1fbaaf12f46ac"
        );
    }

    #[test]
    fn roster_predicate_is_byte_identical_to_typescript() {
        let context = EngineeringVerificationContext::new(
            RUN.into(),
            SOURCE.into(),
            format!("release-{SOURCE}"),
            MANIFEST.into(),
            Some(roster()),
        );
        let rendered = engineering_verification_predicate_with_context("?", &context);
        assert_eq!(rendered.len(), 2359);
        assert_eq!(
            sha(&rendered),
            "2922e2e0df9f8c67f927139b2f5f0ef22084b456a4752ef90592af3f979c5523"
        );
        assert!(rendered.starts_with("(/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin'"));
        // Only H001/H002/H003 write bindings appear, in roster order.
        let h001 = rendered.find("00000000000000000000000000000003").unwrap();
        let h002 = rendered.find("00000000000000000000000000000005").unwrap();
        let h003 = rendered.find("00000000000000000000000000000007").unwrap();
        assert!(h001 < h002 && h002 < h003);
        assert!(!rendered.contains("00000000000000000000000000000001"));
        assert!(!rendered.contains("00000000000000000000000000000002"));
    }

    fn env_map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn absent_or_malformed_env_yields_no_context() {
        let empty: HashMap<String, String> = HashMap::new();
        assert!(
            engineering_verification_context_with_artifact(
                &|name| empty.get(name).cloned(),
                "unbuilt",
                None
            )
            .is_none()
        );
        // Bad run shape, wrong environment, wrong simulation port and
        // neither gateway nor child profile all refuse before any FS read.
        for pairs in [
            vec![
                ("ERPX_ENGINEERING_VERIFICATION_RUN", "XYZ"),
                ("ERPX_ENVIRONMENT", "local"),
                ("ERPX_BROWSER_SIMULATION_PORT", "3104"),
                ("PORT", "3104"),
            ],
            vec![
                ("ERPX_ENGINEERING_VERIFICATION_RUN", RUN),
                ("ERPX_ENVIRONMENT", "production"),
                ("ERPX_BROWSER_SIMULATION_PORT", "3104"),
                ("PORT", "3104"),
            ],
            vec![
                ("ERPX_ENGINEERING_VERIFICATION_RUN", RUN),
                ("ERPX_ENVIRONMENT", "local"),
                ("ERPX_BROWSER_SIMULATION_PORT", "3100"),
                ("PORT", "3104"),
            ],
            vec![
                ("ERPX_ENGINEERING_VERIFICATION_RUN", RUN),
                ("ERPX_ENVIRONMENT", "local"),
                ("ERPX_BROWSER_SIMULATION_PORT", "3104"),
                ("PORT", "9999"),
            ],
        ] {
            let map = env_map(&pairs);
            assert!(
                engineering_verification_context_with_artifact(
                    &|name| map.get(name).cloned(),
                    "unbuilt",
                    None
                )
                .is_none()
            );
        }
        // Child profile (3213 service) with no sealed fixture, nonce
        // or entry argument resolves to no context (fail-closed).
        let child = env_map(&[
            ("ERPX_ENGINEERING_VERIFICATION_RUN", RUN),
            ("ERPX_ENVIRONMENT", "local"),
            ("ERPX_BROWSER_SIMULATION_PORT", "3104"),
            ("NODE_ENV", "production"),
            ("ERPX_PRODUCT_ENVIRONMENT", "development"),
            ("PORT", "3213"),
            ("ERPX_APP_ID", "service"),
            ("ERPX_APP_PORT", "3213"),
            ("HOSTNAME", "127.0.0.1"),
        ]);
        assert!(
            engineering_verification_context_with_artifact(
                &|name| child.get(name).cloned(),
                "unbuilt",
                None
            )
            .is_none()
        );
        // The process-env wrapper is exactly the injected core over
        // std::env at call time, whatever the runner env holds.
        assert_eq!(
            engineering_verification_context(),
            engineering_verification_context_from_env(&|name| std::env::var(name).ok())
        );
    }

    #[cfg(unix)]
    fn write_fixture(root: &std::path::Path, with_roster: bool) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let directory = root.join(".runtime/browser").join(RUN);
        let release = directory.join("release");
        std::fs::create_dir_all(&release).unwrap();
        let manifest = format!("{{\"apps/service/entry.mjs\":\"{}\"}}", "b".repeat(64))
            .into_bytes();
        std::fs::write(release.join("release-files.json"), &manifest).unwrap();
        let digest = hex::encode(Sha256::digest(&manifest));
        assert_eq!(digest, MANIFEST);
        std::fs::write(
            release.join("release.json"),
            serde_json::json!({
                "sourceFingerprint": SOURCE,
                "softwareVersion": format!("release-{SOURCE}"),
                "fileManifestSha256": digest,
            })
            .to_string(),
        )
        .unwrap();
        let mut attestation = serde_json::json!({
            "scope": "isolated-engineering",
            "run": RUN,
            "sourceFingerprint": SOURCE,
            "softwareVersion": format!("release-{SOURCE}"),
            "fileManifestSha256": digest,
        });
        if with_roster {
            let bindings = [
                "CONTROL_DB",
                "CONTROL_READ_DB",
                "H001_DB",
                "H001_READ_DB",
                "H002_DB",
                "H002_READ_DB",
                "H003_DB",
                "H003_READ_DB",
            ];
            let roster_json = serde_json::json!({
                "version": 1,
                "run": RUN,
                "sourceFingerprint": SOURCE,
                "fileManifestSha256": digest,
                "postmasterStartedMs": 1700000000000_i64,
                "entries": bindings.iter().enumerate().map(|(i, binding)| serde_json::json!({
                    "binding": binding,
                    "token": format!("{i:032x}", i = i + 1),
                    "oid": 1000 + i,
                })).collect::<Vec<_>>(),
            });
            let roster_bytes = serde_json::to_vec(&roster_json).unwrap();
            std::fs::write(directory.join("native-engineering-leases.json"), &roster_bytes).unwrap();
            std::fs::set_permissions(
                directory.join("native-engineering-leases.json"),
                std::fs::Permissions::from_mode(0o600),
            )
            .unwrap();
            attestation["nativeLeaseSha256"] =
                serde_json::Value::String(hex::encode(Sha256::digest(&roster_bytes)));
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        std::fs::write(
            directory.join("engineering-attestation.json"),
            attestation.to_string(),
        )
        .unwrap();
        if with_roster {
            std::fs::set_permissions(
                directory.join("engineering-attestation.json"),
                std::fs::Permissions::from_mode(0o600),
            )
            .unwrap();
        }
        directory
    }

    #[cfg(unix)]
    #[test]
    fn env_context_captures_sealed_fixture_and_renders_predicate() {
        for with_roster in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let directory = write_fixture(root.path(), with_roster);
            let data_dir = directory.to_string_lossy().into_owned();
            let map = env_map(&[
                ("ERPX_ENGINEERING_VERIFICATION_RUN", RUN),
                ("ERPX_ENVIRONMENT", "local"),
                ("ERPX_BROWSER_SIMULATION_PORT", "3104"),
                ("PORT", "3104"),
                ("ERPX_DATA_DIR", &data_dir),
            ]);
            let context = engineering_verification_context_with_artifact(
                &|name| map.get(name).cloned(),
                &format!("release-{SOURCE}"),
                None,
            )
            .expect("sealed gateway fixture must capture");
            assert_eq!(context.run(), RUN);
            assert_eq!(context.source_fingerprint(), SOURCE);
            assert_eq!(context.file_manifest_sha256(), MANIFEST);
            if with_roster {
                assert!(context.native_roster().is_some());
                let rendered = engineering_verification_predicate_with_context("?", &context);
                assert_eq!(
                    sha(&rendered),
                    "2922e2e0df9f8c67f927139b2f5f0ef22084b456a4752ef90592af3f979c5523"
                );
            } else {
                assert!(context.native_roster().is_none());
                let rendered =
                    engineering_verification_predicate_with_context("c.id", &context);
                assert_eq!(
                    sha(&rendered),
                    "bb17dcbdd3ed3f9dca3ab5017de6cbfc4695421f3e00ee2c3e7fc8a759ed311a"
                );
            }
        }
    }

    // -- Native-service child profile (3213) fixtures -------------------

    const CHILD_NONCE: &str = "0123456789abcdef0123456789abcdef";
    const CHILD_ENTRY: &[u8] = b"// service entry\n";

    #[cfg(unix)]
    struct ChildFixture {
        _root: tempfile::TempDir,
        directory: std::path::PathBuf,
        release: std::path::PathBuf,
        entry: std::path::PathBuf,
        descriptor: std::path::PathBuf,
        attestation_path: std::path::PathBuf,
        digest: String,
        descriptor_bytes: Vec<u8>,
    }

    #[cfg(unix)]
    fn write_child_fixture(
        scope: &str,
        manifest_entry_override: Option<String>,
        with_lease: bool,
    ) -> ChildFixture {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(root.path()).unwrap();
        let directory = base.join(".runtime/browser").join(RUN);
        let release = directory.join("release");
        let entry = release.join("apps/service/entry.mjs");
        std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
        std::fs::write(&entry, CHILD_ENTRY).unwrap();
        let entry_digest =
            manifest_entry_override.unwrap_or_else(|| sha(std::str::from_utf8(CHILD_ENTRY).unwrap()));
        let manifest = serde_json::json!({ "apps/service/entry.mjs": entry_digest }).to_string();
        let digest = sha(&manifest);
        std::fs::write(release.join("release-files.json"), &manifest).unwrap();
        std::fs::write(
            release.join("release.json"),
            serde_json::json!({
                "scope": scope,
                "sourceFingerprint": SOURCE,
                "softwareVersion": format!("release-{SOURCE}"),
                "fileManifestSha256": digest,
            })
            .to_string(),
        )
        .unwrap();
        let descriptor_bytes = serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "appId": "service",
            "port": 3213,
            "gatewayPort": 3104,
            "run": RUN,
            "sourceFingerprint": SOURCE,
            "fileManifestSha256": digest,
            "nonce": CHILD_NONCE,
        }))
        .unwrap();
        let descriptor = directory.join("native-service-child.json");
        std::fs::write(&descriptor, &descriptor_bytes).unwrap();
        std::fs::set_permissions(&descriptor, std::fs::Permissions::from_mode(0o600)).unwrap();
        let mut attestation = serde_json::json!({
            "scope": "isolated-engineering",
            "run": RUN,
            "sourceFingerprint": SOURCE,
            "softwareVersion": format!("release-{SOURCE}"),
            "fileManifestSha256": digest,
            "nativeServiceChildSha256": sha(std::str::from_utf8(&descriptor_bytes).unwrap()),
        });
        if with_lease {
            let bindings = [
                "CONTROL_DB",
                "CONTROL_READ_DB",
                "H001_DB",
                "H001_READ_DB",
                "H002_DB",
                "H002_READ_DB",
                "H003_DB",
                "H003_READ_DB",
            ];
            let roster_json = serde_json::json!({
                "version": 1,
                "run": RUN,
                "sourceFingerprint": SOURCE,
                "fileManifestSha256": digest,
                "postmasterStartedMs": 1700000000000_i64,
                "entries": bindings.iter().enumerate().map(|(i, binding)| serde_json::json!({
                    "binding": binding,
                    "token": format!("{i:032x}", i = i + 1),
                    "oid": 1000 + i,
                })).collect::<Vec<_>>(),
            });
            let roster_bytes = serde_json::to_vec(&roster_json).unwrap();
            std::fs::write(directory.join("native-engineering-leases.json"), &roster_bytes).unwrap();
            std::fs::set_permissions(
                directory.join("native-engineering-leases.json"),
                std::fs::Permissions::from_mode(0o600),
            )
            .unwrap();
            attestation["nativeLeaseSha256"] =
                serde_json::Value::String(sha(std::str::from_utf8(&roster_bytes).unwrap()));
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let attestation_path = directory.join("engineering-attestation.json");
        std::fs::write(&attestation_path, attestation.to_string()).unwrap();
        std::fs::set_permissions(&attestation_path, std::fs::Permissions::from_mode(0o600)).unwrap();
        ChildFixture {
            _root: root,
            directory,
            release,
            entry,
            descriptor,
            attestation_path,
            digest,
            descriptor_bytes,
        }
    }

    #[cfg(unix)]
    fn child_env(fixture: &ChildFixture) -> HashMap<String, String> {
        env_map(&[
            ("ERPX_ENGINEERING_VERIFICATION_RUN", RUN),
            ("ERPX_ENVIRONMENT", "local"),
            ("ERPX_BROWSER_SIMULATION_PORT", "3104"),
            ("NODE_ENV", "production"),
            ("ERPX_PRODUCT_ENVIRONMENT", "development"),
            ("PORT", "3213"),
            ("ERPX_APP_ID", "service"),
            ("ERPX_APP_PORT", "3213"),
            ("HOSTNAME", "127.0.0.1"),
            (
                "ERPX_DATA_DIR",
                &fixture.directory.to_string_lossy(),
            ),
            ("ERPX_ENGINEERING_SERVICE_NONCE", CHILD_NONCE),
            (
                "ERPX_RESOURCE_ROOT",
                &fixture.release.to_string_lossy(),
            ),
            (
                "ERPX_REPOSITORY_ROOT",
                &format!("{}/", fixture.release.display()),
            ),
        ])
    }

    #[cfg(unix)]
    fn child_context(
        map: &HashMap<String, String>,
        entry_argv1: Option<&str>,
    ) -> Option<EngineeringVerificationContext> {
        engineering_verification_context_with_artifact(
            &|name| map.get(name).cloned(),
            &format!("release-{SOURCE}"),
            entry_argv1,
        )
    }

    /// Rewrite the descriptor with `mutate` applied and re-seal the
    /// attestation, exactly like the TS probe's tamper cases.
    #[cfg(unix)]
    fn reseal_descriptor(fixture: &ChildFixture, mutate: impl Fn(&mut serde_json::Map<String, serde_json::Value>)) {
        let mut value: serde_json::Value =
            serde_json::from_slice(&fixture.descriptor_bytes).unwrap();
        mutate(value.as_object_mut().unwrap());
        let bytes = serde_json::to_vec(&value).unwrap();
        std::fs::write(&fixture.descriptor, &bytes).unwrap();
        let mut attestation: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&fixture.attestation_path).unwrap()).unwrap();
        attestation["nativeServiceChildSha256"] =
            serde_json::Value::String(sha(std::str::from_utf8(&bytes).unwrap()));
        std::fs::write(&fixture.attestation_path, attestation.to_string()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn child_profile_captures_sealed_fixture_and_refuses_every_tamper() {
        use std::os::unix::fs::PermissionsExt;
        // Valid sealed child: context captured with roster, digest.
        let fixture = write_child_fixture("isolated-engineering-service-only", None, true);
        let entry_text = fixture.entry.to_string_lossy().into_owned();
        let map = child_env(&fixture);
        let context = child_context(&map, Some(&entry_text)).expect("sealed child must capture");
        assert_eq!(context.run(), RUN);
        assert_eq!(context.source_fingerprint(), SOURCE);
        assert_eq!(context.file_manifest_sha256(), fixture.digest);
        assert!(context.native_roster().is_some());
        let rendered = engineering_verification_predicate_with_context("?", &context);
        assert!(rendered.starts_with("(/*erpx-native-engineering-fence*/"));
        assert!(rendered.contains(&format!("run_id='{RUN}'")));
        assert!(rendered.contains(&fixture.digest));
        assert_ne!(rendered, "FALSE");

        // Direct snapshot capture + require_current recheck.
        let seal = sha(std::str::from_utf8(&fixture.descriptor_bytes).unwrap());
        let snapshot = crate::adapters::native_service_child::capture_native_service_child_snapshot(
            &fixture.directory,
            &seal,
            RUN,
            SOURCE,
            &fixture.digest,
            Some(CHILD_NONCE),
            Some(&fixture.release.to_string_lossy()),
            Some(&format!("{}/", fixture.release.display())),
            Some(&entry_text),
        )
        .expect("direct child snapshot must capture");
        assert_eq!(snapshot.nonce(), CHILD_NONCE);
        assert!(snapshot.require_current());
        std::fs::write(&fixture.entry, b"// changed\n").unwrap();
        assert!(!snapshot.require_current(), "entry tamper must stale the snapshot");

        // Each tamper (fresh fixture) refuses the whole context.
        let refusals: Vec<Box<dyn Fn(&ChildFixture, &mut HashMap<String, String>, &mut Option<String>)>> = vec![
            // Wrong env nonce.
            Box::new(|_, map, _| {
                map.insert("ERPX_ENGINEERING_SERVICE_NONCE".into(), "f".repeat(32));
            }),
            // Absent env nonce.
            Box::new(|_, map, _| {
                map.remove("ERPX_ENGINEERING_SERVICE_NONCE");
            }),
            // Descriptor field tamper, correctly re-sealed.
            Box::new(|fixture, _, _| {
                reseal_descriptor(fixture, |object| {
                    object.insert("port".into(), serde_json::json!(3214));
                });
            }),
            Box::new(|fixture, _, _| {
                reseal_descriptor(fixture, |object| {
                    object.insert("nonce".into(), serde_json::json!("0".repeat(32)));
                });
            }),
            Box::new(|fixture, _, _| {
                reseal_descriptor(fixture, |object| {
                    object.insert("version".into(), serde_json::json!(2));
                });
            }),
            // Descriptor tampered without re-sealing (seal mismatch).
            Box::new(|fixture, _, _| {
                let mut value: serde_json::Value =
                    serde_json::from_slice(&fixture.descriptor_bytes).unwrap();
                value["appId"] = serde_json::json!("account");
                std::fs::write(&fixture.descriptor, serde_json::to_vec(&value).unwrap()).unwrap();
            }),
            // Descriptor world-readable.
            Box::new(|fixture, _, _| {
                std::fs::set_permissions(&fixture.descriptor, std::fs::Permissions::from_mode(0o644))
                    .unwrap();
            }),
            // Descriptor missing / malformed (re-sealed).
            Box::new(|fixture, _, _| {
                std::fs::remove_file(&fixture.descriptor).unwrap();
            }),
            Box::new(|fixture, _, _| {
                std::fs::write(&fixture.descriptor, b"{").unwrap();
                let mut attestation: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(&fixture.attestation_path).unwrap()).unwrap();
                attestation["nativeServiceChildSha256"] = serde_json::Value::String(sha("{"));
                std::fs::write(&fixture.attestation_path, attestation.to_string()).unwrap();
            }),
            // Entry bytes no longer match the manifest.
            Box::new(|fixture, _, _| {
                std::fs::write(&fixture.entry, b"// changed\n").unwrap();
            }),
            // Wrong invoked-entry argument / none at all.
            Box::new(|_, _, entry| *entry = Some("/wrong/entry.mjs".into())),
            Box::new(|_, _, entry| *entry = None),
            // Roots must resolve to the release directory.
            Box::new(|fixture, map, _| {
                map.insert(
                    "ERPX_RESOURCE_ROOT".into(),
                    fixture.directory.to_string_lossy().into_owned(),
                );
            }),
            Box::new(|_, map, _| {
                map.remove("ERPX_REPOSITORY_ROOT");
            }),
            // Data directory through a symlinked alias.
            Box::new(|fixture, map, _| {
                let alias = fixture.directory.parent().unwrap().join("alias");
                let _ = std::fs::remove_file(&alias);
                std::os::unix::fs::symlink(&fixture.directory, &alias).unwrap();
                map.insert("ERPX_DATA_DIR".into(), alias.to_string_lossy().into_owned());
            }),
        ];
        for (index, tamper) in refusals.iter().enumerate() {
            let fixture = write_child_fixture("isolated-engineering-service-only", None, true);
            let mut entry: Option<String> = Some(fixture.entry.to_string_lossy().into_owned());
            let mut map = child_env(&fixture);
            tamper(&fixture, &mut map, &mut entry);
            assert!(
                child_context(&map, entry.as_deref()).is_none(),
                "tamper case {index} must refuse"
            );
        }

        // Release scope and manifest-entry digest are part of the
        // sealed chain: either deviation refuses despite re-sealing.
        for (scope, entry_override) in [
            ("different", None),
            ("isolated-engineering-service-only", Some("c".repeat(64))),
        ] {
            let fixture = write_child_fixture(scope, entry_override, true);
            let entry_text = fixture.entry.to_string_lossy().into_owned();
            assert!(
                child_context(&child_env(&fixture), Some(&entry_text)).is_none(),
                "scope/manifest deviation must refuse"
            );
        }

        // No native lease/roster: the child branch refuses even with
        // a valid descriptor, exactly as retained.
        let fixture = write_child_fixture("isolated-engineering-service-only", None, false);
        let entry_text = fixture.entry.to_string_lossy().into_owned();
        assert!(child_context(&child_env(&fixture), Some(&entry_text)).is_none());
    }

    #[test]
    fn origin_check_matches_typescript_domain() {
        // Accepted: http, explicit 3104, loopback or dev-*.localhost.
        for url in [
            "http://127.0.0.1:3104/",
            "http://localhost:3104/path?q=1",
            "http://dev-browser-01.localhost:3104/",
            "HTTP://LOCALHOST:3104/",
        ] {
            assert!(is_engineering_verification_origin(url, true), "{url}");
        }
        // Refused: no context, https, wrong/missing port, other hosts,
        // malformed dev hosts and non-URLs.
        for url in [
            "http://127.0.0.1:3104/",
            "https://127.0.0.1:3104/",
            "http://127.0.0.1:3100/",
            "http://127.0.0.1/",
            "http://example.com:3104/",
            "http://dev-.localhost:3104/",
            "http://dev-a_b.localhost:3104/",
            "http://localhost.evil.com:3104/",
            "http://[::1]:3104/",
            "not a url",
            "http://:3104/",
        ] {
            let has_context = url != "http://127.0.0.1:3104/";
            assert!(!is_engineering_verification_origin(url, has_context), "{url}");
        }
    }
}
