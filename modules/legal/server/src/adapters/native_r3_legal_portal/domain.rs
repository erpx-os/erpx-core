//! Pure types and bounds for the native Legal portal ingress.
//!
//! Bounded here: the list read (no path), the quick-access read/write and
//! the detail read (one share segment). Download, upload and command stay
//! with the TypeScript owner until their session and multi-owner authority
//! is ported.
//! No SQL and no I/O belong in this file.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const LIST_OPERATION: &str = "legal.portal.list.read";
pub const DETAIL_OPERATION: &str = "legal.portal.detail.read";
pub const DOWNLOAD_OPERATION: &str = "legal.portal.download.read";
pub const COMMAND_OPERATION: &str = "legal.portal.command";
pub const UPLOAD_OPERATION: &str = "legal.portal.upload";
pub const QUICK_ACCESS_OPERATION: &str = "legal.portal.quick-access";
pub const SNAPSHOT_OPERATION: &str = "legal.portal.presentation-snapshot";
pub const ENROLL_OPERATION: &str = "legal.portal.enroll";
/// `legalEnrollmentAudience` (`domain/enrollment.ts`): the JWT audience the
/// enrollment token port verifies before any invite fact is trusted.
pub const ENROLLMENT_AUDIENCE: &str = "erpx-legal-enrollment";
/// The retired enroll route bounded its JSON body at 16000 bytes
/// (`boundedBody(request, 16000)`); the 413 message rounds to KB.
pub const ENROLL_BODY_LIMIT: usize = 16000;
pub const MAX_ENROLL_TOKEN_UNITS: usize = 8000;
pub const MAX_ENROLL_NAME_UNITS: usize = 100;
pub const MIN_ENROLL_PASSWORD_UNITS: usize = 12;
pub const MAX_ENROLL_PASSWORD_UNITS: usize = 200;
pub const MAX_RETURN_PATH_CHARS: usize = 2000;
pub const MAX_RETURN_HOLDING_CHARS: usize = 100;
pub const MAX_RETURN_SHARE_CHARS: usize = 200;
/// `appLegalEnrollmentAttempt` window: one hour, attempts above 3 refuse.
pub const ENROLL_ATTEMPT_WINDOW_MS: i64 = 3_600_000;
pub const ENROLL_MAX_ATTEMPTS: i64 = 3;
pub const QUICK_ACCESS_SURFACE: &str = "legal_portal";
pub const BODY_LIMIT: usize = 4096;
pub const MAX_SLUG: usize = 128;
pub const MAX_PIN_ID_UNITS: usize = 240;
pub const MAX_PINS: usize = 6;
pub const MAX_KEY_UNITS: usize = 200;
pub const MAX_SHARE_ID_UNITS: usize = 200;

/// The unenforced purchase predicate (`legalPortalPurchasePredicate`
/// non-enforced, non-strict branch). Enforced and strict-history predicates
/// are built by [`portal_purchase_predicate_for`] from legal-owned
/// composition plus cross-owner fragments supplied through ports; see
/// [`ENFORCED_PREDICATE_BLOCKERS`].
pub const PURCHASE_PREDICATE_OPEN: &str = "TRUE";

/// Facts that stay cross-owner even with the legal-owned composition below:
/// the commercial capability fragments and enforcement mode, the PMS
/// scheduled-feature fragment, the production/engineering scheduled shapes
/// the original-read plan distinguishes, and the finance/snapshot
/// transaction facts around the original read. Until composition mounts
/// those ports the builders fail closed (`None`), never open.
pub const ENFORCED_PREDICATE_BLOCKERS: &[&str] = &[
    "commercial purchasedCapabilityPredicate history fragments for legal.contracts, legal.matters, legal.obligations, legal.documents and legal.access",
    "pms scheduledFeaturePredicate fragment for i.company_id and module legal",
    "commercial legalPackageEnforcementMode (ERPX_LEGAL_PACKAGE_ENFORCEMENT: disabled, shadow or enforced)",
    "portal-original-read production and engineering scheduled shapes (company_feature_rollouts prod form and engineering_verification_contexts eng form)",
    "finance deferred-effect flush and snapshot/purchase locks around the original read (composition transaction ports)",
];

/// The portal purchase clock sampled once for every fragment, exactly like
/// `legalPortalPurchasePredicate` (`legal_portal_purchase_clock.now_ms`).
pub const PORTAL_PURCHASE_CLOCK_NAME: &str = "legal_portal_purchase_clock";
pub const PORTAL_PURCHASE_CLOCK_EXPR: &str = "legal_portal_purchase_clock.now_ms";
/// Every retired portal caller qualifies the item alias as `i`.
pub const PORTAL_ITEM_ALIAS: &str = "i";
pub const PORTAL_COMPANY_EXPR: &str = "i.company_id";
pub const MAX_PURCHASE_FRAGMENT_UNITS: usize = 16_384;
const ENFORCED_PREDICATE_PREFIX: &str = "EXISTS(WITH legal_portal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_portal_purchase_clock WHERE ";

/// `legalPackageEnforcementMode` values (commercial-owned resolution; the
/// port supplies the already-resolved mode, this owner only compares it).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortalEnforcementMode {
    Disabled,
    Shadow,
    Enforced,
}

impl PortalEnforcementMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "disabled" => Some(Self::Disabled),
            "shadow" => Some(Self::Shadow),
            "enforced" => Some(Self::Enforced),
            _ => None,
        }
    }
}

/// Legal kind groups bound to purchased capabilities (`purchases.ts`):
/// contracts own contract/template, matters own request/matter/counsel/ip
/// and obligations own the remaining kinds. Documents and access carry no
/// kinds; the portal predicate requires them separately.
pub const CONTRACT_KINDS: &[&str] = &["contract", "template"];
pub const MATTER_KINDS: &[&str] = &["request", "matter", "counsel", "ip"];
pub const OBLIGATION_KINDS: &[&str] = &[
    "obligation",
    "compliance",
    "license",
    "corporate",
    "privacy",
    "rule",
];

/// `legalKindCapability`: any kind outside the contract/matter groups is an
/// obligations kind, exactly like the retired mapping.
pub fn legal_kind_capability(kind: &str) -> &'static str {
    if CONTRACT_KINDS.contains(&kind) {
        "legal.contracts"
    } else if MATTER_KINDS.contains(&kind) {
        "legal.matters"
    } else {
        "legal.obligations"
    }
}

/// Exact `legalPortalListRequest` row projection. `canonicalDestinationLinks`
/// rewrites only `href`-named fields, so this shape passes through unchanged.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PortalShareWire {
    pub id: String,
    pub document_id: String,
    pub expires_at: i64,
    pub user_id: Option<String>,
    pub name: String,
    pub version: i64,
    pub checksum: String,
}

impl PortalShareWire {
    /// `legalPortalQuickAccess` derives the available pin set from the same
    /// share list with a `share:` prefix.
    pub fn pin_id(&self) -> String {
        format!("share:{}", self.id)
    }
}

/// Exact retired quick-access wire shape.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickAccessPreferenceWire {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

/// Strict retired `{pinnedIds, expectedVersion}` body. Unknown fields, a
/// negative version, more than six pins, empty or overlong pins and duplicate
/// pins are all rejected before any SQL runs.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuickAccessBody {
    pub pinned_ids: Option<Vec<String>>,
    pub expected_version: i64,
}

pub fn valid_body(body: &QuickAccessBody) -> bool {
    if body.expected_version < 0 {
        return false;
    }
    match &body.pinned_ids {
        None => true,
        Some(ids) => {
            let mut seen = std::collections::BTreeSet::new();
            ids.len() <= MAX_PINS
                && ids.iter().all(|id| {
                    !id.is_empty()
                        && id.encode_utf16().count() <= MAX_PIN_ID_UNITS
                        && seen.insert(id.as_str())
                })
        }
    }
}

/// The retired enroll route body (`z.object({token, name, password})`).
/// Unknown fields are stripped by Zod (no `.strict()`), so they are ignored
/// here; `name` is trimmed before its length checks, exactly like `.trim()`.
#[derive(Clone, Debug, Deserialize)]
pub struct PortalEnrollBody {
    pub token: String,
    pub name: String,
    pub password: String,
}

pub fn valid_enroll_body(body: &PortalEnrollBody) -> bool {
    body.token.encode_utf16().count() <= MAX_ENROLL_TOKEN_UNITS
        && (1..=MAX_ENROLL_NAME_UNITS).contains(&body.name.trim().encode_utf16().count())
        && (MIN_ENROLL_PASSWORD_UNITS..=MAX_ENROLL_PASSWORD_UNITS)
            .contains(&body.password.encode_utf16().count())
}

/// JS `encodeURIComponent`: every byte except `A-Za-z0-9-_.!~*'()` is
/// percent-encoded over the UTF-8 bytes.
pub fn encode_uri_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        let plain = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if plain {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// `URLSearchParams` form encoding: space becomes `+`, and every byte
/// except `A-Za-z0-9*-._` is percent-encoded over the UTF-8 bytes.
fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte == b' ' {
            encoded.push('+');
        } else if byte.is_ascii_alphanumeric() || matches!(byte, b'*' | b'-' | b'.' | b'_') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Lenient `decodeURIComponent`/`URLSearchParams` decoding: returns `None`
/// only when a `%` escape is malformed or decodes to invalid UTF-8, which
/// is exactly when JS `decodeURIComponent` throws.
fn decode_component(value: &str, form: bool) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                if index + 2 >= bytes.len() {
                    return None;
                }
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok()?;
                decoded.push(u8::from_str_radix(hex, 16).ok()?);
                index += 3;
            }
            b'+' if form => {
                decoded.push(b' ');
                index += 1;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).ok()
}

fn return_token_ok(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `legalEnrollmentReturnPath` (`domain/public-surface-entry.ts`, imported
/// by the retired enroll route): accepts only the closed
/// `/legal-portal/continue?holding=..&share=..` return, normalized to
/// holding-then-share order; every other shape is `None`, never repaired.
pub fn legal_enrollment_return_path(value: &str) -> Option<String> {
    if value.is_empty()
        || value.encode_utf16().count() > MAX_RETURN_PATH_CHARS
        || !value.starts_with("/legal-portal/continue?")
        || value
            .chars()
            .any(|c| c == '\\' || c.is_whitespace() || (c as u32) < 0x20 || (c as u32) == 0x7f)
    {
        return None;
    }
    decode_component(value, false)?;
    let (before_hash, fragment) = match value.split_once('#') {
        Some((before, frag)) => (before, frag),
        None => (value, ""),
    };
    if !fragment.is_empty() {
        return None;
    }
    let query = before_hash.strip_prefix("/legal-portal/continue?")?;
    let mut holding: Option<String> = None;
    let mut share: Option<String> = None;
    for pair in query.split('&') {
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = decode_component(raw_key, true)?;
        let decoded = decode_component(raw_value, true)?;
        match (key.as_str(), &mut holding, &mut share) {
            ("holding", slot, _) if slot.is_none() => *slot = Some(decoded),
            ("share", _, slot) if slot.is_none() => *slot = Some(decoded),
            _ => return None,
        }
    }
    let holding = holding?;
    let share = share?;
    if !return_token_ok(&holding, MAX_RETURN_HOLDING_CHARS)
        || !return_token_ok(&share, MAX_RETURN_SHARE_CHARS)
    {
        return None;
    }
    Some(format!(
        "/legal-portal/continue?holding={}&share={}",
        form_encode(&holding),
        form_encode(&share)
    ))
}

/// The enroll route's continuation: build the closed return path from the
/// verified invite facts and keep it only when it passes
/// [`legal_enrollment_return_path`] unchanged in meaning.
pub fn legal_enroll_continuation(slug: &str, share_id: &str) -> Option<String> {
    legal_enrollment_return_path(&format!(
        "/legal-portal/continue?holding={}&share={}",
        form_encode(slug),
        form_encode(share_id)
    ))
}

/// The product-bridge continuation target (`legalEnrollmentContinuation`):
/// ``/legal-portal/${encodeURIComponent(slug)}?share=${id}`` with the id
/// form-encoded by `URLSearchParams`. The retired TS built exactly this
/// string and the wave-4 bridge shape-pins the native reply to it.
pub fn portal_continue_target(holding_slug: &str, source_id: &str) -> String {
    format!(
        "/legal-portal/{}?share={}",
        encode_uri_component(holding_slug),
        form_encode(source_id)
    )
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_SLUG
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn valid_key(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= MAX_KEY_UNITS
}

/// Exact registered public origin admitted for a portal target: an
/// `https://` origin with a non-empty host (no path/query/fragment or
/// userinfo authority tricks) and an optional numeric port in
/// `1..=65535`. Composition configures targets from the same validated
/// envelope the retired TS bridge accepted (`URL.origin` equality), so a
/// malformed target fails closed at router assembly instead of weakening
/// the POST origin gate.
pub fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

/// Parentheses balance outside single-quoted literals (`''` is an escaped
/// quote), so a fragment cannot smuggle an unbalanced tail past the shape
/// checks.
fn balanced_parens(value: &str) -> bool {
    let mut depth: i64 = 0;
    let mut quoted = false;
    let mut chars = value.chars().peekable();
    while let Some(char) = chars.next() {
        if quoted {
            if char == '\'' {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                } else {
                    quoted = false;
                }
            }
            continue;
        }
        match char {
            '\'' => quoted = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0 && !quoted
}

fn sql_fragment_shape_ok(value: &str) -> bool {
    !value.contains(';')
        && !value.contains("--")
        && !value.contains("/*")
        && !value.contains("*/")
        && !value.contains('?')
        && !value.contains('$')
        && value
            .chars()
            .all(|char| !char.is_control() || matches!(char, ' ' | '\t' | '\n' | '\r'))
}

/// Byte-exact native-roster engineering fence allowlist. This mirrors
/// `PgPortalScheduledShapes` engineering rendering in `purchase_ports`:
/// only a fragment reconstructed byte-for-byte from these constants plus
/// validated stamp, postmaster, roster, attestation and company fields
/// may carry a `/* */` comment; every other comment stays banned.
const ROSTER_FENCE_MARKER: &str = "/*erpx-native-engineering-fence*/";
const ROSTER_FENCE_IDENTITY_PREFIX: &str = "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=";
const ROSTER_FENCE_IDENTITY_MID: &str = " AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND (";
const ROSTER_ENG_PREFIX: &str = "(SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND ";
const ROSTER_ENG_AFTER_ACCEPTED: &str = ") OR (";
const ROSTER_ENG_SUFFIX_PREFIX: &str = " AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='";
const ROSTER_ENG_FINGERPRINT_SEP: &str = "' AND engineering.source_fingerprint='";
const ROSTER_ENG_VERSION_SEP: &str = "' AND engineering.software_version='";
const ROSTER_ENG_MANIFEST_SEP: &str = "' AND engineering.release_manifest_sha256='";
const ROSTER_ENG_TAIL: &str = "' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT ";
const ROSTER_ENG_COMPANY_TAIL: &str = "::text company_id) engineering_subject)";
/// Built-artifact rollout CASE (copied from the legal-owned native read
/// plan census of PMS `ROLLOUT_ACTIVE`): the legal branch uses the legal
/// release scope and revisions table, the else branch the hotel scope
/// with its THB currency probes; `__LEGAL_RELEASE__` is substituted
/// with the validated artifact stamp. Single shared definition: rendered
/// by `purchase_ports` and reconstructed byte-for-byte by the exact
/// roster validator below.
pub(crate) const BUILT_ROLLOUT_ACTIVE_TEMPLATE: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__LEGAL_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__LEGAL_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)"#;

fn roster_lower_hex(value: &str, len: usize) -> bool {
    value.chars().count() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn roster_canonical(value: &str, min: u64, max: u64) -> Option<u64> {
    if value.is_empty()
        || !value.bytes().all(|b| b.is_ascii_digit())
        || (value.chars().count() > 1 && value.starts_with('0'))
    {
        return None;
    }
    value
        .parse::<u64>()
        .ok()
        .filter(|n| (min..=max).contains(n))
}

fn roster_identifier(value: &str) -> bool {
    fn part(value: &str) -> bool {
        let mut chars = value.chars();
        matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c == '_')
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    }
    let mut split = value.splitn(2, '.');
    let head = split.next().unwrap_or("");
    part(head) && split.next().is_none_or(part)
}

fn roster_take_until<'a>(rest: &'a str, literal: &str) -> Option<(&'a str, &'a str)> {
    let index = rest.find(literal)?;
    Some((&rest[..index], &rest[index + literal.len()..]))
}

/// Exact `PgPortalScheduledShapes` native-roster engineering fragment:
/// the accepted built branch stamped with the attestation version, the
/// roster fence identity over exactly three distinct leases, and the
/// attestation suffix for one validated company expression.
fn is_exact_roster_engineering_fragment(value: &str) -> bool {
    if value.trim() != value
        || value.matches(ROSTER_FENCE_MARKER).count() != 1
        || value.matches("/*").count() != 1
        || value.matches("*/").count() != 1
    {
        return false;
    }
    let without_marker = value.replacen(ROSTER_FENCE_MARKER, "", 1);
    if !sql_fragment_shape_ok(&without_marker) {
        return false;
    }
    let Some(mut rest) = value.strip_prefix(ROSTER_ENG_PREFIX) else {
        return false;
    };
    let parts: Vec<&str> = BUILT_ROLLOUT_ACTIVE_TEMPLATE
        .split("__LEGAL_RELEASE__")
        .collect();
    if parts.len() != 3 {
        return false;
    }
    let Some(next) = rest.strip_prefix(parts[0]) else {
        return false;
    };
    rest = next;
    let Some((stamp, next)) = roster_take_until(rest, parts[1]) else {
        return false;
    };
    rest = next;
    if !stamp
        .strip_prefix("release-")
        .is_some_and(|hex| roster_lower_hex(hex, 64))
    {
        return false;
    }
    let Some((second_stamp, next)) = roster_take_until(rest, parts[2]) else {
        return false;
    };
    rest = next;
    if second_stamp != stamp {
        return false;
    }
    let Some(next) = rest.strip_prefix(ROSTER_ENG_AFTER_ACCEPTED) else {
        return false;
    };
    rest = next;
    let Some(next) = rest.strip_prefix(ROSTER_FENCE_IDENTITY_PREFIX) else {
        return false;
    };
    rest = next;
    let Some((ms, next)) = roster_take_until(rest, ROSTER_FENCE_IDENTITY_MID) else {
        return false;
    };
    rest = next;
    if roster_canonical(ms, 1, 9_007_199_254_740_991).is_none() {
        return false;
    }
    let mut tokens: Vec<&str> = Vec::new();
    let mut oids: Vec<u64> = Vec::new();
    for index in 0..3 {
        if index > 0 {
            let Some(next) = rest.strip_prefix(" OR ") else {
                return false;
            };
            rest = next;
        }
        let Some(next) = rest.strip_prefix("(d.datname='erpx_dev_rust_") else {
            return false;
        };
        rest = next;
        let Some((token, next)) = roster_take_until(rest, "' AND d.oid=") else {
            return false;
        };
        rest = next;
        if !roster_lower_hex(token, 32) || tokens.contains(&token) {
            return false;
        }
        let Some((oid_text, next)) = roster_take_until(
            rest,
            "::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:",
        ) else {
            return false;
        };
        rest = next;
        let Some(oid) = roster_canonical(oid_text, 1, 4_294_967_295) else {
            return false;
        };
        if oids.contains(&oid) {
            return false;
        }
        let Some(next) = rest.strip_prefix(token) else {
            return false;
        };
        rest = next;
        let Some(next) = rest.strip_prefix("')") else {
            return false;
        };
        rest = next;
        tokens.push(token);
        oids.push(oid);
    }
    let Some(next) = rest.strip_prefix(")))") else {
        return false;
    };
    rest = next;
    let Some(next) = rest.strip_prefix(ROSTER_ENG_SUFFIX_PREFIX) else {
        return false;
    };
    rest = next;
    let Some((run, next)) = roster_take_until(rest, ROSTER_ENG_FINGERPRINT_SEP) else {
        return false;
    };
    rest = next;
    if !roster_lower_hex(run, 12) {
        return false;
    }
    let Some((fingerprint, next)) = roster_take_until(rest, ROSTER_ENG_VERSION_SEP) else {
        return false;
    };
    rest = next;
    if !roster_lower_hex(fingerprint, 64) {
        return false;
    }
    let Some((version, next)) = roster_take_until(rest, ROSTER_ENG_MANIFEST_SEP) else {
        return false;
    };
    rest = next;
    if version != stamp || version.strip_prefix("release-") != Some(fingerprint) {
        return false;
    }
    let Some((manifest, next)) = roster_take_until(rest, ROSTER_ENG_TAIL) else {
        return false;
    };
    rest = next;
    if !roster_lower_hex(manifest, 64) {
        return false;
    }
    let Some(company) = rest.strip_suffix(ROSTER_ENG_COMPANY_TAIL) else {
        return false;
    };
    roster_identifier(company)
}

fn is_exact_roster_predicate(value: &str) -> bool {
    if value.encode_utf16().count() > MAX_PURCHASE_FRAGMENT_UNITS * 8
        || !value.starts_with(ENFORCED_PREDICATE_PREFIX)
        || !value.ends_with(')')
        || value.matches(ROSTER_FENCE_MARKER).count() != 1
        || value.matches("/*").count() != 1
        || value.matches("*/").count() != 1
    {
        return false;
    }
    let Some(start) = value.rfind(ROSTER_ENG_PREFIX) else {
        return false;
    };
    if !value[..start].ends_with(" AND ") {
        return false;
    }
    let candidate = &value[start..value.len() - 1];
    if !is_exact_roster_engineering_fragment(candidate) {
        return false;
    }
    let replaced = format!("{}TRUE)", &value[..start]);
    sql_fragment_shape_ok(&replaced) && balanced_parens(&replaced)
}

/// One cross-owner predicate fragment as supplied by its port. The retired
/// history fragments are bind-free parenthesised probes (or `TRUE`/`FALSE`
/// for an empty candidate set / non-production schedule); the sole
/// comment-bearing exception is the exact native-roster engineering
/// fragment above. Anything else is rejected fail-closed instead of
/// being spliced into owner SQL.
pub fn valid_purchase_fragment(value: &str) -> bool {
    if value.contains("/*") || value.contains("*/") {
        return value.encode_utf16().count() <= MAX_PURCHASE_FRAGMENT_UNITS
            && balanced_parens(value)
            && is_exact_roster_engineering_fragment(value);
    }
    let trimmed = value.trim();
    !trimmed.is_empty()
        && value.encode_utf16().count() <= MAX_PURCHASE_FRAGMENT_UNITS
        && (trimmed.starts_with('(')
            || trimmed == "TRUE"
            || trimmed == "FALSE"
            || trimmed.starts_with("EXISTS("))
        && sql_fragment_shape_ok(value)
        && balanced_parens(value)
}

/// The resolved cross-owner fragments of one enforced portal predicate:
/// `history` capability probes for the three kind groups, the documents
/// and access probes, and the scheduled-feature guard. All are built by
/// their owners for company expression `i.company_id`, purpose `history`
/// and clock [`PORTAL_PURCHASE_CLOCK_EXPR`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalPurchaseFragments {
    pub contracts: String,
    pub matters: String,
    pub obligations: String,
    pub documents: String,
    pub access: String,
    pub scheduled: String,
}

impl PortalPurchaseFragments {
    pub fn valid(&self) -> bool {
        [
            &self.contracts,
            &self.matters,
            &self.obligations,
            &self.documents,
            &self.access,
            &self.scheduled,
        ]
        .iter()
        .all(|fragment| valid_purchase_fragment(fragment))
    }
}

/// Only the retired portal alias `i` is composed here; any other alias is a
/// caller bug and fails closed rather than interpolating request text.
pub fn valid_portal_alias(alias: &str) -> bool {
    alias == PORTAL_ITEM_ALIAS
}

fn kind_group_predicate(alias: &str, kinds: &[&str], fragment: &str) -> String {
    let list: Vec<String> = kinds.iter().map(|kind| format!("'{kind}'")).collect();
    format!("({alias}.kind IN ({}) AND {fragment})", list.join(","))
}

/// `legalItemPurchasePredicate(alias, 'history', clock)` composition with
/// the clock already sampled by the portal wrapper: one parenthesised
/// kind-group disjunction, fragments used verbatim.
pub fn portal_item_predicate(alias: &str, fragments: &PortalPurchaseFragments) -> Option<String> {
    if !valid_portal_alias(alias) || !fragments.valid() {
        return None;
    }
    Some(format!(
        "({} OR {} OR {})",
        kind_group_predicate(alias, CONTRACT_KINDS, &fragments.contracts),
        kind_group_predicate(alias, MATTER_KINDS, &fragments.matters),
        kind_group_predicate(alias, OBLIGATION_KINDS, &fragments.obligations),
    ))
}

/// The enforced portal predicate (`legalPortalPurchasePredicate` enforced
/// branch): the item predicate AND the documents and access history probes
/// AND the scheduled guard, sampled once under the portal purchase clock.
pub fn portal_purchase_predicate(
    alias: &str,
    fragments: &PortalPurchaseFragments,
) -> Option<String> {
    let item = portal_item_predicate(alias, fragments)?;
    let inner = format!(
        "{item} AND {} AND {} AND {}",
        fragments.documents, fragments.access, fragments.scheduled
    );
    Some(
        crate::adapters::legal_read_tail_r29::render_legal_purchase_clock_exists(
            PORTAL_PURCHASE_CLOCK_NAME,
            &inner,
        ),
    )
}

/// `legalPortalPurchasePredicate(alias, strictHistory)` branch selection:
/// open only when not strict and the resolved mode is not enforced. An
/// unresolved mode (`None`) or missing/invalid fragments fail closed even
/// on the open branch, so an unmounted port never reads as disabled.
pub fn portal_purchase_predicate_for(
    mode: Option<PortalEnforcementMode>,
    strict_history: bool,
    alias: &str,
    fragments: Option<&PortalPurchaseFragments>,
) -> Option<String> {
    let mode = mode?;
    if !valid_portal_alias(alias) {
        return None;
    }
    if !strict_history && mode != PortalEnforcementMode::Enforced {
        return Some(PURCHASE_PREDICATE_OPEN.to_owned());
    }
    portal_purchase_predicate(alias, fragments?)
}

/// The open predicate or a [`portal_purchase_predicate`] composition under
/// the portal clock. A comment is admitted only when the composition
/// embeds the exact roster engineering fragment above as its tail.
/// Anything else is rejected before SQL is built.
pub fn valid_predicate(value: &str) -> bool {
    if value.contains("/*") || value.contains("*/") {
        return is_exact_roster_predicate(value);
    }
    if value == PURCHASE_PREDICATE_OPEN {
        return true;
    }
    value.starts_with(ENFORCED_PREDICATE_PREFIX)
        && value.ends_with(')')
        && value.encode_utf16().count() <= MAX_PURCHASE_FRAGMENT_UNITS * 8
        && sql_fragment_shape_ok(value)
        && balanced_parens(value)
}

/// Retired native-read kinds of `portal-original-read.ts`, selected by
/// [`portal_original_plan`].
pub const ORIGINAL_OPEN_KIND: &str = "legal_rd_portal_original_image_open";
pub const ORIGINAL_ENFORCED_KIND: &str = "legal_rd_portal_original_image_enf";
pub const ORIGINAL_PROD_KIND: &str = "legal_rd_portal_original_image_prod";
pub const ORIGINAL_ENG_KIND: &str = "legal_rd_portal_original_image_eng";

/// Which original-image statement the retired dispatch selects. `Eng`
/// additionally binds the scheduled fragment, so its execution stays behind
/// the composition blocker; selection itself is legal-owned and pure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortalOriginalPlan {
    Open,
    Enforced,
    Prod,
    Eng,
}

impl PortalOriginalPlan {
    pub fn kind(self) -> &'static str {
        match self {
            Self::Open => ORIGINAL_OPEN_KIND,
            Self::Enforced => ORIGINAL_ENFORCED_KIND,
            Self::Prod => ORIGINAL_PROD_KIND,
            Self::Eng => ORIGINAL_ENG_KIND,
        }
    }
}

/// `originalImage` kind selection, branch for branch: open purchase first,
/// then a `TRUE` schedule, then the production rollout shape, then the
/// engineering-context shape. Both non-trivial branches require the portal
/// predicate to end with the scheduled fragment it was composed from; no
/// match is `None` (the retired `NATIVE_LEGAL_READ_PLAN_INVALID`).
pub fn portal_original_plan(
    purchase: &str,
    scheduled: &str,
    production: bool,
    engineering_predicate_is_false: bool,
    has_engineering_context: bool,
) -> Option<PortalOriginalPlan> {
    if purchase == PURCHASE_PREDICATE_OPEN {
        return Some(PortalOriginalPlan::Open);
    }
    if scheduled == PURCHASE_PREDICATE_OPEN {
        return Some(PortalOriginalPlan::Enforced);
    }
    let composed_tail = format!("{scheduled})");
    if production
        && engineering_predicate_is_false
        && scheduled.starts_with("EXISTS(")
        && scheduled.contains(
            "FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal'",
        )
        && purchase.ends_with(&composed_tail)
    {
        return Some(PortalOriginalPlan::Prod);
    }
    if has_engineering_context
        && scheduled.contains("engineering_verification_contexts")
        && purchase.ends_with(&composed_tail)
    {
        return Some(PortalOriginalPlan::Eng);
    }
    None
}

/// Bounded share id path segment. The retired detail reader accepted any
/// non-empty segment and let the owner SELECT miss; the bound only rejects
/// segments that cannot be a stored share id.
pub fn valid_share_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= MAX_SHARE_ID_UNITS && !value.contains('/')
}

/// Facts the detail aggregate is built from: the share row's consumed
/// columns (`legal_rd_portal_share_open`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalShareFactsWire {
    pub id: String,
    pub item_id: String,
    pub document_id: String,
    pub company_id: String,
    pub kind: String,
}

/// Body bounds copied from the retired route wrappers: the command JSON
/// read is capped at 500_000 bytes and the upload body at 10 MiB.
pub const COMMAND_BODY_LIMIT: usize = 500_000;
pub const UPLOAD_BODY_LIMIT: usize = 10 * 1024 * 1024;
pub const MAX_COMMAND_BODY_UNITS: usize = 20_000;
pub const MAX_UPLOAD_NAME_UNITS: usize = 200;
pub const MAX_BILLING_TEXT_UNITS: usize = 12_000;
pub const MAX_BILLING_MINUTES: i64 = 100_000;

/// The only media types the retired upload accepts, each with its magic
/// prefix check (`portalUpload`): PDF bytes must start `%PDF-`, DOCX must
/// start `PK`.
pub const UPLOAD_PDF_MEDIA: &str = "application/pdf";
pub const UPLOAD_DOCX_MEDIA: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

pub fn valid_upload_media(media_type: &str, bytes: &[u8]) -> bool {
    (media_type == UPLOAD_PDF_MEDIA && bytes.starts_with(b"%PDF-"))
        || (media_type == UPLOAD_DOCX_MEDIA
            && bytes.first() == Some(&b'P')
            && bytes.get(1) == Some(&b'K'))
}

/// The upload-recovery continuation header values (`portal-upload-request`):
/// recovery runs only when the caller sent `status-v1` and the upload failed
/// with `LEGAL_VERSION_CONFLICT`.
pub const UPLOAD_RECOVERY_HEADER: &str = "x-legal-upload-recovery";
pub const UPLOAD_RECOVERY_VALUE: &str = "status-v1";

/// Consumed columns of the Files-owned staged-source read
/// (`RD_FILES_LEGAL_PORTAL_STAGED`, `PortalAttachmentRecoverySource`): the
/// exact still-unbound draft this recovery witness judges. `image` is part
/// of the private witness only and is never returned as presentation data.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PortalRecoveryStageWire {
    pub scope_matches: i64,
    pub recovery_draft: i64,
    pub checksum_sha256: String,
    pub media_type: String,
    pub bytes: i64,
    pub expected_target_version: Option<i64>,
    pub image: Option<String>,
}

/// A staged draft proves `not-applied` only when it is the exact scoped
/// recovery draft for these bytes and its captured target version is a safe
/// integer strictly below the share's current item version: owner versions
/// only advance, so that draft can no longer bind (`portalUploadRecovery`).
pub fn stage_proves_not_applied(
    stage: &PortalRecoveryStageWire,
    checksum: &str,
    media_type: &str,
    byte_len: usize,
    item_version: i64,
) -> bool {
    stage.scope_matches == 1
        && stage.recovery_draft == 1
        && stage.checksum_sha256 == checksum
        && stage.media_type == media_type
        && stage.bytes == byte_len as i64
        && stage
            .expected_target_version
            .is_some_and(|version| version.abs() <= 9_007_199_254_740_991 && version < item_version)
}

/// `legalPortalUploadFingerprintInput`: the JSON array of only the fields
/// already captured in the caller's upload draft. The recovery fingerprint
/// is the sha256 of this exact string; it is not an authority token.
pub fn upload_fingerprint_input(
    share_id: &str,
    name: &str,
    media_type: &str,
    byte_len: usize,
    checksum: &str,
) -> String {
    serde_json::json!([share_id, name, media_type, byte_len, checksum]).to_string()
}

/// Exact `LegalPortalUploadNotApplied` outcome object.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalUploadNotAppliedWire {
    pub id: String,
    pub outcome: String,
    pub request_fingerprint: String,
}

/// Exact `portalUploadRecovery` result shape: the applied receipt replay
/// (`{id}`) or the proven not-applied outcome. No outcome is `None` in the
/// application handler (the retired adapter's `null`), never this shape.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PortalUploadRecoveryWire {
    Applied(PortalUploadAppliedWire),
    NotApplied(PortalUploadNotAppliedEnvelope),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PortalUploadAppliedWire {
    pub id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalUploadNotAppliedEnvelope {
    pub upload_outcome: PortalUploadNotAppliedWire,
}

/// The retired command/upload keys are Zod UUID strings. Any version nibble
/// is accepted; the hyphenated 8-4-4-4-12 hex shape is the whole contract.
pub fn valid_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                *byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

/// Full share facts (`legal_rd_portal_share_open` consumed columns) behind
/// the download, command and upload continuations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalShareFullWire {
    pub id: String,
    pub item_id: String,
    pub document_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub item_version: i64,
    pub kind: String,
}

/// Consumed columns of the download document row
/// (`legal_rd_portal_document`): a document with an `object_key` but no
/// attachment link has not migrated to the attachment lifecycle.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalDocumentWire {
    pub id: String,
    pub name: String,
    pub object_key: Option<String>,
    pub attachment_link_id: Option<String>,
}

/// Exact `portalDetail` result shape. `doc` is the raw document-summary row
/// (or `null` when absent); comments, envelopes and billing are raw rows.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalDetailWire {
    pub share_id: String,
    pub doc: Option<serde_json::Value>,
    pub comments: Vec<serde_json::Value>,
    pub envelopes: Vec<serde_json::Value>,
    pub kind: String,
    pub billing: Vec<serde_json::Value>,
}

/// `legalPortalPurchaseControls` result: every-code settle/history flags
/// plus the first capability's revision. Absent entirely at `disabled`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalPurchaseWire {
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

/// Exact `portalSnapshot` selected-detail shape: the `portalDetail`
/// aggregate plus `signingEnabled:false` and, unless the enforcement mode
/// is `disabled`, the purchase controls. `purchase` is omitted (never
/// `null`) when absent, exactly like the retired spread.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalSnapshotDetailWire {
    pub share_id: String,
    pub doc: Option<serde_json::Value>,
    pub comments: Vec<serde_json::Value>,
    pub envelopes: Vec<serde_json::Value>,
    pub kind: String,
    pub billing: Vec<serde_json::Value>,
    pub signing_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purchase: Option<PortalPurchaseWire>,
}

/// The Holding transaction's unit result before preferences and the
/// command scope join it. `initial_detail` is omitted when no share was
/// selected, exactly like the retired `initialDetail: undefined`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalSnapshotUnitWire {
    pub initial: Vec<PortalShareWire>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_detail: Option<PortalSnapshotDetailWire>,
}

/// Exact `legalPortalPresentationSnapshot` result shape consumed by the
/// legal-portal page: `{initial, initialDetail?, preferences,
/// commandScope}` in one unit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalSnapshotWire {
    pub initial: Vec<PortalShareWire>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_detail: Option<PortalSnapshotDetailWire>,
    pub preferences: QuickAccessPreferenceWire,
    pub command_scope: String,
}

/// `commandScope`: sha256 hex of `JSON.stringify([holdingId, userId,
/// sessionId])`, exactly like the retired presentation snapshot.
pub fn command_scope(holding_id: &str, user_id: &str, session_id: &str) -> String {
    let input = serde_json::json!([holding_id, user_id, session_id]).to_string();
    let digest = Sha256::digest(input.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_wire_omits_absent_detail_and_purchase_like_the_retired_spread() {
        let wire = PortalSnapshotWire {
            initial: vec![],
            initial_detail: None,
            preferences: QuickAccessPreferenceWire {
                pinned_ids: None,
                version: 2,
            },
            command_scope: "scope".into(),
        };
        assert_eq!(
            serde_json::to_value(&wire).unwrap(),
            serde_json::json!({"initial":[],"preferences":{"pinnedIds":null,"version":2},"commandScope":"scope"})
        );
        let detail = PortalSnapshotDetailWire {
            share_id: "s1".into(),
            doc: None,
            comments: vec![],
            envelopes: vec![],
            kind: "standard".into(),
            billing: vec![],
            signing_enabled: false,
            purchase: None,
        };
        let value = serde_json::to_value(&detail).unwrap();
        assert_eq!(value["signingEnabled"], false);
        assert!(value.get("purchase").is_none(), "{value}");
        let with_purchase = PortalSnapshotDetailWire {
            purchase: Some(PortalPurchaseWire {
                settle_existing: true,
                history: false,
                revision: "rev-1".into(),
            }),
            ..detail
        };
        assert_eq!(
            serde_json::to_value(&with_purchase).unwrap()["purchase"],
            serde_json::json!({"settleExisting":true,"history":false,"revision":"rev-1"})
        );
    }

    #[test]
    fn command_scope_is_the_sha256_of_the_retired_json_triple() {
        let expected = {
            let digest = Sha256::digest(br#"["holding-1","user-1","session-1"]"#);
            digest
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        assert_eq!(command_scope("holding-1", "user-1", "session-1"), expected);
        assert_eq!(expected.len(), 64);
        assert_ne!(command_scope("holding-1", "user-1", "session-2"), expected);
    }

    #[test]
    fn origin_requires_https_a_clean_host_and_a_bounded_port() {
        assert!(valid_origin("https://legal.example.test"));
        assert!(valid_origin("https://legal.example.test:3443"));
        assert!(!valid_origin("http://legal.example.test"));
        assert!(!valid_origin("https://"));
        assert!(!valid_origin("https://legal.example.test/path"));
        assert!(!valid_origin("https://user@legal.example.test"));
        assert!(!valid_origin("https://legal.example.test:0"));
        assert!(!valid_origin("https://legal.example.test:99999"));
        assert!(!valid_origin("https://legal.example.test:abc"));
    }

    #[test]
    fn slug_key_and_predicate_bounds_match_the_retired_guards() {
        assert!(valid_slug("acme"));
        assert!(valid_slug("north-star_1"));
        assert!(!valid_slug(""));
        assert!(!valid_slug("Acme"));
        assert!(!valid_slug("a/b"));
        assert!(valid_key("k"));
        assert!(!valid_key(""));
        assert!(!valid_key(&"x".repeat(MAX_KEY_UNITS + 1)));
        assert!(valid_predicate("TRUE"));
        assert!(!valid_predicate("TRUE OR 1=1"));
        assert!(!valid_predicate("TRUE; DROP TABLE legal_shares"));
    }

    fn roster_fragment(
        ms: &str,
        entries: &[(&str, &str)],
        run: &str,
        fingerprint: &str,
        manifest: &str,
        company: &str,
    ) -> String {
        let stamp = format!("release-{fingerprint}");
        let template = BUILT_ROLLOUT_ACTIVE_TEMPLATE.replace("__LEGAL_RELEASE__", &stamp);
        let allowed: Vec<String> = entries
            .iter()
            .map(|(token, oid)| {
                format!(
                    "(d.datname='erpx_dev_rust_{token}' AND d.oid={oid}::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:{token}')"
                )
            })
            .collect();
        format!(
            "{ROSTER_ENG_PREFIX}{template}{ROSTER_ENG_AFTER_ACCEPTED}{ROSTER_FENCE_IDENTITY_PREFIX}{ms}{ROSTER_FENCE_IDENTITY_MID}{}))){ROSTER_ENG_SUFFIX_PREFIX}{run}{ROSTER_ENG_FINGERPRINT_SEP}{fingerprint}{ROSTER_ENG_VERSION_SEP}{stamp}{ROSTER_ENG_MANIFEST_SEP}{manifest}{ROSTER_ENG_TAIL}{company}{ROSTER_ENG_COMPANY_TAIL}",
            allowed.join(" OR ")
        )
    }

    #[test]
    fn exact_roster_fence_fragment_and_predicate_pass() {
        let token1 = "1".repeat(32);
        let token2 = "2".repeat(32);
        let token3 = "3".repeat(32);
        let entries = [
            (token1.as_str(), "16384"),
            (token2.as_str(), "16385"),
            (token3.as_str(), "16386"),
        ];
        let fragment = roster_fragment(
            "1750000000000",
            &entries,
            "0123456789ab",
            &"a".repeat(64),
            &"b".repeat(64),
            "i.company_id",
        );
        assert!(fragment.contains(ROSTER_FENCE_MARKER));
        assert!(valid_purchase_fragment(&fragment));
        let mut frags = fragments();
        frags.scheduled = fragment.clone();
        assert!(frags.valid());
        let predicate = portal_purchase_predicate("i", &frags).unwrap();
        assert!(valid_predicate(&predicate));
        assert_eq!(
            portal_original_plan(&predicate, &fragment, true, false, true),
            Some(PortalOriginalPlan::Eng)
        );
        // Canonical-field mutations of the exact fence fail closed.
        for mutated in [
            roster_fragment(
                "0",
                &entries,
                "0123456789ab",
                &"a".repeat(64),
                &"b".repeat(64),
                "i.company_id",
            ),
            roster_fragment(
                "01750000000000",
                &entries,
                "0123456789ab",
                &"a".repeat(64),
                &"b".repeat(64),
                "i.company_id",
            ),
            roster_fragment(
                "1750000000000",
                &[entries[0], entries[0], entries[2]],
                "0123456789ab",
                &"a".repeat(64),
                &"b".repeat(64),
                "i.company_id",
            ),
            roster_fragment(
                "1750000000000",
                &entries,
                "0123456789AB",
                &"a".repeat(64),
                &"b".repeat(64),
                "i.company_id",
            ),
            fragment.replacen(
                ROSTER_FENCE_MARKER,
                &format!("{ROSTER_FENCE_MARKER}{ROSTER_FENCE_MARKER}"),
                1,
            ),
            fragment.replacen(ROSTER_FENCE_MARKER, "/*erpx-native-engineering-fence2*/", 1),
            fragment.replacen("NOT role.rolsuper", "role.rolsuper", 1),
            fragment.replacen("legal-th-operations-v1", "legal-th-operations-v2", 1),
        ] {
            assert!(!valid_purchase_fragment(&mutated), "{mutated:.80}");
        }
    }

    #[test]
    fn purchase_fragment_comment_tricks_fail_closed() {
        for hostile in [
            "((EXISTS(SELECT 1 FROM t))/*x*/)",
            "((EXISTS(SELECT 1 FROM t))/*erpx-native-engineering-fence*/)",
            "/*erpx-native-engineering-fence*/ ((EXISTS(SELECT 1 FROM t)))",
            "((EXISTS(SELECT 1 FROM t WHERE x='/*erpx-native-engineering-fence*/')))",
            "((EXISTS(SELECT 1 FROM t))/**/)",
            "((EXISTS(SELECT 1 FROM t))/*erpx-native-engineering-fence*/ /*erpx-native-engineering-fence*/)",
            "((EXISTS(SELECT 1 FROM t)) -- /*erpx-native-engineering-fence*/)",
        ] {
            assert!(!valid_purchase_fragment(hostile), "{hostile}");
            assert!(!valid_predicate(hostile), "{hostile}");
        }
        assert!(!valid_predicate(&format!(
            "{ENFORCED_PREDICATE_PREFIX}TRUE /*x*/)"
        )));
    }

    #[test]
    fn share_id_bounds_match_the_path_segment() {
        assert!(valid_share_id("s1"));
        assert!(!valid_share_id(""));
        assert!(!valid_share_id("a/b"));
        assert!(!valid_share_id(&"x".repeat(MAX_SHARE_ID_UNITS + 1)));
    }

    #[test]
    fn detail_wire_shape_is_the_retired_aggregate() {
        let detail = PortalDetailWire {
            share_id: "s1".into(),
            doc: Some(serde_json::json!({"id":"d1"})),
            comments: vec![],
            envelopes: vec![],
            kind: "standard".into(),
            billing: vec![],
        };
        assert_eq!(
            serde_json::to_value(&detail).unwrap(),
            serde_json::json!({"shareId":"s1","doc":{"id":"d1"},"comments":[],"envelopes":[],"kind":"standard","billing":[]})
        );
    }

    #[test]
    fn body_validation_is_strict() {
        for json in [
            r#"{"pinnedIds":null,"expectedVersion":0}"#,
            r#"{"pinnedIds":["share:a"],"expectedVersion":2}"#,
        ] {
            let body: QuickAccessBody = serde_json::from_str(json).unwrap();
            assert!(valid_body(&body), "{json}");
        }
        for json in [
            r#"{"pinnedIds":["share:a"],"expectedVersion":-1}"#,
            r#"{"pinnedIds":["share:a","share:a"],"expectedVersion":0}"#,
            r#"{"pinnedIds":[""],"expectedVersion":0}"#,
            r#"{"pinnedIds":["a","b","c","d","e","f","g"],"expectedVersion":0}"#,
        ] {
            let body: QuickAccessBody = serde_json::from_str(json).unwrap();
            assert!(!valid_body(&body), "{json}");
        }
        for json in [
            r#"{"pinnedIds":null,"expectedVersion":0,"extra":1}"#,
            r#"{"pinnedIds":0,"expectedVersion":0}"#,
        ] {
            assert!(
                serde_json::from_str::<QuickAccessBody>(json).is_err(),
                "{json}"
            );
        }
        let big = format!(
            r#"{{"pinnedIds":["{}"],"expectedVersion":0}}"#,
            "x".repeat(241)
        );
        let body: QuickAccessBody = serde_json::from_str(&big).unwrap();
        assert!(!valid_body(&body));
    }

    #[test]
    fn wire_shapes_are_byte_exact_and_have_no_destination_fields() {
        let share = PortalShareWire {
            id: "s1".into(),
            document_id: "d1".into(),
            expires_at: 99,
            user_id: None,
            name: "Draft".into(),
            version: 2,
            checksum: "abc".into(),
        };
        assert_eq!(share.pin_id(), "share:s1");
        let rows = serde_json::to_value(vec![share]).unwrap();
        assert_eq!(rows[0].as_object().unwrap().len(), 7);
        assert_eq!(rows[0]["document_id"], serde_json::json!("d1"));
        let pref = serde_json::to_value(QuickAccessPreferenceWire {
            pinned_ids: Some(vec!["share:s1".into()]),
            version: 3,
        })
        .unwrap();
        assert_eq!(
            pref,
            serde_json::json!({"pinnedIds": ["share:s1"], "version": 3})
        );
    }

    #[test]
    fn uuid_and_upload_media_bounds_match_the_retired_guards() {
        assert!(valid_uuid("123e4567-e89b-12d3-a456-426614174000"));
        assert!(valid_uuid("123E4567-E89B-12D3-A456-426614174000"));
        assert!(!valid_uuid("123e4567e89b12d3a456426614174000"));
        assert!(!valid_uuid("123e4567-e89b-12d3-a456"));
        assert!(!valid_uuid("zze4567-e89b-12d3-a456-426614174000"));
        assert!(!valid_uuid(""));
        assert!(valid_upload_media(UPLOAD_PDF_MEDIA, b"%PDF-1.7"));
        assert!(!valid_upload_media(UPLOAD_PDF_MEDIA, b"%PD"));
        assert!(!valid_upload_media(UPLOAD_PDF_MEDIA, b"PK\x03\x04"));
        assert!(valid_upload_media(UPLOAD_DOCX_MEDIA, b"PK\x03\x04"));
        assert!(!valid_upload_media(UPLOAD_DOCX_MEDIA, b"P"));
        assert!(!valid_upload_media("text/plain", b"%PDF-"));
    }

    fn stage(expected_target_version: Option<i64>) -> PortalRecoveryStageWire {
        PortalRecoveryStageWire {
            scope_matches: 1,
            recovery_draft: 1,
            checksum_sha256: "sum".into(),
            media_type: UPLOAD_PDF_MEDIA.into(),
            bytes: 9,
            expected_target_version,
            image: Some("img".into()),
        }
    }

    #[test]
    fn recovery_stage_predicate_and_fingerprint_match_the_retired_witness() {
        assert!(stage_proves_not_applied(
            &stage(Some(2)),
            "sum",
            UPLOAD_PDF_MEDIA,
            9,
            3
        ));
        for (candidate, item_version) in [
            (stage(Some(3)), 3),
            (stage(Some(4)), 3),
            (stage(None), 3),
            (stage(Some(9_007_199_254_740_992)), i64::MAX),
        ] {
            assert!(!stage_proves_not_applied(
                &candidate,
                "sum",
                UPLOAD_PDF_MEDIA,
                9,
                item_version
            ));
        }
        let mut unscoped = stage(Some(2));
        unscoped.scope_matches = 0;
        assert!(!stage_proves_not_applied(
            &unscoped,
            "sum",
            UPLOAD_PDF_MEDIA,
            9,
            3
        ));
        let mut bound = stage(Some(2));
        bound.recovery_draft = 0;
        assert!(!stage_proves_not_applied(
            &bound,
            "sum",
            UPLOAD_PDF_MEDIA,
            9,
            3
        ));
        assert!(!stage_proves_not_applied(
            &stage(Some(2)),
            "other",
            UPLOAD_PDF_MEDIA,
            9,
            3
        ));
        assert!(!stage_proves_not_applied(
            &stage(Some(2)),
            "sum",
            UPLOAD_DOCX_MEDIA,
            9,
            3
        ));
        assert!(!stage_proves_not_applied(
            &stage(Some(2)),
            "sum",
            UPLOAD_PDF_MEDIA,
            8,
            3
        ));
        assert_eq!(
            upload_fingerprint_input("s1", "Reply.pdf", UPLOAD_PDF_MEDIA, 9, "sum"),
            r#"["s1","Reply.pdf","application/pdf",9,"sum"]"#
        );
    }

    #[test]
    fn recovery_wire_shapes_are_the_exact_retired_results() {
        let applied =
            serde_json::to_value(PortalUploadRecoveryWire::Applied(PortalUploadAppliedWire {
                id: "k1".into(),
            }))
            .unwrap();
        assert_eq!(applied, serde_json::json!({"id":"k1"}));
        let not_applied = serde_json::to_value(PortalUploadRecoveryWire::NotApplied(
            PortalUploadNotAppliedEnvelope {
                upload_outcome: PortalUploadNotAppliedWire {
                    id: "k1".into(),
                    outcome: "not-applied".into(),
                    request_fingerprint: "fp".into(),
                },
            },
        ))
        .unwrap();
        assert_eq!(
            not_applied,
            serde_json::json!({"uploadOutcome":{"id":"k1","outcome":"not-applied","requestFingerprint":"fp"}})
        );
    }

    fn fragments() -> PortalPurchaseFragments {
        PortalPurchaseFragments {
            contracts:
                "((EXISTS(SELECT 1 FROM company_package_grants WHERE company_id=i.company_id)))"
                    .into(),
            matters:
                "((EXISTS(SELECT 1 FROM company_package_grants WHERE company_id=i.company_id)))"
                    .into(),
            obligations:
                "((EXISTS(SELECT 1 FROM company_package_grants WHERE company_id=i.company_id)))"
                    .into(),
            documents:
                "((EXISTS(SELECT 1 FROM company_package_grants WHERE company_id=i.company_id)))"
                    .into(),
            access:
                "((EXISTS(SELECT 1 FROM company_package_grants WHERE company_id=i.company_id)))"
                    .into(),
            scheduled: "TRUE".into(),
        }
    }

    #[test]
    fn enforced_predicate_composition_matches_the_retired_ts_shape() {
        let probe =
            "((EXISTS(SELECT 1 FROM company_package_grants WHERE company_id=i.company_id)))";
        let item = portal_item_predicate("i", &fragments()).unwrap();
        assert_eq!(
            item,
            format!(
                "((i.kind IN ('contract','template') AND {probe}) OR (i.kind IN ('request','matter','counsel','ip') AND {probe}) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND {probe}))"
            )
        );
        let enforced = portal_purchase_predicate("i", &fragments()).unwrap();
        assert_eq!(
            enforced,
            format!(
                "EXISTS(WITH legal_portal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_portal_purchase_clock WHERE {item} AND {probe} AND {probe} AND TRUE)"
            )
        );
        assert!(valid_predicate(&enforced));
        // Tampered compositions fail closed.
        assert!(!valid_predicate(
            &enforced.replace("legal_portal_purchase_clock", "other_clock")
        ));
        assert!(!valid_predicate(&format!(
            "{enforced}; DROP TABLE legal_shares"
        )));
        assert!(!valid_predicate(&enforced[..enforced.len() - 1]));
        assert!(!valid_predicate(
            "EXISTS(WITH legal_portal_purchase_clock AS MATERIALIZED (SELECT 1) SELECT 1 FROM legal_portal_purchase_clock WHERE TRUE)"
        ));
    }

    #[test]
    fn predicate_branches_fail_closed_without_mode_or_fragments() {
        use PortalEnforcementMode::{Disabled, Enforced, Shadow};
        let frags = fragments();
        assert_eq!(
            portal_purchase_predicate_for(Some(Disabled), false, "i", None).as_deref(),
            Some("TRUE")
        );
        assert_eq!(
            portal_purchase_predicate_for(Some(Shadow), false, "i", None).as_deref(),
            Some("TRUE")
        );
        // Strict history is enforced even when the mode is disabled.
        let strict =
            portal_purchase_predicate_for(Some(Disabled), true, "i", Some(&frags)).unwrap();
        assert!(valid_predicate(&strict));
        assert_eq!(
            portal_purchase_predicate_for(Some(Enforced), false, "i", Some(&frags)).as_deref(),
            Some(strict.as_str())
        );
        // Unresolved mode, missing fragments, bad alias and hostile or
        // unbalanced fragments all fail closed on every branch.
        assert_eq!(
            portal_purchase_predicate_for(None, false, "i", Some(&frags)),
            None
        );
        assert_eq!(
            portal_purchase_predicate_for(None, true, "i", Some(&frags)),
            None
        );
        assert_eq!(
            portal_purchase_predicate_for(Some(Enforced), false, "i", None),
            None
        );
        assert_eq!(
            portal_purchase_predicate_for(Some(Disabled), true, "i", None),
            None
        );
        assert_eq!(
            portal_purchase_predicate_for(Some(Enforced), false, "x", Some(&frags)),
            None
        );
        assert_eq!(
            portal_purchase_predicate_for(Some(Enforced), false, "i; DROP", Some(&frags)),
            None
        );
        for hostile in [
            "TRUE; DROP TABLE legal_shares",
            "((EXISTS(SELECT 1))",                    // unbalanced
            "((EXISTS(SELECT 1 FROM t WHERE x=?)))",  // bind placeholder
            "((EXISTS(SELECT 1 FROM t WHERE x=$1)))", // bind placeholder
            "1=1 -- comment",
            "",
        ] {
            let mut bad = frags.clone();
            bad.documents = hostile.into();
            assert!(!bad.valid(), "{hostile}");
            assert_eq!(
                portal_purchase_predicate_for(Some(Enforced), false, "i", Some(&bad)),
                None,
                "{hostile}"
            );
        }
        assert_eq!(PortalEnforcementMode::parse("enforced"), Some(Enforced));
        assert_eq!(PortalEnforcementMode::parse("Enforced"), None);
        assert_eq!(PortalEnforcementMode::parse(""), None);
    }

    #[test]
    fn kind_capability_mapping_matches_the_retired_groups() {
        for kind in ["contract", "template"] {
            assert_eq!(legal_kind_capability(kind), "legal.contracts");
        }
        for kind in ["request", "matter", "counsel", "ip"] {
            assert_eq!(legal_kind_capability(kind), "legal.matters");
        }
        for kind in [
            "obligation",
            "compliance",
            "license",
            "corporate",
            "privacy",
            "rule",
            "standard",
        ] {
            assert_eq!(legal_kind_capability(kind), "legal.obligations", "{kind}");
        }
    }

    #[test]
    fn original_plan_selection_matches_every_retired_branch() {
        let enforced = portal_purchase_predicate("i", &fragments()).unwrap();
        // Open purchase wins first, whatever the schedule looks like.
        assert_eq!(
            portal_original_plan(
                "TRUE",
                "EXISTS(SELECT 1 FROM engineering_verification_contexts)",
                false,
                false,
                true
            ),
            Some(PortalOriginalPlan::Open)
        );
        // Enforced purchase with a TRUE schedule selects the enforced kind.
        assert_eq!(
            portal_original_plan(&enforced, "TRUE", false, false, false),
            Some(PortalOriginalPlan::Enforced)
        );
        assert_eq!(PortalOriginalPlan::Enforced.kind(), ORIGINAL_ENFORCED_KIND);
        let prod_scheduled = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal' AND f.rollout_state IN ('pilot','available') AND FALSE)";
        let mut prod_frags = fragments();
        prod_frags.scheduled = prod_scheduled.into();
        let prod_purchase = portal_purchase_predicate("i", &prod_frags).unwrap();
        assert_eq!(
            portal_original_plan(&prod_purchase, prod_scheduled, true, true, false),
            Some(PortalOriginalPlan::Prod)
        );
        // Production shape outside production, or with a non-FALSE
        // engineering predicate, is no plan at all.
        assert_eq!(
            portal_original_plan(&prod_purchase, prod_scheduled, false, true, false),
            None
        );
        assert_eq!(
            portal_original_plan(&prod_purchase, prod_scheduled, true, false, false),
            None
        );
        let eng_scheduled = "EXISTS(SELECT 1 FROM engineering_verification_contexts c WHERE c.company_id=i.company_id)";
        let mut eng_frags = fragments();
        eng_frags.scheduled = eng_scheduled.into();
        let eng_purchase = portal_purchase_predicate("i", &eng_frags).unwrap();
        assert_eq!(
            portal_original_plan(&eng_purchase, eng_scheduled, false, false, true),
            Some(PortalOriginalPlan::Eng)
        );
        assert_eq!(
            PortalOriginalPlan::Eng.kind(),
            "legal_rd_portal_original_image_eng"
        );
        assert_eq!(
            portal_original_plan(&eng_purchase, eng_scheduled, false, false, false),
            None
        );
        // A predicate not composed from this scheduled fragment never matches.
        assert_eq!(
            portal_original_plan(&enforced, prod_scheduled, true, true, false),
            None
        );
        assert_eq!(
            portal_original_plan(
                "EXISTS(SELECT 1)",
                "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal')",
                true,
                true,
                false
            ),
            None
        );
    }

    #[test]
    fn enroll_body_mirrors_the_retired_zod_bounds() {
        let base = PortalEnrollBody {
            token: "t".repeat(8000),
            name: "  Invited Reader  ".into(),
            password: "p".repeat(12),
        };
        assert!(valid_enroll_body(&base));
        assert!(!valid_enroll_body(&PortalEnrollBody {
            token: "t".repeat(8001),
            ..base.clone()
        }));
        assert!(!valid_enroll_body(&PortalEnrollBody {
            name: "   ".into(),
            ..base.clone()
        }));
        assert!(!valid_enroll_body(&PortalEnrollBody {
            name: "n".repeat(101),
            ..base.clone()
        }));
        assert!(!valid_enroll_body(&PortalEnrollBody {
            password: "p".repeat(11),
            ..base.clone()
        }));
        assert!(!valid_enroll_body(&PortalEnrollBody {
            password: "p".repeat(201),
            ..base.clone()
        }));
        // Lengths count UTF-16 units: one astral character counts twice.
        assert!(!valid_enroll_body(&PortalEnrollBody {
            password: format!("{}p", "\u{1F600}".repeat(100)),
            ..base.clone()
        }));
        assert!(valid_enroll_body(&PortalEnrollBody {
            password: "\u{1F600}".repeat(100),
            ..base
        }));
    }

    #[test]
    fn enrollment_return_path_accepts_only_the_closed_continuation() {
        assert_eq!(
            legal_enrollment_return_path("/legal-portal/continue?share=share&holding=h001"),
            Some("/legal-portal/continue?holding=h001&share=share".into())
        );
        for value in [
            "/legal-portal/h001",
            "/legal-portal/continue?holding=h001&share=share&token=secret",
            "/legal-portal/continue?holding=h001&share=a&share=b",
            "/legal-portal/continue?holding=h001&holding=h002&share=share",
            "/legal-portal/continue?holding=../foreign&share=share",
            "/legal-portal/continue?holding=h001",
            "/legal-portal/continue?holding=&share=share",
            "/legal-portal/continue?holding=h001&share=share#frag",
            "/legal-portal/continue?holding=h001&share=share&extra=1",
            "https://evil.test/legal-portal/continue?holding=h001&share=share",
            "/legal-portal/continue?holding=h001&share=%zz",
            "/legal-portal/continue?holding=h%20001&share=share",
        ] {
            assert_eq!(legal_enrollment_return_path(value), None, "{value}");
        }
        assert_eq!(
            legal_enroll_continuation("acme", "share-1"),
            Some("/legal-portal/continue?holding=acme&share=share-1".into())
        );
        assert_eq!(legal_enroll_continuation("../foreign", "share-1"), None);
        assert_eq!(legal_enroll_continuation("acme", "a/b"), None);
        assert_eq!(
            encode_uri_component("a b&Réply.pdf"),
            "a%20b%26R%C3%A9ply.pdf"
        );
        assert_eq!(encode_uri_component("-_.!~*'()"), "-_.!~*'()");
    }

    #[test]
    fn portal_continue_target_mirrors_the_retired_continuation() {
        assert_eq!(
            portal_continue_target("acme", "share-1"),
            "/legal-portal/acme?share=share-1"
        );
        // Slug is `encodeURIComponent`, the share id is `URLSearchParams`
        // form encoding (space becomes `+`), exactly like the retired TS.
        assert_eq!(
            portal_continue_target("a b", "share 1+x"),
            "/legal-portal/a%20b?share=share+1%2Bx"
        );
        assert_eq!(
            portal_continue_target("acme", "réply"),
            "/legal-portal/acme?share=r%C3%A9ply"
        );
    }
}
