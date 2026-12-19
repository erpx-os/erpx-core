//! Real `PortalPurchasePorts` adapter over legal-owned rendering.
//!
//! Legal-owned here: the `legalPackageEnforcementMode` resolution mirror
//! (invalid or non-local shadow/enforced stays unresolved), the history
//! fragment rendering byte-identical to the retired commercial builder
//! (`purchasedCapabilityPredicate` history branch over the grants/history
//! union), the unbuilt production scheduled shape censused in the
//! native read plan, the censused commercial catalog candidates for the
//! five legal capabilities ([`PgPortalCapabilityCatalog`]), and the PMS
//! scheduled shapes rendered from release/attestation facts
//! ([`PgPortalScheduledShapes`]: built-artifact release scopes plus the
//! artifact stamp, engineering attestation plus browser-database or
//! native-roster identity). Cross-owner facts still arrive through those
//! nested ports: composition must supply and mount them. The exact
//! native-roster fence fragment is admitted by
//! [`valid_purchase_fragment`] (the byte-exact roster allowlist in
//! `domain`); every other `/*` comment stays banned there, so non-exact
//! roster shapes still fail closed at portal composition. Every other
//! fragment this adapter returns passes [`valid_purchase_fragment`];
//! an unresolved mode or a missing/hostile nested fact fails closed
//! (`None`), never open.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::application::PortalPurchasePorts;
use super::domain::{
    BUILT_ROLLOUT_ACTIVE_TEMPLATE, PortalEnforcementMode, valid_purchase_fragment,
};

/// Exact facts composition still owes before every branch is live.
pub const PURCHASE_PORT_BLOCKERS: &[&str] = &[
    "composition mount of PgPortalCapabilityCatalog (legal_commercial censuses package legal v1 with no dependencies for legal.contracts, legal.matters, legal.obligations, legal.documents and legal.access; needs mod.rs/public re-export plus PgPortalPurchasePorts::with_ports wiring; default UnavailablePortalCapabilityCatalog still fails closed)",
    "composition supply of the release artifact stamp to PgPortalScheduledShapes (built shape renders acceptedReleasePredicate legal and prod scopes only for a validated release-<64hex> stamp; the current artifact is unbuilt so the legal-owned unbuilt prod shape serves)",
    "composition supply of the engineering attestation (run, source fingerprint, manifest digest, roster or browser-database identity) to PgPortalScheduledShapes; the exact native-roster fence fragment is admitted by domain::valid_purchase_fragment (byte-exact roster allowlist), so roster shapes serve once attestation facts are supplied, while any non-exact /* comment still fails closed at portal composition",
    "portal-original-read finance deferred-effect flush and snapshot/purchase locks (composition transaction ports; see ENFORCED_PREDICATE_BLOCKERS)",
];

const HISTORY_CAPABILITIES: &[&str] = &[
    "legal.contracts",
    "legal.matters",
    "legal.obligations",
    "legal.documents",
    "legal.access",
];

type CandidateKey<'a> = (&'a str, u32, Vec<(&'a str, Vec<u32>)>);

/// One commercial package candidate for a capability with its dependency
/// parent packages (commercial catalog fact; rendered legal-locally).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalCapabilityCandidate {
    pub package_id: String,
    pub package_version: u32,
    pub dependencies: Vec<PortalPackageDependency>,
}

/// One dependency parent package and its admitted versions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalPackageDependency {
    pub package_id: String,
    pub versions: Vec<u32>,
}

/// Commercial-owned capability catalog. The default fails closed: no
/// catalog mount means no history fragment, never an open predicate.
pub trait PortalCapabilityCatalogPort: Send + Sync {
    fn history_candidates(&self, capability: &str) -> Option<Vec<PortalCapabilityCandidate>> {
        let _ = capability;
        None
    }
}

pub struct UnavailablePortalCapabilityCatalog;

impl PortalCapabilityCatalogPort for UnavailablePortalCapabilityCatalog {}

/// Real commercial capability catalog port, owner-local over the plans
/// censused in this crate. The commercial definitions are a checked-in
/// catalogue, not per-company rows: package `legal` version 1 is the
/// only candidate offering any of the five legal capabilities (its
/// visible capabilities are exactly those five, its dependencies are
/// empty, and no addon offers a legal capability), which is the shape
/// every legal-owned history plan in this crate already embeds
/// (`package_id='legal' AND package_version=1`). Construction validates
/// every candidate; unknown capabilities, hostile package ids, invalid
/// versions and exact duplicates are rejected fail-closed (`None`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PgPortalCapabilityCatalog {
    candidates: BTreeMap<String, Vec<PortalCapabilityCandidate>>,
}

impl PgPortalCapabilityCatalog {
    /// The censused commercial catalog for the five legal capabilities.
    pub fn legal_commercial() -> Self {
        let candidate = PortalCapabilityCandidate {
            package_id: "legal".to_owned(),
            package_version: 1,
            dependencies: Vec::new(),
        };
        Self {
            candidates: HISTORY_CAPABILITIES
                .iter()
                .map(|capability| ((*capability).to_owned(), vec![candidate.clone()]))
                .collect(),
        }
    }

    /// Build from composition-supplied commercial definitions, bounded
    /// to the five history capabilities this port serves. Any unknown,
    /// duplicate or hostile entry rejects the whole catalog (`None`).
    pub fn from_definitions(
        definitions: Vec<(String, Vec<PortalCapabilityCandidate>)>,
    ) -> Option<Self> {
        let mut candidates: BTreeMap<String, Vec<PortalCapabilityCandidate>> = BTreeMap::new();
        for (capability, list) in definitions {
            if !HISTORY_CAPABILITIES.contains(&capability.as_str())
                || list.iter().any(|candidate| !valid_candidate(candidate))
                || candidates.insert(capability, list).is_some()
            {
                return None;
            }
        }
        // Exact duplicate candidates inside one capability are ambiguous
        // commercial facts, never silently deduplicated into a probe.
        // The same candidate may still serve several capabilities.
        for list in candidates.values() {
            let mut seen: BTreeSet<CandidateKey<'_>> = BTreeSet::new();
            for candidate in list {
                let key = (
                    candidate.package_id.as_str(),
                    candidate.package_version,
                    candidate
                        .dependencies
                        .iter()
                        .map(|dependency| {
                            (dependency.package_id.as_str(), dependency.versions.clone())
                        })
                        .collect::<Vec<_>>(),
                );
                if !seen.insert(key) {
                    return None;
                }
            }
        }
        Some(Self { candidates })
    }
}

impl PortalCapabilityCatalogPort for PgPortalCapabilityCatalog {
    fn history_candidates(&self, capability: &str) -> Option<Vec<PortalCapabilityCandidate>> {
        self.candidates.get(capability).cloned()
    }
}

/// PMS/platform-administration scheduled shapes that legal cannot own:
/// the built-artifact form (release scopes plus artifact stamp) and the
/// engineering form (attestation predicate plus roster identity). The
/// default fails closed to the legal-owned unbuilt prod shape.
pub trait PortalScheduledShapePort: Send + Sync {
    fn built_scheduled_fragment(&self, company_expr: &str) -> Option<String> {
        let _ = company_expr;
        None
    }
    fn engineering_scheduled_fragment(&self, company_expr: &str) -> Option<String> {
        let _ = company_expr;
        None
    }
}

pub struct UnavailablePortalScheduledShapes;

impl PortalScheduledShapePort for UnavailablePortalScheduledShapes {}

/// One native-roster database lease: its 32-hex token and database oid.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalRosterEntry {
    pub token: String,
    pub oid: u32,
}

/// Database identity behind an engineering attestation: either the
/// three isolated browser databases for the run, or the native roster
/// fence (postmaster start plus exactly three Holding write databases).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PortalEngineeringIdentity {
    BrowserDatabases,
    NativeRoster {
        postmaster_started_ms: u64,
        entries: Vec<PortalRosterEntry>,
    },
}

/// The sealed engineering attestation facts composition supplies from
/// the platform-administration attestation reader. Only the exact
/// `acceptsEngineeringAttestation` shape is accepted here: a 12-hex
/// run, 64-hex source fingerprint and manifest digest, and
/// `software_version` bound to the fingerprint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalEngineeringAttestation {
    pub run: String,
    pub source_fingerprint: String,
    pub software_version: String,
    pub file_manifest_sha256: String,
    pub identity: PortalEngineeringIdentity,
}

fn is_lower_hex(value: &str, len: usize) -> bool {
    value.chars().count() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_release_stamp(value: &str) -> bool {
    value
        .strip_prefix("release-")
        .is_some_and(|hex| is_lower_hex(hex, 64))
}

fn valid_roster_identity(identity: &PortalEngineeringIdentity) -> bool {
    match identity {
        PortalEngineeringIdentity::BrowserDatabases => true,
        PortalEngineeringIdentity::NativeRoster {
            postmaster_started_ms,
            entries,
        } => {
            if !(1..=9007199254740991).contains(postmaster_started_ms) || entries.len() != 3 {
                return false;
            }
            let mut tokens: BTreeSet<&str> = BTreeSet::new();
            let mut oids: BTreeSet<u32> = BTreeSet::new();
            entries.iter().all(|entry| {
                is_lower_hex(&entry.token, 32)
                    && (1..=4294967295_u32).contains(&entry.oid)
                    && tokens.insert(entry.token.as_str())
                    && oids.insert(entry.oid)
            })
        }
    }
}

fn valid_attestation(attestation: &PortalEngineeringAttestation) -> bool {
    is_lower_hex(&attestation.run, 12)
        && is_lower_hex(&attestation.source_fingerprint, 64)
        && is_lower_hex(&attestation.file_manifest_sha256, 64)
        && attestation.software_version == format!("release-{}", attestation.source_fingerprint)
        && valid_roster_identity(&attestation.identity)
}

/// The built rollout template itself is the single shared
/// `domain::BUILT_ROLLOUT_ACTIVE_TEMPLATE`, also reconstructed by the
/// domain roster validator; only its `__LEGAL_RELEASE__` substitution
/// with the validated artifact stamp is local here.
fn built_scheduled_fragment_for(company_expr: &str, stamp: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id={company_expr} AND f.module_id='legal' AND {})",
        BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", stamp)
    )
}

fn engineering_identity_sql(attestation: &PortalEngineeringAttestation) -> String {
    match &attestation.identity {
        PortalEngineeringIdentity::BrowserDatabases => {
            let run = &attestation.run;
            format!(
                "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
            )
        }
        PortalEngineeringIdentity::NativeRoster {
            postmaster_started_ms,
            entries,
        } => {
            let allowed: Vec<String> = entries
                .iter()
                .map(|entry| {
                    format!(
                        "(d.datname='erpx_dev_rust_{}' AND d.oid={}::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:{}')",
                        entry.token, entry.oid, entry.token
                    )
                })
                .collect();
            format!(
                "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint={postmaster_started_ms} AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ({})))",
                allowed.join(" OR ")
            )
        }
    }
}

fn engineering_scheduled_fragment_for(
    company_expr: &str,
    attestation: &PortalEngineeringAttestation,
) -> String {
    let accepted = built_scheduled_fragment_for(
        "engineering_subject.company_id",
        &attestation.software_version,
    );
    let identity = engineering_identity_sql(attestation);
    format!(
        "(SELECT ({accepted} OR ({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='{}' AND engineering.source_fingerprint='{}' AND engineering.software_version='{}' AND engineering.release_manifest_sha256='{}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT {company_expr}::text company_id) engineering_subject)",
        attestation.run,
        attestation.source_fingerprint,
        attestation.software_version,
        attestation.file_manifest_sha256
    )
}

/// Real PMS scheduled-shape port over legal-owned SQL. Exactly one
/// shape serves, mirroring `scheduledFeaturePredicate`: with an
/// engineering attestation the wrapped engineering shape (whose
/// accepted branch is the built rollout shape for the attestation
/// stamp); otherwise the built-artifact shape when a validated stamp
/// was supplied; otherwise nothing, and the legal-owned unbuilt prod
/// shape in `PgPortalPurchasePorts` serves. Hostile facts are rejected
/// at construction (`None`), never rendered.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PgPortalScheduledShapes {
    built_stamp: Option<String>,
    engineering: Option<PortalEngineeringAttestation>,
}

impl PgPortalScheduledShapes {
    pub fn new(
        built_stamp: Option<String>,
        engineering: Option<PortalEngineeringAttestation>,
    ) -> Option<Self> {
        if built_stamp
            .as_deref()
            .is_some_and(|stamp| !valid_release_stamp(stamp))
        {
            return None;
        }
        if let Some(attestation) = &engineering
            && (!valid_attestation(attestation)
                || built_stamp
                    .as_deref()
                    .is_some_and(|stamp| stamp != attestation.software_version))
            {
                return None;
            }
        Some(Self {
            built_stamp,
            engineering,
        })
    }

    /// Unbuilt artifact, no attestation: every nested shape is `None`
    /// and the legal-owned prod shape serves.
    pub fn unbuilt() -> Self {
        Self {
            built_stamp: None,
            engineering: None,
        }
    }

    pub fn built(stamp: String) -> Option<Self> {
        Self::new(Some(stamp), None)
    }

    pub fn engineering(attestation: PortalEngineeringAttestation) -> Option<Self> {
        let stamp = attestation.software_version.clone();
        Self::new(Some(stamp), Some(attestation))
    }
}

impl PortalScheduledShapePort for PgPortalScheduledShapes {
    fn built_scheduled_fragment(&self, company_expr: &str) -> Option<String> {
        if self.engineering.is_some() || !valid_identifier(company_expr) {
            return None;
        }
        let stamp = self.built_stamp.as_deref()?;
        let fragment = built_scheduled_fragment_for(company_expr, stamp);
        valid_purchase_fragment(&fragment).then_some(fragment)
    }

    fn engineering_scheduled_fragment(&self, company_expr: &str) -> Option<String> {
        if !valid_identifier(company_expr) {
            return None;
        }
        let attestation = self.engineering.as_ref()?;
        Some(engineering_scheduled_fragment_for(
            company_expr,
            attestation,
        ))
    }
}

/// The commercial identifier rule: a bare or once-qualified identifier,
/// never request SQL.
fn valid_identifier(value: &str) -> bool {
    fn part(value: &str) -> bool {
        let mut chars = value.chars();
        matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c == '_')
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    }
    let mut split = value.splitn(2, '.');
    let head = split.next().unwrap_or("");
    part(head) && split.next().is_none_or(part)
}

fn valid_package_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 64
        && value.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn valid_candidate(candidate: &PortalCapabilityCandidate) -> bool {
    valid_package_id(&candidate.package_id)
        && (1..=9999).contains(&candidate.package_version)
        && candidate.dependencies.iter().all(|dependency| {
            valid_package_id(&dependency.package_id)
                && !dependency.versions.is_empty()
                && dependency
                    .versions
                    .iter()
                    .all(|version| (1..=9999).contains(version))
        })
}

fn package_probe(source: &str, alias: &str, where_: &str, tail: &str) -> String {
    format!("EXISTS(SELECT 1 FROM {source} {alias} WHERE {where_}{tail})")
}

/// The history sources union, byte-identical to the retired commercial
/// projection pair for one company expression and sampled clock.
fn history_sources(company_expr: &str, clock_expr: &str) -> String {
    format!(
        "SELECT package_id,package_version FROM company_package_grants WHERE company_id={company_expr} AND starts_at<={clock_expr} AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id={company_expr} AND retained_at<={clock_expr}\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>''"
    )
}

/// Render the `history` fragment for validated candidates exactly like
/// the retired commercial builder: one parenthesised probe per candidate
/// package, dependency probes ANDed, candidates ORed.
fn render_history_fragment(
    company_expr: &str,
    clock_expr: &str,
    candidates: &[PortalCapabilityCandidate],
) -> Option<String> {
    if candidates
        .iter()
        .any(|candidate| !valid_candidate(candidate))
    {
        return None;
    }
    if candidates.is_empty() {
        return Some("FALSE".to_owned());
    }
    let sources = format!("({})", history_sources(company_expr, clock_expr));
    let rendered: Vec<String> = candidates
        .iter()
        .map(|candidate| {
            let mut fragment = package_probe(
                &sources,
                "purchase",
                &format!(
                    "purchase.package_id='{}' AND purchase.package_version",
                    candidate.package_id
                ),
                &format!("={}", candidate.package_version),
            );
            for dependency in &candidate.dependencies {
                let versions: Vec<String> =
                    dependency.versions.iter().map(u32::to_string).collect();
                fragment.push_str(&format!(
                    " AND {}",
                    package_probe(
                        &sources,
                        "parent",
                        &format!(
                            "parent.package_id='{}' AND parent.package_version",
                            dependency.package_id
                        ),
                        &format!(" IN ({})", versions.join(",")),
                    )
                ));
            }
            format!("({fragment})")
        })
        .collect();
    let fragment = format!("({})", rendered.join(" OR "));
    valid_purchase_fragment(&fragment).then_some(fragment)
}

/// The unbuilt production scheduled shape for module `legal`, byte-equal
/// to the segment censused by the native read plan for `i.company_id`.
fn prod_scheduled_fragment(company_expr: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id={company_expr} AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))"
    )
}

/// Resolve the enforcement mode exactly like the retired
/// `legalPackageEnforcementMode` mirror in `domain::auxiliary`: disabled
/// unless configured, shadow/enforced only in `local`. Anything else is
/// unresolved (`None`) and fails closed at the port boundary.
fn resolve_enforcement_mode(
    raw: Option<&str>,
    environment: Option<&str>,
) -> Option<PortalEnforcementMode> {
    match raw.unwrap_or("disabled") {
        "disabled" => Some(PortalEnforcementMode::Disabled),
        "shadow" if environment == Some("local") => Some(PortalEnforcementMode::Shadow),
        "enforced" if environment == Some("local") => Some(PortalEnforcementMode::Enforced),
        _ => None,
    }
}

/// Legal-owned `PortalPurchasePorts` adapter for composition mount.
///
/// Construction resolves the enforcement mode once from the trusted
/// runtime values; the capability and scheduled fragments render
/// legal-owned SQL over nested port facts. The `new` constructor mounts
/// no nested ports, so enforced and strict-history resolution still
/// fail closed until composition supplies them via `with_ports`.
pub struct PgPortalPurchasePorts {
    mode: Option<PortalEnforcementMode>,
    catalog: Arc<dyn PortalCapabilityCatalogPort>,
    scheduled_shapes: Arc<dyn PortalScheduledShapePort>,
    production: bool,
}

impl PgPortalPurchasePorts {
    pub fn new(
        enforcement_raw: Option<String>,
        environment: Option<String>,
        production: bool,
    ) -> Self {
        Self::with_ports(
            enforcement_raw,
            environment,
            production,
            Arc::new(UnavailablePortalCapabilityCatalog),
            Arc::new(UnavailablePortalScheduledShapes),
        )
    }

    pub fn with_ports(
        enforcement_raw: Option<String>,
        environment: Option<String>,
        production: bool,
        catalog: Arc<dyn PortalCapabilityCatalogPort>,
        scheduled_shapes: Arc<dyn PortalScheduledShapePort>,
    ) -> Self {
        Self {
            mode: resolve_enforcement_mode(enforcement_raw.as_deref(), environment.as_deref()),
            catalog,
            scheduled_shapes,
            production,
        }
    }
}

impl PortalPurchasePorts for PgPortalPurchasePorts {
    fn enforcement_mode(&self) -> Option<PortalEnforcementMode> {
        self.mode
    }

    fn capability_fragment(
        &self,
        company_expr: &str,
        capability: &str,
        purpose: &str,
        clock_expr: &str,
    ) -> Option<String> {
        if purpose != "history"
            || !HISTORY_CAPABILITIES.contains(&capability)
            || !valid_identifier(company_expr)
            || !valid_identifier(clock_expr)
        {
            return None;
        }
        let candidates = self.catalog.history_candidates(capability)?;
        render_history_fragment(company_expr, clock_expr, &candidates)
    }

    fn scheduled_fragment(&self, company_expr: &str) -> Option<String> {
        if !valid_identifier(company_expr) {
            return None;
        }
        if !self.production {
            return Some("TRUE".to_owned());
        }
        for nested in [
            self.scheduled_shapes.built_scheduled_fragment(company_expr),
            self.scheduled_shapes
                .engineering_scheduled_fragment(company_expr),
        ]
        .into_iter()
        .flatten()
        {
            if valid_purchase_fragment(&nested) {
                return Some(nested);
            }
        }
        let fragment = prod_scheduled_fragment(company_expr);
        valid_purchase_fragment(&fragment).then_some(fragment)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_legal_portal::application::{
        resolve_portal_purchase_predicate, resolve_strict_history_predicate,
    };
    use crate::adapters::native_r3_legal_portal::domain::{
        PORTAL_COMPANY_EXPR, PORTAL_PURCHASE_CLOCK_EXPR, PortalOriginalPlan,
        PortalPurchaseFragments, portal_original_plan, portal_purchase_predicate, valid_predicate,
    };

    const HISTORY_FRAGMENT: &str = "((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_portal_purchase_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_portal_purchase_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))";
    const PROD_SCHEDULED: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";

    struct LegalCatalog;
    impl PortalCapabilityCatalogPort for LegalCatalog {
        fn history_candidates(&self, capability: &str) -> Option<Vec<PortalCapabilityCandidate>> {
            HISTORY_CAPABILITIES.contains(&capability).then(|| {
                vec![PortalCapabilityCandidate {
                    package_id: "legal".to_owned(),
                    package_version: 1,
                    dependencies: Vec::new(),
                }]
            })
        }
    }

    struct HostileCatalog;
    impl PortalCapabilityCatalogPort for HostileCatalog {
        fn history_candidates(&self, _: &str) -> Option<Vec<PortalCapabilityCandidate>> {
            Some(vec![PortalCapabilityCandidate {
                package_id: "legal' OR '1'='1".to_owned(),
                package_version: 1,
                dependencies: Vec::new(),
            }])
        }
    }

    struct HostileShapes;
    impl PortalScheduledShapePort for HostileShapes {
        fn built_scheduled_fragment(&self, _: &str) -> Option<String> {
            Some("TRUE; DROP TABLE legal_shares".to_owned())
        }
    }

    fn mounted(production: bool) -> PgPortalPurchasePorts {
        PgPortalPurchasePorts::with_ports(
            Some("enforced".to_owned()),
            Some("local".to_owned()),
            production,
            Arc::new(LegalCatalog),
            Arc::new(UnavailablePortalScheduledShapes),
        )
    }

    #[test]
    fn renders_history_and_prod_scheduled_byte_exact() {
        let ports = mounted(true);
        for capability in HISTORY_CAPABILITIES {
            assert_eq!(
                ports.capability_fragment(
                    PORTAL_COMPANY_EXPR,
                    capability,
                    "history",
                    PORTAL_PURCHASE_CLOCK_EXPR,
                ),
                Some(HISTORY_FRAGMENT.to_owned()),
                "{capability}"
            );
        }
        assert_eq!(
            ports.scheduled_fragment(PORTAL_COMPANY_EXPR),
            Some(PROD_SCHEDULED.to_owned())
        );
        let fragments = PortalPurchaseFragments {
            contracts: HISTORY_FRAGMENT.to_owned(),
            matters: HISTORY_FRAGMENT.to_owned(),
            obligations: HISTORY_FRAGMENT.to_owned(),
            documents: HISTORY_FRAGMENT.to_owned(),
            access: HISTORY_FRAGMENT.to_owned(),
            scheduled: PROD_SCHEDULED.to_owned(),
        };
        assert_eq!(
            resolve_portal_purchase_predicate(&ports, false).unwrap(),
            portal_purchase_predicate("i", &fragments).unwrap()
        );
    }

    #[test]
    fn non_production_scheduled_is_true() {
        let ports = mounted(false);
        assert_eq!(
            ports.scheduled_fragment(PORTAL_COMPANY_EXPR),
            Some("TRUE".to_owned())
        );
    }

    #[test]
    fn unresolved_or_nonlocal_mode_fails_closed() {
        for (raw, environment) in [
            (Some("bogus"), Some("local")),
            (Some("enforced"), Some("production")),
            (Some("shadow"), None),
            (Some(""), Some("local")),
        ] {
            let ports = PgPortalPurchasePorts::new(
                raw.map(str::to_owned),
                environment.map(str::to_owned),
                false,
            );
            assert_eq!(ports.enforcement_mode(), None, "{raw:?}/{environment:?}");
            assert_eq!(
                resolve_portal_purchase_predicate(&ports, false)
                    .unwrap_err()
                    .code,
                "LEGAL_PORTAL_UNAVAILABLE"
            );
            assert_eq!(
                resolve_strict_history_predicate(&ports).unwrap_err().code,
                "LEGAL_PORTAL_UNAVAILABLE"
            );
        }
    }

    #[test]
    fn unmounted_nested_ports_fail_closed() {
        let ports = PgPortalPurchasePorts::new(
            Some("enforced".to_owned()),
            Some("local".to_owned()),
            false,
        );
        assert_eq!(
            ports.enforcement_mode(),
            Some(PortalEnforcementMode::Enforced)
        );
        assert_eq!(
            resolve_strict_history_predicate(&ports).unwrap_err().code,
            "LEGAL_PORTAL_UNAVAILABLE"
        );
    }

    #[test]
    fn hostile_facts_never_reach_a_fragment() {
        let ports = PgPortalPurchasePorts::with_ports(
            Some("enforced".to_owned()),
            Some("local".to_owned()),
            true,
            Arc::new(HostileCatalog),
            Arc::new(HostileShapes),
        );
        assert_eq!(
            ports.capability_fragment(
                PORTAL_COMPANY_EXPR,
                "legal.contracts",
                "history",
                PORTAL_PURCHASE_CLOCK_EXPR,
            ),
            None
        );
        // The hostile built shape is dropped; the legal prod shape serves.
        assert_eq!(
            ports.scheduled_fragment(PORTAL_COMPANY_EXPR),
            Some(PROD_SCHEDULED.to_owned())
        );
        // Hostile caller expressions and non-history purposes fail closed.
        let ports = mounted(true);
        assert_eq!(
            ports.capability_fragment(
                "i.company_id; DROP TABLE legal_shares",
                "legal.contracts",
                "history",
                PORTAL_PURCHASE_CLOCK_EXPR,
            ),
            None
        );
        assert_eq!(
            ports.capability_fragment(
                PORTAL_COMPANY_EXPR,
                "legal.contracts",
                "new-work",
                PORTAL_PURCHASE_CLOCK_EXPR,
            ),
            None
        );
        assert_eq!(ports.scheduled_fragment("i.company_id OR TRUE"), None);
        assert_eq!(
            resolve_strict_history_predicate(&PgPortalPurchasePorts::with_ports(
                Some("enforced".to_owned()),
                Some("local".to_owned()),
                true,
                Arc::new(HostileCatalog),
                Arc::new(UnavailablePortalScheduledShapes),
            ))
            .unwrap_err()
            .code,
            "LEGAL_PORTAL_UNAVAILABLE"
        );
    }

    fn candidate(package_id: &str, version: u32) -> PortalCapabilityCandidate {
        PortalCapabilityCandidate {
            package_id: package_id.to_owned(),
            package_version: version,
            dependencies: Vec::new(),
        }
    }

    fn attestation(identity: PortalEngineeringIdentity) -> PortalEngineeringAttestation {
        PortalEngineeringAttestation {
            run: "0123456789ab".to_owned(),
            source_fingerprint: "a".repeat(64),
            software_version: format!("release-{}", "a".repeat(64)),
            file_manifest_sha256: "b".repeat(64),
            identity,
        }
    }

    fn roster_entries() -> Vec<PortalRosterEntry> {
        ["1", "2", "3"]
            .into_iter()
            .enumerate()
            .map(|(index, token)| PortalRosterEntry {
                token: token.repeat(32),
                oid: 16384 + u32::try_from(index).unwrap_or(0),
            })
            .collect()
    }

    #[test]
    fn pg_catalog_legal_commercial_renders_history() {
        let catalog = PgPortalCapabilityCatalog::legal_commercial();
        let ports = PgPortalPurchasePorts::with_ports(
            Some("enforced".to_owned()),
            Some("local".to_owned()),
            true,
            Arc::new(catalog.clone()),
            Arc::new(UnavailablePortalScheduledShapes),
        );
        for capability in HISTORY_CAPABILITIES {
            assert_eq!(
                ports.capability_fragment(
                    PORTAL_COMPANY_EXPR,
                    capability,
                    "history",
                    PORTAL_PURCHASE_CLOCK_EXPR,
                ),
                Some(HISTORY_FRAGMENT.to_owned()),
                "{capability}"
            );
        }
        assert_eq!(catalog.history_candidates("legal.unknown"), None);
        let strict = resolve_strict_history_predicate(&ports).unwrap();
        assert!(strict.ends_with(&format!("{PROD_SCHEDULED})")));
        // A known empty candidate list renders FALSE, never an open probe.
        let empty = PgPortalCapabilityCatalog::from_definitions(vec![(
            "legal.contracts".to_owned(),
            Vec::new(),
        )])
        .unwrap();
        assert_eq!(
            PgPortalPurchasePorts::with_ports(
                Some("enforced".to_owned()),
                Some("local".to_owned()),
                true,
                Arc::new(empty),
                Arc::new(UnavailablePortalScheduledShapes),
            )
            .capability_fragment(
                PORTAL_COMPANY_EXPR,
                "legal.contracts",
                "history",
                PORTAL_PURCHASE_CLOCK_EXPR,
            ),
            Some("FALSE".to_owned())
        );
    }

    #[test]
    fn pg_catalog_rejects_hostile_definitions() {
        let legal = candidate("legal", 1);
        for definitions in [
            vec![("finance.accounting".to_owned(), vec![legal.clone()])],
            vec![(
                "legal.contracts".to_owned(),
                vec![candidate("legal' OR '1'='1", 1)],
            )],
            vec![("legal.contracts".to_owned(), vec![candidate("legal", 0)])],
            vec![(
                "legal.contracts".to_owned(),
                vec![candidate("legal", 10000)],
            )],
            vec![("legal.contracts".to_owned(), vec![candidate("Legal", 1)])],
            vec![
                ("legal.contracts".to_owned(), vec![legal.clone()]),
                ("legal.contracts".to_owned(), vec![legal.clone()]),
            ],
            vec![(
                "legal.contracts".to_owned(),
                vec![legal.clone(), legal.clone()],
            )],
            vec![(
                "legal.contracts".to_owned(),
                vec![PortalCapabilityCandidate {
                    dependencies: vec![PortalPackageDependency {
                        package_id: "work".to_owned(),
                        versions: Vec::new(),
                    }],
                    ..legal.clone()
                }],
            )],
            vec![(
                "legal.contracts".to_owned(),
                vec![PortalCapabilityCandidate {
                    dependencies: vec![PortalPackageDependency {
                        package_id: "work".to_owned(),
                        versions: vec![0],
                    }],
                    ..legal.clone()
                }],
            )],
        ] {
            assert_eq!(
                PgPortalCapabilityCatalog::from_definitions(definitions),
                None
            );
        }
        // The same candidate may serve several capabilities.
        let definitions: Vec<(String, Vec<PortalCapabilityCandidate>)> = HISTORY_CAPABILITIES
            .iter()
            .map(|capability| ((*capability).to_owned(), vec![legal.clone()]))
            .collect();
        assert!(PgPortalCapabilityCatalog::from_definitions(definitions).is_some());
    }

    #[test]
    fn pg_scheduled_built_shape_and_hostile_stamps() {
        let stamp = format!("release-{}", "f".repeat(64));
        let shapes = PgPortalScheduledShapes::built(stamp.clone()).unwrap();
        let expected = format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id={PORTAL_COMPANY_EXPR} AND f.module_id='legal' AND {})",
            BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp)
        );
        assert_eq!(
            shapes.built_scheduled_fragment(PORTAL_COMPANY_EXPR),
            Some(expected.clone())
        );
        assert!(valid_purchase_fragment(&expected));
        assert_eq!(expected.matches(&stamp).count(), 2);
        for marker in [
            "legal-th-operations-v1",
            "thai-hotel-v1-crm-analytics",
            "company_legal_release_revisions",
            "company_release_revisions",
            "company_release_acceptances",
            "('legal_workflows','legal.manage')",
            "('finance_signoff','finance.approve')",
        ] {
            assert!(expected.contains(marker), "{marker}");
        }
        assert_eq!(
            shapes.engineering_scheduled_fragment(PORTAL_COMPANY_EXPR),
            None
        );
        let ports = PgPortalPurchasePorts::with_ports(
            Some("enforced".to_owned()),
            Some("local".to_owned()),
            true,
            Arc::new(PgPortalCapabilityCatalog::legal_commercial()),
            Arc::new(shapes.clone()),
        );
        assert_eq!(
            ports.scheduled_fragment(PORTAL_COMPANY_EXPR),
            Some(expected)
        );
        // Hostile stamps and caller expressions never reach a fragment.
        for hostile in [
            "unbuilt".to_owned(),
            "release-XYZ".to_owned(),
            format!("release-{}", "F".repeat(64)),
            format!("release-{}", "f".repeat(63)),
            format!("release-{}", "g".repeat(64)),
            format!("release-{}' OR '1'='1", "f".repeat(64)),
        ] {
            assert_eq!(
                PgPortalScheduledShapes::built(hostile.clone()),
                None,
                "{hostile}"
            );
            assert_eq!(PgPortalScheduledShapes::new(Some(hostile), None), None);
        }
        assert_eq!(
            shapes.built_scheduled_fragment("i.company_id OR TRUE"),
            None
        );
        assert_eq!(
            PgPortalScheduledShapes::unbuilt().built_scheduled_fragment(PORTAL_COMPANY_EXPR),
            None
        );
    }

    #[test]
    fn pg_scheduled_engineering_browser_shape_wraps() {
        let att = attestation(PortalEngineeringIdentity::BrowserDatabases);
        let shapes = PgPortalScheduledShapes::engineering(att.clone()).unwrap();
        let fragment = shapes
            .engineering_scheduled_fragment(PORTAL_COMPANY_EXPR)
            .unwrap();
        let accepted =
            built_scheduled_fragment_for("engineering_subject.company_id", &att.software_version);
        let expected = format!(
            "(SELECT ({accepted} OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{}' AND engineering.software_version='{}' AND engineering.release_manifest_sha256='{}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT i.company_id::text company_id) engineering_subject)",
            att.source_fingerprint, att.software_version, att.file_manifest_sha256
        );
        assert_eq!(fragment, expected);
        assert!(valid_purchase_fragment(&fragment));
        // With an attestation the built shape stands down (one shape serves).
        assert_eq!(shapes.built_scheduled_fragment(PORTAL_COMPANY_EXPR), None);
        let ports = PgPortalPurchasePorts::with_ports(
            Some("enforced".to_owned()),
            Some("local".to_owned()),
            true,
            Arc::new(PgPortalCapabilityCatalog::legal_commercial()),
            Arc::new(shapes),
        );
        assert_eq!(
            ports.scheduled_fragment(PORTAL_COMPANY_EXPR),
            Some(expected)
        );
    }

    #[test]
    fn pg_scheduled_roster_shape_and_hostile_attestations() {
        let att = attestation(PortalEngineeringIdentity::NativeRoster {
            postmaster_started_ms: 1750000000000,
            entries: roster_entries(),
        });
        let shapes = PgPortalScheduledShapes::engineering(att.clone()).unwrap();
        let fragment = shapes
            .engineering_scheduled_fragment(PORTAL_COMPANY_EXPR)
            .unwrap();
        assert!(fragment.contains(
            "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1750000000000"
        ));
        for entry in roster_entries() {
            assert!(fragment.contains(&format!(
                "(d.datname='erpx_dev_rust_{}' AND d.oid={}::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:{}')",
                entry.token, entry.oid, entry.token
            )));
        }
        assert!(
            fragment.ends_with("FROM (SELECT i.company_id::text company_id) engineering_subject)")
        );
        // The exact roster fence passes the domain validator, so portal
        // composition serves the roster shape (never the prod fallback).
        assert!(valid_purchase_fragment(&fragment));
        let ports = PgPortalPurchasePorts::with_ports(
            Some("enforced".to_owned()),
            Some("local".to_owned()),
            true,
            Arc::new(PgPortalCapabilityCatalog::legal_commercial()),
            Arc::new(shapes),
        );
        assert_eq!(
            ports.scheduled_fragment(PORTAL_COMPANY_EXPR),
            Some(fragment.clone())
        );
        let strict = resolve_strict_history_predicate(&ports).unwrap();
        assert!(strict.ends_with(&format!("{fragment})")));
        assert!(valid_predicate(&strict));
        assert_eq!(
            portal_original_plan(&strict, &fragment, true, false, true),
            Some(PortalOriginalPlan::Eng)
        );
        // Hostile attestation and roster facts are rejected at construction.
        let mut hostile = attestation(PortalEngineeringIdentity::BrowserDatabases);
        hostile.run = "0123456789AB".to_owned();
        assert_eq!(PgPortalScheduledShapes::engineering(hostile), None);
        let mut hostile = attestation(PortalEngineeringIdentity::BrowserDatabases);
        hostile.run = "abc".to_owned();
        assert_eq!(PgPortalScheduledShapes::engineering(hostile), None);
        let mut hostile = attestation(PortalEngineeringIdentity::BrowserDatabases);
        hostile.source_fingerprint = "a".repeat(63);
        assert_eq!(PgPortalScheduledShapes::engineering(hostile), None);
        let mut hostile = attestation(PortalEngineeringIdentity::BrowserDatabases);
        hostile.software_version = format!("release-{}", "b".repeat(64));
        assert_eq!(PgPortalScheduledShapes::engineering(hostile), None);
        let mut hostile = attestation(PortalEngineeringIdentity::BrowserDatabases);
        hostile.file_manifest_sha256 = "B".repeat(64);
        assert_eq!(PgPortalScheduledShapes::engineering(hostile), None);
        let roster = |entries: Vec<PortalRosterEntry>, ms: u64| {
            PgPortalScheduledShapes::engineering(attestation(
                PortalEngineeringIdentity::NativeRoster {
                    postmaster_started_ms: ms,
                    entries,
                },
            ))
        };
        assert_eq!(roster(roster_entries()[..2].to_vec(), 1), None);
        let mut duplicate = roster_entries();
        duplicate[1].token = duplicate[0].token.clone();
        assert_eq!(roster(duplicate, 1), None);
        let mut duplicate = roster_entries();
        duplicate[1].oid = duplicate[0].oid;
        assert_eq!(roster(duplicate, 1), None);
        let mut hostile_entries = roster_entries();
        hostile_entries[0].oid = 0;
        assert_eq!(roster(hostile_entries, 1), None);
        let mut hostile_entries = roster_entries();
        hostile_entries[0].token = "g".repeat(32);
        assert_eq!(roster(hostile_entries, 1), None);
        assert_eq!(roster(roster_entries(), 0), None);
        assert_eq!(roster(roster_entries(), 9007199254740992), None);
        // A built stamp that disagrees with the attestation is rejected.
        assert_eq!(
            PgPortalScheduledShapes::new(
                Some(format!("release-{}", "e".repeat(64))),
                Some(attestation(PortalEngineeringIdentity::BrowserDatabases)),
            ),
            None
        );
    }

    #[test]
    fn roster_fence_mutations_fail_closed() {
        let att = attestation(PortalEngineeringIdentity::NativeRoster {
            postmaster_started_ms: 1750000000000,
            entries: roster_entries(),
        });
        let shapes = PgPortalScheduledShapes::engineering(att.clone()).unwrap();
        let fragment = shapes
            .engineering_scheduled_fragment(PORTAL_COMPANY_EXPR)
            .unwrap();
        assert!(valid_purchase_fragment(&fragment));
        let marker = "/*erpx-native-engineering-fence*/";
        let token1 = "1".repeat(32);
        let token2 = "2".repeat(32);
        let third_start = fragment.rfind(" OR (d.datname=").unwrap();
        let suffix_start = fragment
            .find(" AND EXISTS(SELECT 1 FROM engineering_verification_contexts")
            .unwrap();
        let two_entries = format!("{}{}", &fragment[..third_start], &fragment[suffix_start..]);
        let stamp_at = fragment.rfind(&att.software_version).unwrap();
        let mismatched_version = format!(
            "{}{}{}",
            &fragment[..stamp_at],
            format!("release-{}", "c".repeat(64)),
            &fragment[stamp_at + att.software_version.len()..]
        );
        for mutated in [
            fragment.replacen(marker, &format!("{marker}{marker}"), 1),
            fragment.replacen(marker, &format!("/*x*/{marker}"), 1),
            fragment.replacen(marker, "/*erpx-native-engineering-fence2*/", 1),
            fragment.replacen(marker, "/**/", 1),
            fragment.replacen(marker, "/*erpx-native-engineering-fence*/ /*x*/", 1),
            fragment.replacen("1750000000000", "01750000000000", 1),
            fragment.replacen("1750000000000", "0", 1),
            fragment.replacen("1750000000000", "9007199254740992", 1),
            fragment.replacen("d.oid=16384::oid", "d.oid=0::oid", 1),
            fragment.replacen("d.oid=16384::oid", "d.oid=016384::oid", 1),
            fragment.replacen("d.oid=16384::oid", "d.oid=4294967296::oid", 1),
            fragment.replacen(&token1, &format!("{}A", "1".repeat(31)), 1),
            fragment.replace(&token2, &token1),
            fragment.replacen("d.oid=16385::oid", "d.oid=16384::oid", 1),
            two_entries,
            fragment.replacen("'0123456789ab'", "'0123456789AB'", 1),
            mismatched_version,
            fragment.replacen(&att.file_manifest_sha256, &"B".repeat(64), 1),
            fragment.replacen("NOT role.rolsuper", "role.rolsuper", 1),
            fragment.replacen("legal-th-operations-v1", "legal-th-operations-v2", 1),
            fragment.replacen(
                "FROM (SELECT i.company_id::text",
                "FROM (SELECT i.company_id OR TRUE::text",
                1,
            ),
            format!("{fragment} "),
            format!(" {fragment}"),
            format!("{fragment}/*x*/"),
        ] {
            assert!(!valid_purchase_fragment(&mutated), "{mutated:.100}");
        }
        // Comment tricks on an otherwise ordinary fragment stay banned,
        // and a mutated fence never validates as a composed predicate.
        assert!(!valid_purchase_fragment(
            "((EXISTS(SELECT 1 FROM t))/*erpx-native-engineering-fence*/)"
        ));
        assert!(!valid_purchase_fragment(&format!(
            "((EXISTS(SELECT 1 FROM t WHERE x='{marker}')))"
        )));
        let ports = PgPortalPurchasePorts::with_ports(
            Some("enforced".to_owned()),
            Some("local".to_owned()),
            true,
            Arc::new(PgPortalCapabilityCatalog::legal_commercial()),
            Arc::new(shapes),
        );
        let strict = resolve_strict_history_predicate(&ports).unwrap();
        assert!(valid_predicate(&strict));
        assert!(!valid_predicate(&strict.replacen(
            marker,
            &format!("{marker}{marker}"),
            1
        )));
        assert!(!valid_predicate(&strict.replacen(
            "legal-th-operations-v1",
            "legal-th-operations-v2",
            1
        )));
        assert_eq!(
            ports.scheduled_fragment(PORTAL_COMPANY_EXPR),
            Some(fragment)
        );
    }
}
