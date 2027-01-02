//! Pure Account-switcher backend facts mirrored from the retired TypeScript
//! adapter legs in `account-switcher.ts` (`target:26`, `workspaces:30`,
//! `roles:43`) and the identity workspace-target rules
//! (`product-workspace.ts`, `admin-workspace.ts` domain modules).
//!
//! Ownership split: Work Projection owns holding-scope parsing, safe return
//! paths, launcher-choice mapping and role-option mapping. Identity owns
//! grants, page-allow policy and session authority; composition supplies
//! those policy facts (shell/page predicates, product labels, raw choices)
//! through the adapter ports in `account_switcher_backend`. Nothing here
//! reads a session, a catalogue or a database.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwitcherUser {
    pub id: String,
    pub name: String,
    pub email: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SwitcherWorkspaceKind {
    Work,
    Admin,
    Front,
}

impl SwitcherWorkspaceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Work => "work",
            Self::Admin => "admin",
            Self::Front => "front",
        }
    }
}

/// One mapped launcher choice, as built by TS `workspaces()` (`:30-37`).
/// `holding`/`company`/`workspace`/`branch`/`scope` are the structured
/// launcher fields the TS `ProductLaunchChoice` carried; `purchase_purpose`
/// and `source_record` are product-only (`None`/`false` for admin).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwitcherWorkspace {
    pub key: String,
    pub label: String,
    pub kind: SwitcherWorkspaceKind,
    pub holding: String,
    pub company: String,
    pub workspace: String,
    pub branch: Option<String>,
    pub scope: HoldingWorkspaceScope,
    pub purchase_purpose: Option<String>,
    pub source_record: bool,
    pub management: bool,
    pub product_id: String,
    pub company_id: String,
    pub target: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SwitcherRoleVersion {
    Number(i64),
    Text(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwitcherRole {
    pub id: String,
    pub label: String,
    pub version: SwitcherRoleVersion,
    pub selected: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwitcherRoles {
    pub roles: Vec<SwitcherRole>,
    pub revision: i64,
}

/// Front daily-workspace scope parsed by TS `frontParts()` (`:38-42`).
/// `company_id` is the workspace Company the TS leg read from the matched
/// launcher choice (`workspace.companyId`); without it the Front role port
/// cannot resolve the Company inside the Holding unit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontRoleScope {
    pub holding: String,
    pub app: String,
    pub location: String,
    pub company_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderChoice {
    pub id: String,
    pub label: String,
    pub version: String,
}

/// Provider switcher seed read by `providerSwitcherStore(request).read()`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderContext {
    pub account_key: String,
    pub context_key: String,
    pub selected_id: String,
    pub revision: i64,
    pub choices: Vec<ProviderChoice>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwitcherPageAccess {
    pub target: Option<String>,
    pub choose_role: String,
}

pub fn invalid_workspace() -> BusinessError {
    BusinessError::invalid("INVALID_WORKSPACE", "Select an authorized workspace.")
}

fn hex_value(byte: u8) -> Option<u8> {
    (byte as char).to_digit(16).map(|value| value as u8)
}

/// Strict percent-decoding (`decodeURIComponent`): `+` stays literal, a bad
/// escape or non-UTF-8 result is `None`.
pub fn percent_decode_strict(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let high = hex_value(*bytes.get(index + 1)?)?;
                let low = hex_value(*bytes.get(index + 2)?)?;
                decoded.push(high * 16 + low);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).ok()
}

/// Lenient query decoding like `URLSearchParams.get` (`+` is a space).
pub fn percent_decode_lossy(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                match (hex_value(bytes[index + 1]), hex_value(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        decoded.push(high * 16 + low);
                        index += 3;
                    }
                    _ => {
                        decoded.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// First value wins, like `URLSearchParams.get`.
pub fn query_param_first(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode_lossy(name) == key {
            return Some(percent_decode_lossy(value));
        }
    }
    None
}

/// Ordered query pairs, decoded, like `URLSearchParams` iteration.
pub fn query_pairs(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode_lossy(name), percent_decode_lossy(value))
        })
        .collect()
}

/// `application/x-www-form-urlencoded` encoding, as `URLSearchParams` emits.
pub fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                encoded.push(byte as char)
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// `encodeURIComponent` encoding for one path segment.
pub fn component_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => encoded.push(byte as char),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// Path-plus-query portion of an absolute URL or a root-relative reference.
pub fn path_and_query(reference: &str) -> String {
    let without_fragment = reference.split('#').next().unwrap_or_default();
    let after_scheme = match without_fragment.split_once("://") {
        Some((scheme, rest))
            if !scheme.is_empty()
                && scheme.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.')
                }) =>
        {
            rest
        }
        _ => without_fragment,
    };
    match after_scheme.find('/') {
        Some(index) => after_scheme[index..].to_owned(),
        None => match after_scheme.split_once('?') {
            Some((_, query)) => format!("/?{query}"),
            None => "/".to_owned(),
        },
    }
}

/// `(pathname, search-without-?)` of a path-plus-query reference.
pub fn split_path_query(reference: &str) -> (String, String) {
    let corrected = path_and_query(reference);
    match corrected.split_once('?') {
        Some((pathname, search)) => (pathname.to_owned(), search.to_owned()),
        None => (corrected, String::new()),
    }
}

fn with_search(pathname: &str, search: &str) -> String {
    if search.is_empty() {
        pathname.to_owned()
    } else {
        format!("{pathname}?{search}")
    }
}

/// TS `target(href)` (`account-switcher.ts:26`): unwrap one `/launch` or
/// `/admin/launch` hop to its `next`, else the inner path plus search.
pub fn launch_target(href: &str) -> String {
    let (_, outer_search) = split_path_query(href);
    let next = query_param_first(&outer_search, "next").unwrap_or_else(|| "/".into());
    let inner = if next.starts_with('/') || next.contains("://") {
        next
    } else {
        format!("/{next}")
    };
    let (pathname, search) = split_path_query(&inner);
    if pathname == "/launch" || pathname == "/admin/launch" {
        query_param_first(&search, "next").unwrap_or_else(|| "/".into())
    } else {
        with_search(&pathname, &search)
    }
}

/// Unwrap nested `next` parameters up to depth 3, mirroring
/// `configuredProductHandoff` (`product-hosts.ts:58-60`).
pub fn unwrap_launch_next(next: &str) -> String {
    let (_, search) = split_path_query(next);
    let mut target = query_param_first(&search, "next").unwrap_or_else(|| next.to_owned());
    for _ in 0..3 {
        let (_, inner_search) = split_path_query(&target);
        match query_param_first(&inner_search, "next") {
            Some(inner) => target = inner,
            None => break,
        }
    }
    target
}

fn has_forbidden_encoded_separator(pathname: &str) -> bool {
    let bytes = pathname.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
            {
                let decoded = high * 16 + low;
                if decoded == 0x2f || decoded == 0x5c || decoded <= 0x1f {
                    return true;
                }
                index += 3;
                continue;
            }
        index += 1;
    }
    false
}

/// Identity `safeReturnPath`: only holding/platform application pages may be
/// return destinations; encoded separators and controls are rejected.
/// Dot-segment normalization of the WHATWG URL parser is not reproduced;
/// callers pass launcher-generated targets, and page policy revalidates.
pub fn safe_return_path(value: Option<&str>) -> Option<String> {
    let value = value?;
    if value.chars().count() > 2000 || value.chars().any(|ch| (ch as u32) <= 0x20) {
        return None;
    }
    if !value.starts_with("/holdings/") && !value.starts_with("/platform/") {
        return None;
    }
    let pathname = value.split(['?', '#']).next().unwrap_or_default();
    if pathname.contains('\\') || has_forbidden_encoded_separator(pathname) {
        return None;
    }
    let mut segments = pathname.split('/');
    let _empty = segments.next();
    let section = segments.next()?;
    if section.is_empty() {
        return None;
    }
    let slug = segments.next()?;
    if slug.is_empty() {
        return None;
    }
    Some(value.to_owned())
}

/// Contracts `safeProductReturnPath`: a navigation hint only, defaulting to
/// `/`. Callback credentials are stripped and SSO/API entry paths refused.
pub fn safe_product_return_path(value: Option<&str>) -> String {
    let Some(value) = value else {
        return "/".into();
    };
    if value.is_empty()
        || value.chars().count() > 4096
        || !value.starts_with('/')
        || value.starts_with("//")
        || value
            .chars()
            .any(|ch| ch == '\\' || ch.is_whitespace() || (ch as u32) <= 0x1f || ch as u32 == 0x7f)
    {
        return "/".into();
    }
    let Some(decoded) = percent_decode_strict(value) else {
        return "/".into();
    };
    if decoded.starts_with("//")
        || decoded
            .chars()
            .any(|ch| ch == '\\' || (ch as u32) <= 0x1f || ch as u32 == 0x7f)
    {
        return "/".into();
    }
    let (raw_pathname, raw_search) = split_path_query(value);
    let decoded_pathname = percent_decode_strict(&raw_pathname).unwrap_or_default();
    for blocked in ["sso", "api/auth", "login", "product-entry"] {
        let prefix = format!("/{blocked}");
        if decoded_pathname == prefix || decoded_pathname.starts_with(&format!("{prefix}/")) {
            return "/".into();
        }
    }
    let kept: Vec<String> = raw_search
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let name = pair.split('=').next().unwrap_or_default();
            !matches!(
                percent_decode_lossy(name).as_str(),
                "code" | "state" | "token" | "session_token" | "_rsc"
            )
        })
        .map(str::to_owned)
        .collect();
    if kept.is_empty() {
        raw_pathname
    } else {
        format!("{raw_pathname}?{}", kept.join("&"))
    }
}

/// Holding workspace scope, mirroring `parseHoldingWorkspace` in the
/// work-projection UI workspace module.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HoldingWorkspaceScope {
    Holding {
        holding_slug: String,
    },
    Branch {
        holding_slug: String,
        branch_slug: String,
    },
    Department {
        holding_slug: String,
        branch_slug: Option<String>,
        department_slug: String,
    },
}

impl HoldingWorkspaceScope {
    pub fn holding_slug(&self) -> &str {
        match self {
            Self::Holding { holding_slug }
            | Self::Branch { holding_slug, .. }
            | Self::Department { holding_slug, .. } => holding_slug,
        }
    }
    pub fn is_holding(&self) -> bool {
        matches!(self, Self::Holding { .. })
    }
}

/// Parse scope plus destination segments after the holding slug.
pub fn parse_holding_workspace(
    holding_slug: &str,
    segments: &[String],
) -> (HoldingWorkspaceScope, Vec<String>) {
    if segments.first().map(String::as_str) == Some("branches")
        && let Some(branch) = segments.get(1)
            && !branch.is_empty() {
                if segments.get(2).map(String::as_str) == Some("departments")
                    && let Some(department) = segments.get(3)
                        && !department.is_empty() {
                            return (
                                HoldingWorkspaceScope::Department {
                                    holding_slug: holding_slug.to_owned(),
                                    branch_slug: Some(branch.clone()),
                                    department_slug: department.clone(),
                                },
                                segments[4..].to_vec(),
                            );
                        }
                return (
                    HoldingWorkspaceScope::Branch {
                        holding_slug: holding_slug.to_owned(),
                        branch_slug: branch.clone(),
                    },
                    segments[2..].to_vec(),
                );
            }
    if segments.first().map(String::as_str) == Some("departments")
        && let Some(department) = segments.get(1)
            && !department.is_empty() {
                return (
                    HoldingWorkspaceScope::Department {
                        holding_slug: holding_slug.to_owned(),
                        branch_slug: None,
                        department_slug: department.clone(),
                    },
                    segments[2..].to_vec(),
                );
            }
    (
        HoldingWorkspaceScope::Holding {
            holding_slug: holding_slug.to_owned(),
        },
        segments.to_vec(),
    )
}

/// TS `workspaceBase(scope)`: `/holdings/<slug>[/branches/<slug>]`.
pub fn workspace_base(scope: &HoldingWorkspaceScope) -> String {
    let base = format!("/holdings/{}", component_encode(scope.holding_slug()));
    match scope {
        HoldingWorkspaceScope::Holding { .. } => base,
        HoldingWorkspaceScope::Branch { branch_slug, .. } => {
            format!("{base}/branches/{}", component_encode(branch_slug))
        }
        HoldingWorkspaceScope::Department {
            branch_slug,
            department_slug,
            ..
        } => {
            let branch = branch_slug
                .as_ref()
                .map(|slug| format!("/branches/{}", component_encode(slug)))
                .unwrap_or_default();
            format!(
                "{base}{branch}/departments/{}",
                component_encode(department_slug)
            )
        }
    }
}

fn decoded_path_parts(target: &str) -> Option<(String, Vec<String>)> {
    let pathname = target
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_owned();
    let parts: Vec<String> = pathname
        .split('/')
        .filter(|part| !part.is_empty())
        .map(percent_decode_strict)
        .collect::<Option<Vec<_>>>()?;
    Some((pathname, parts))
}

fn valid_company_id(company_id: Option<&str>) -> Option<String> {
    let company_id = company_id?;
    if company_id.is_empty() || company_id.chars().count() > 128 {
        return None;
    }
    Some(company_id.to_owned())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdminWorkspaceKind {
    Company,
    Management,
}

impl AdminWorkspaceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Company => "company",
            Self::Management => "management",
        }
    }
}

/// Validated admin workspace target, mirroring identity
/// `adminWorkspaceTarget`: a Company is a selection hint, never a grant.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdminWorkspaceTarget {
    pub company_id: String,
    pub target: String,
    pub scope: HoldingWorkspaceScope,
    pub destination: String,
    pub kind: AdminWorkspaceKind,
}

pub fn admin_workspace_target(
    company_id: Option<&str>,
    value: Option<&str>,
) -> Option<AdminWorkspaceTarget> {
    let company_id = valid_company_id(company_id)?;
    let target = safe_return_path(value)?;
    let (_, parts) = decoded_path_parts(&target)?;
    if parts.first().map(String::as_str) != Some("holdings") {
        return None;
    }
    let (scope, destination) = parse_holding_workspace(parts.get(1)?, &parts[2..]);
    let destination = destination.join("/");
    let management =
        destination == "erpx-management" || destination.starts_with("erpx-management/");
    if management && !(scope.holding_slug() == "erpx" && scope.is_holding()) {
        return None;
    }
    if !management && destination != "administration" && !destination.starts_with("administration/")
    {
        return None;
    }
    Some(AdminWorkspaceTarget {
        company_id,
        target,
        scope,
        destination,
        kind: if management {
            AdminWorkspaceKind::Management
        } else {
            AdminWorkspaceKind::Company
        },
    })
}

/// Identity `adminTargetAllowed`: bidirectional prefix match of the target
/// path relative to the workspace base.
pub fn admin_target_allowed(input: &AdminWorkspaceTarget, paths: &[&str]) -> bool {
    let (pathname, _) = split_path_query(&input.target);
    let base = workspace_base(&input.scope);
    let relative = pathname.get(base.len() + 1..).unwrap_or_default();
    paths.iter().any(|allowed| {
        relative == *allowed
            || relative.starts_with(&format!("{allowed}/"))
            || allowed.starts_with(&format!("{relative}/"))
    })
}

/// Validated product workspace target, mirroring identity
/// `productWorkspaceTarget`. Shell/page policy stays identity-owned:
/// `policy(audience, pathname)` returns `(shell_allows, page_allowed)`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProductWorkspaceTarget {
    pub company_id: String,
    pub target: String,
    pub scope: HoldingWorkspaceScope,
}

pub fn product_workspace_target(
    audience: &str,
    company_id: Option<&str>,
    value: Option<&str>,
    policy: &dyn Fn(&str, &str) -> (bool, bool),
) -> Option<ProductWorkspaceTarget> {
    let company_id = valid_company_id(company_id)?;
    let target = safe_return_path(value)?;
    let (pathname, parts) = decoded_path_parts(&target)?;
    let (shell_allows, page_allowed) = policy(audience, &pathname);
    if !shell_allows || !page_allowed {
        return None;
    }
    if parts.first().map(String::as_str) != Some("holdings") {
        return None;
    }
    let (scope, _) = parse_holding_workspace(parts.get(1)?, &parts[2..]);
    Some(ProductWorkspaceTarget {
        company_id,
        target,
        scope,
    })
}

/// One product-launcher choice as consumed by TS `workspaces()` (`:33`).
/// `product_label` and `shell_front` are resolved by composition from the
/// commercial product registry (`product(id).label.en` / `.shell`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProductLaunchChoice {
    pub holding: String,
    pub company: String,
    pub workspace: String,
    pub branch: Option<String>,
    pub scope: HoldingWorkspaceScope,
    pub company_id: String,
    pub product_id: String,
    pub product_label: String,
    pub shell_front: bool,
    pub purchase_purpose: String,
    pub source_record: bool,
    pub href: String,
}

/// One admin-launcher choice as consumed by TS `workspaces()` (`:35`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdminLaunchChoice {
    pub holding: String,
    pub company: String,
    pub workspace: String,
    pub scope: HoldingWorkspaceScope,
    pub company_id: String,
    pub management: bool,
    pub href: String,
}

/// TS `workspaces()` (`account-switcher.ts:30-37`) mapping only: the caller
/// owns account access, purchase facts and module readiness behind the
/// launcher choices.
pub fn switcher_workspaces(
    products: &[ProductLaunchChoice],
    admins: &[AdminLaunchChoice],
) -> Vec<SwitcherWorkspace> {
    let mut workspaces: Vec<SwitcherWorkspace> = products
        .iter()
        .map(|choice| {
            let target = launch_target(&choice.href);
            let kind = if choice.shell_front && !target.starts_with("/holdings/") {
                SwitcherWorkspaceKind::Front
            } else {
                SwitcherWorkspaceKind::Work
            };
            let workspace_segment = if choice.workspace != choice.company {
                format!(" · {}", choice.workspace)
            } else {
                String::new()
            };
            SwitcherWorkspace {
                key: choice.href.clone(),
                label: format!(
                    "{} · {}{} · {}",
                    choice.holding, choice.company, workspace_segment, choice.product_label
                ),
                kind,
                holding: choice.holding.clone(),
                company: choice.company.clone(),
                workspace: choice.workspace.clone(),
                branch: choice.branch.clone(),
                scope: choice.scope.clone(),
                purchase_purpose: Some(choice.purchase_purpose.clone()),
                source_record: choice.source_record,
                management: false,
                product_id: choice.product_id.clone(),
                company_id: choice.company_id.clone(),
                target,
            }
        })
        .collect();
    workspaces.extend(admins.iter().map(|choice| SwitcherWorkspace {
        key: choice.href.clone(),
        label: format!(
            "{} · {} · {} · {}",
            choice.holding,
            choice.company,
            choice.workspace,
            if choice.management {
                "ERPX Management"
            } else {
                "Administration"
            }
        ),
        kind: SwitcherWorkspaceKind::Admin,
        holding: choice.holding.clone(),
        company: choice.company.clone(),
        workspace: choice.workspace.clone(),
        branch: None,
        scope: choice.scope.clone(),
        purchase_purpose: None,
        source_record: false,
        management: choice.management,
        product_id: "admin".into(),
        company_id: choice.company_id.clone(),
        target: launch_target(&choice.href),
    }));
    workspaces
}

/// Raw Front assignment option before switcher mapping (TS `:46`).
/// `version: None` mirrors a missing assignment version; such options are
/// not selectable and are dropped instead of emitted versionless.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontRoleOption {
    pub id: String,
    pub label: Option<String>,
    pub role: String,
    pub version: Option<i64>,
}

/// Raw admin/product assignment option before switcher mapping (TS `:51`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkRoleOption {
    pub assignment_id: String,
    pub label: String,
    pub assignment_version: i64,
}

/// TS front `roles()` mapping (`:46`): label falls back to the role name
/// with underscores as spaces; selection matches by assignment id.
pub fn front_roles(
    options: &[FrontRoleOption],
    selected_id: Option<&str>,
    revision: i64,
) -> SwitcherRoles {
    SwitcherRoles {
        roles: options
            .iter()
            .filter_map(|option| {
                option.version.map(|version| SwitcherRole {
                    id: option.id.clone(),
                    label: option
                        .label
                        .clone()
                        .unwrap_or_else(|| option.role.replace('_', " ")),
                    version: SwitcherRoleVersion::Number(version),
                    selected: selected_id == Some(option.id.as_str()),
                })
            })
            .collect(),
        revision,
    }
}

/// TS admin/product `roles()` mapping (`:51`).
pub fn work_roles(
    options: &[WorkRoleOption],
    selected_id: Option<&str>,
    revision: i64,
) -> SwitcherRoles {
    SwitcherRoles {
        roles: options
            .iter()
            .map(|option| SwitcherRole {
                id: option.assignment_id.clone(),
                label: option.label.clone(),
                version: SwitcherRoleVersion::Number(option.assignment_version),
                selected: selected_id == Some(option.assignment_id.as_str()),
            })
            .collect(),
        revision,
    }
}

/// The current session identity facts behind `session_user`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionActor {
    pub id: String,
    pub name: String,
    pub email: String,
}

pub fn session_revoked() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_REVOKED",
        "Sign in again.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_target_unwraps_launch_hops() {
        assert_eq!(
            launch_target(
                "https://sales.test/sso/start?next=%2Flaunch%3FcompanyId%3Dc1%26next%3D%252Fholdings%252Facme%252Fsales%252Forders"
            ),
            "/holdings/acme/sales/orders"
        );
        assert_eq!(
            launch_target(
                "https://admin.test/sso/start?next=%2Fadmin%2Flaunch%3FcompanyId%3Dc1%26next%3D%252Fholdings%252Facme%252Fadministration"
            ),
            "/holdings/acme/administration"
        );
        assert_eq!(launch_target("https://pos.test/launch"), "/");
        assert_eq!(
            launch_target("https://x.test/sso/start?next=%2Fholdings%2Facme%2Fhome%3Fa%3D1"),
            "/holdings/acme/home?a=1"
        );
    }

    #[test]
    fn unwrap_launch_next_depth_three() {
        assert_eq!(
            unwrap_launch_next("/launch?next=%2Flaunch%3Fnext%3D%252Fholdings%252Facme%252Fhome"),
            "/holdings/acme/home"
        );
        assert_eq!(
            unwrap_launch_next("/holdings/acme/home"),
            "/holdings/acme/home"
        );
    }

    #[test]
    fn return_path_bounds_count_unicode_scalars() {
        let prefix = "/holdings/acme/";
        let at_limit = format!("{prefix}{}", "ก".repeat(2000 - prefix.len()));
        assert_eq!(safe_return_path(Some(&at_limit)).as_deref(), Some(at_limit.as_str()));
        let emoji_at_limit = format!("{prefix}{}", "😀".repeat(2000 - prefix.len()));
        assert!(safe_return_path(Some(&emoji_at_limit)).is_some());
        let over_limit = format!("{prefix}{}", "ก".repeat(2001 - prefix.len()));
        assert!(safe_return_path(Some(&over_limit)).is_none());
        let product_at_limit = format!("/{}", "ก".repeat(4095));
        assert_eq!(safe_product_return_path(Some(&product_at_limit)), product_at_limit);
        let product_over = format!("/{}", "😀".repeat(4096));
        assert_eq!(safe_product_return_path(Some(&product_over)), "/");
    }

    #[test]
    fn safe_return_path_rules() {
        assert_eq!(
            safe_return_path(Some("/holdings/acme/sales/orders?x=1#top")).as_deref(),
            Some("/holdings/acme/sales/orders?x=1#top")
        );
        assert_eq!(
            safe_return_path(Some("/platform/home")).as_deref(),
            Some("/platform/home")
        );
        assert_eq!(safe_return_path(Some("/holdings/")), None);
        assert_eq!(safe_return_path(Some("/holdings//x")), None);
        assert_eq!(safe_return_path(Some("//holdings/acme")), None);
        assert_eq!(safe_return_path(Some("/holdings/acme/a%2fb")), None);
        assert_eq!(safe_return_path(Some("/holdings/acme/a%5Cb")), None);
        assert_eq!(safe_return_path(Some("/holdings/acme/a\\b")), None);
        assert_eq!(safe_return_path(Some("/holdings/acme/a b")), None);
        assert_eq!(safe_return_path(Some("/other/acme")), None);
        assert_eq!(safe_return_path(None), None);
    }

    #[test]
    fn safe_product_return_path_rules() {
        assert_eq!(safe_product_return_path(None), "/");
        assert_eq!(safe_product_return_path(Some("https://evil.test/x")), "/");
        assert_eq!(safe_product_return_path(Some("//evil.test/x")), "/");
        assert_eq!(safe_product_return_path(Some("/sso/start?next=/a")), "/");
        assert_eq!(safe_product_return_path(Some("/api/auth/callback")), "/");
        assert_eq!(safe_product_return_path(Some("/%2Fsso")), "/");
        assert_eq!(
            safe_product_return_path(Some("/holdings/acme/home?code=x&keep=1&token=y#frag")),
            "/holdings/acme/home?keep=1"
        );
        assert_eq!(safe_product_return_path(Some("/holdings/%zz")), "/");
    }

    #[test]
    fn holding_scope_parse_and_base() {
        let (scope, destination) =
            parse_holding_workspace("acme", &["branches".into(), "main".into(), "orders".into()]);
        assert_eq!(
            scope,
            HoldingWorkspaceScope::Branch {
                holding_slug: "acme".into(),
                branch_slug: "main".into()
            }
        );
        assert_eq!(destination, ["orders"]);
        assert_eq!(workspace_base(&scope), "/holdings/acme/branches/main");

        let (scope, destination) = parse_holding_workspace(
            "acme",
            &[
                "branches".into(),
                "main".into(),
                "departments".into(),
                "ops".into(),
                "administration".into(),
            ],
        );
        assert_eq!(
            scope,
            HoldingWorkspaceScope::Department {
                holding_slug: "acme".into(),
                branch_slug: Some("main".into()),
                department_slug: "ops".into()
            }
        );
        assert_eq!(destination, ["administration"]);
        assert_eq!(
            workspace_base(&scope),
            "/holdings/acme/branches/main/departments/ops"
        );
    }

    #[test]
    fn admin_workspace_target_rules() {
        let company =
            admin_workspace_target(Some("c1"), Some("/holdings/acme/administration")).unwrap();
        assert_eq!(company.kind, AdminWorkspaceKind::Company);
        assert_eq!(company.destination, "administration");

        let management =
            admin_workspace_target(Some("c1"), Some("/holdings/erpx/erpx-management/tenants"))
                .unwrap();
        assert_eq!(management.kind.as_str(), "management");

        assert_eq!(
            admin_workspace_target(Some("c1"), Some("/holdings/acme/erpx-management")),
            None
        );
        assert_eq!(
            admin_workspace_target(Some("c1"), Some("/holdings/acme/sales/orders")),
            None
        );
        assert_eq!(
            admin_workspace_target(Some(""), Some("/holdings/acme/administration")),
            None
        );
        assert!(admin_target_allowed(&company, &["administration"]));
        assert!(admin_target_allowed(&company, &["administration/users"]));
        assert!(!admin_target_allowed(&company, &["sales/orders"]));
    }

    #[test]
    fn product_workspace_target_policy() {
        let allowed = product_workspace_target(
            "sales",
            Some("c1"),
            Some("/holdings/acme/sales/orders"),
            &|audience, pathname| {
                (
                    audience == "sales" && pathname.starts_with("/holdings/"),
                    true,
                )
            },
        )
        .unwrap();
        assert_eq!(allowed.scope.holding_slug(), "acme");
        assert_eq!(
            product_workspace_target(
                "sales",
                Some("c1"),
                Some("/holdings/acme/sales/orders"),
                &|_, _| { (false, true) }
            ),
            None
        );
        assert_eq!(
            product_workspace_target(
                "sales",
                Some("c1"),
                Some("/holdings/acme/sales/orders"),
                &|_, _| { (true, false) }
            ),
            None
        );
        assert_eq!(
            product_workspace_target("sales", Some("c1"), Some("/launch?next=/x"), &|_, _| (
                true, true
            )),
            None
        );
    }

    #[test]
    fn workspaces_mapping_labels_and_kinds() {
        let products = vec![
            ProductLaunchChoice {
                holding: "Acme".into(),
                company: "Acme Co".into(),
                workspace: "Acme Co".into(),
                branch: None,
                scope: HoldingWorkspaceScope::Holding {
                    holding_slug: "acme".into(),
                },
                company_id: "c1".into(),
                product_id: "sales".into(),
                product_label: "Sales".into(),
                shell_front: false,
                purchase_purpose: "new-work".into(),
                source_record: false,
                href: "https://sales.test/sso/start?next=%2Flaunch%3FcompanyId%3Dc1%26next%3D%252Fholdings%252Facme%252Fsales%252Forders"
                    .into(),
            },
            ProductLaunchChoice {
                holding: "Acme".into(),
                company: "Acme Co".into(),
                workspace: "Main Store".into(),
                branch: Some("Main Store".into()),
                scope: HoldingWorkspaceScope::Branch {
                    holding_slug: "acme".into(),
                    branch_slug: "main-store".into(),
                },
                company_id: "c1".into(),
                product_id: "pos".into(),
                product_label: "Point of sale".into(),
                shell_front: true,
                purchase_purpose: "history".into(),
                source_record: true,
                href: "https://pos.test/sso/start?next=%2Facme%2Facme-co%2Fholding%2F".into(),
            },
        ];
        let admins = vec![AdminLaunchChoice {
            holding: "Acme".into(),
            company: "Acme Co".into(),
            workspace: "Acme Co".into(),
            scope: HoldingWorkspaceScope::Holding {
                holding_slug: "acme".into(),
            },
            company_id: "c1".into(),
            management: false,
            href: "https://admin.test/sso/start?next=%2Fadmin%2Flaunch%3FcompanyId%3Dc1%26next%3D%252Fholdings%252Facme%252Fadministration"
                .into(),
        }];
        let workspaces = switcher_workspaces(&products, &admins);
        assert_eq!(workspaces.len(), 3);
        assert_eq!(workspaces[0].label, "Acme · Acme Co · Sales");
        assert_eq!(workspaces[0].kind, SwitcherWorkspaceKind::Work);
        assert_eq!(workspaces[0].target, "/holdings/acme/sales/orders");
        assert_eq!(workspaces[0].holding, "Acme");
        assert_eq!(workspaces[0].company, "Acme Co");
        assert_eq!(workspaces[0].workspace, "Acme Co");
        assert_eq!(workspaces[0].branch, None);
        assert_eq!(
            workspaces[0].scope,
            HoldingWorkspaceScope::Holding {
                holding_slug: "acme".into()
            }
        );
        assert_eq!(workspaces[0].purchase_purpose.as_deref(), Some("new-work"));
        assert!(!workspaces[0].source_record);
        assert_eq!(
            workspaces[1].label,
            "Acme · Acme Co · Main Store · Point of sale"
        );
        assert_eq!(workspaces[1].kind, SwitcherWorkspaceKind::Front);
        assert_eq!(workspaces[1].target, "/acme/acme-co/holding/");
        assert_eq!(
            workspaces[2].label,
            "Acme · Acme Co · Acme Co · Administration"
        );
        assert_eq!(workspaces[2].kind, SwitcherWorkspaceKind::Admin);
        assert_eq!(workspaces[2].purchase_purpose, None);
        assert!(!workspaces[2].management);
        assert_eq!(workspaces[2].scope.holding_slug(), "acme");
        assert_eq!(workspaces[2].product_id, "admin");
        assert_eq!(workspaces[2].target, "/holdings/acme/administration");
    }

    #[test]
    fn front_and_work_role_mapping() {
        let front_options = vec![
            FrontRoleOption {
                id: "a1".into(),
                label: None,
                role: "store_manager".into(),
                version: Some(2),
            },
            FrontRoleOption {
                id: "a2".into(),
                label: Some("Cashier".into()),
                role: "cashier".into(),
                version: None,
            },
        ];
        let front = front_roles(&front_options, Some("a1"), 5);
        assert_eq!(front.revision, 5);
        assert_eq!(front.roles.len(), 1);
        assert_eq!(front.roles[0].label, "store manager");
        assert!(front.roles[0].selected);
        assert_eq!(front.roles[0].version, SwitcherRoleVersion::Number(2));

        let work_options = vec![WorkRoleOption {
            assignment_id: "w1".into(),
            label: "Sales lead".into(),
            assignment_version: 7,
        }];
        let work = work_roles(&work_options, Some("other"), 0);
        assert!(!work.roles[0].selected);
        assert_eq!(work.roles[0].id, "w1");
    }
}
