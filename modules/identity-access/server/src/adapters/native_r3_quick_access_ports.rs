//! Pure Rust ports for the Account quick-access save inputs.
//!
//! Sources ported byte-for-byte (read-only references):
//! - `domain/account-quick-access.ts` — `accountQuickAccessItems` and the
//!   `AccountQuickAccessArea` union (`my-access` | `security` | `work-role`).
//! - The retired account route `areaFrom` (404 `NOT_FOUND` for any other area).
//! - The retired `adapters/account-quick-access-request.ts` work-role branch:
//!   `safeReturnPath(from)` validation, `/holdings/<slug>/...` pathname parse,
//!   `parseHoldingWorkspace`, and `workspaceBase(parsed.scope)` as context key.
//! - `work-projection/ui/src/lib/workspace.ts` — `workspaceBase`,
//!   `workspaceHref`, `parseHoldingWorkspace`.
//! - `domain/access-problem.ts` — `safeReturnPath`.
//! - `application/authorization.ts` — `createRequestedHoldingScope` header matrix.
//! - `work-projection/server/src/adapters/work-role-options.ts` pure mapping:
//!   per-option scope validation (502 when a branch/department slug is
//!   missing) and selection lookup (unexpired, first id+version match).
//!
//! The async session/transport halves of `workRoleOptions` stay with their
//! owners; this module publishes only the deterministic inputs composition
//! needs (`available_ids` and the work-role `context_key`) so no value is
//! inferred. It implements no save command.
use crate::adapters::oidc_url_values::encode_uri_component;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use url::Url;

/// Exact `AccountQuickAccessArea` union from the domain port.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountQuickAccessArea {
    MyAccess,
    Security,
    WorkRole,
}

impl AccountQuickAccessArea {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MyAccess => "my-access",
            Self::Security => "security",
            Self::WorkRole => "work-role",
        }
    }
}

/// Retired route `areaFrom`: only the three exact area strings are accepted;
/// everything else fails closed with 404 `NOT_FOUND`.
pub fn parse_account_quick_access_area(
    value: &str,
) -> Result<AccountQuickAccessArea, BusinessError> {
    match value {
        "my-access" => Ok(AccountQuickAccessArea::MyAccess),
        "security" => Ok(AccountQuickAccessArea::Security),
        "work-role" => Ok(AccountQuickAccessArea::WorkRole),
        _ => Err(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Unknown account area.",
        )),
    }
}

/// One `QuickAccessItem` (`work-projection/ui/src/lib/quick-access.ts`):
/// `description` is absent on the workspace/security work-role items.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QuickAccessItem {
    pub id: &'static str,
    pub title: &'static str,
    pub description: Option<&'static str>,
    pub href: &'static str,
    pub icon: &'static str,
    pub tone: &'static str,
}

const ITEM_ROLES: QuickAccessItem = QuickAccessItem {
    id: "roles",
    title: "Roles & permissions",
    description: Some("Review your current assignments"),
    href: "/my-access?widget=account-roles",
    icon: "account",
    tone: "blue",
};
const ITEM_SECURITY_ACCOUNT: QuickAccessItem = QuickAccessItem {
    id: "security",
    title: "Account security",
    description: Some("Authenticator and sessions"),
    href: "/security",
    icon: "security",
    tone: "violet",
};
const ITEM_WORKSPACE_HOME: QuickAccessItem = QuickAccessItem {
    id: "workspace",
    title: "Open workspace",
    description: None,
    href: "/",
    icon: "workspace",
    tone: "brand",
};
const ITEM_AUTHENTICATOR: QuickAccessItem = QuickAccessItem {
    id: "authenticator",
    title: "Authenticator & sessions",
    description: Some("Manage sign-in protection"),
    href: "/security?widget=account-security-controls",
    icon: "security",
    tone: "violet",
};
const ITEM_ACCESS_BLUE: QuickAccessItem = QuickAccessItem {
    id: "access",
    title: "My access",
    description: Some("Roles and permissions"),
    href: "/my-access",
    icon: "account",
    tone: "blue",
};
const ITEM_CHOOSE_ROLE: QuickAccessItem = QuickAccessItem {
    id: "choose-role",
    title: "Choose a role",
    description: Some("Select an active work assignment"),
    href: "#role-picker",
    icon: "account",
    tone: "blue",
};
const ITEM_WORKSPACES: QuickAccessItem = QuickAccessItem {
    id: "workspaces",
    title: "Available workspaces",
    description: None,
    href: "#available-workspaces",
    icon: "workspace",
    tone: "brand",
};
const ITEM_ACCESS_TEAL: QuickAccessItem = QuickAccessItem {
    id: "access",
    title: "My access",
    description: Some("Review your assignments"),
    href: "/my-access",
    icon: "account",
    tone: "teal",
};
const ITEM_SECURITY_BARE: QuickAccessItem = QuickAccessItem {
    id: "security",
    title: "Account security",
    description: None,
    href: "/security",
    icon: "security",
    tone: "violet",
};

/// Exact port of `accountQuickAccessItems`. `has_roles` is read only on the
/// work-role branch, as in TypeScript; item order is preserved and never
/// deduplicated (the domain ids are unique by construction).
pub fn account_quick_access_items(
    area: AccountQuickAccessArea,
    has_workspace: bool,
    has_roles: bool,
) -> Vec<QuickAccessItem> {
    match area {
        AccountQuickAccessArea::MyAccess => {
            let mut items = vec![ITEM_ROLES, ITEM_SECURITY_ACCOUNT];
            if has_workspace {
                items.push(ITEM_WORKSPACE_HOME);
            }
            items
        }
        AccountQuickAccessArea::Security => {
            let mut items = vec![ITEM_AUTHENTICATOR, ITEM_ACCESS_BLUE];
            if has_workspace {
                items.push(ITEM_WORKSPACE_HOME);
            }
            items
        }
        AccountQuickAccessArea::WorkRole => {
            let mut items = Vec::new();
            if has_roles {
                items.push(ITEM_CHOOSE_ROLE);
            }
            if has_workspace {
                items.push(ITEM_WORKSPACES);
            }
            items.push(ITEM_ACCESS_TEAL);
            items.push(ITEM_SECURITY_BARE);
            items
        }
    }
}

/// String-area form: validates the area exactly like the retired route, then
/// ports `accountQuickAccessItems`.
pub fn account_quick_access_items_str(
    area: &str,
    has_workspace: bool,
    has_roles: bool,
) -> Result<Vec<QuickAccessItem>, BusinessError> {
    Ok(account_quick_access_items(
        parse_account_quick_access_area(area)?,
        has_workspace,
        has_roles,
    ))
}

/// The `availableIds` the retired request sent to the save command:
/// `items.map(item => item.id)`, in domain order.
pub fn account_quick_access_available_ids(
    area: AccountQuickAccessArea,
    has_workspace: bool,
    has_roles: bool,
) -> Vec<String> {
    account_quick_access_items(area, has_workspace, has_roles)
        .into_iter()
        .map(|item| item.id.to_owned())
        .collect()
}

/// String-area form of [`account_quick_access_available_ids`].
pub fn account_quick_access_available_ids_str(
    area: &str,
    has_workspace: bool,
    has_roles: bool,
) -> Result<Vec<String>, BusinessError> {
    Ok(account_quick_access_available_ids(
        parse_account_quick_access_area(area)?,
        has_workspace,
        has_roles,
    ))
}

/// `WorkspaceScope` / `HoldingWorkspaceScope` from `workspace.ts`. Slugs are
/// kept verbatim (still percent-encoded when parsed from a pathname), exactly
/// as TypeScript keeps them; encoding happens only in [`workspace_base`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkspaceScope {
    Platform,
    Holding {
        holding_slug: String,
    },
    Branch {
        holding_slug: String,
        branch_slug: String,
    },
    Department {
        holding_slug: String,
        department_slug: String,
        branch_slug: Option<String>,
    },
}

impl WorkspaceScope {
    pub fn holding_slug(&self) -> Option<&str> {
        match self {
            Self::Platform => None,
            Self::Holding { holding_slug }
            | Self::Branch { holding_slug, .. }
            | Self::Department { holding_slug, .. } => Some(holding_slug),
        }
    }
}

/// Exact port of `workspaceBase`. For the holding base the TypeScript
/// `canonicalUiHref` call is the identity (no destination path), so the base
/// is the encoded `/holdings/<slug>` prefix with branch/department suffixes.
pub fn workspace_base(scope: &WorkspaceScope) -> String {
    match scope {
        WorkspaceScope::Platform => "/platform".to_owned(),
        WorkspaceScope::Holding { holding_slug } => {
            format!("/holdings/{}", encode_uri_component(holding_slug))
        }
        WorkspaceScope::Branch {
            holding_slug,
            branch_slug,
        } => format!(
            "/holdings/{}/branches/{}",
            encode_uri_component(holding_slug),
            encode_uri_component(branch_slug)
        ),
        WorkspaceScope::Department {
            holding_slug,
            department_slug,
            branch_slug,
        } => {
            let branch = match branch_slug {
                // TypeScript truthiness: an empty string is absent.
                Some(branch_slug) if !branch_slug.is_empty() => {
                    format!("/branches/{}", encode_uri_component(branch_slug))
                }
                _ => String::new(),
            };
            format!(
                "/holdings/{}{}/departments/{}",
                encode_uri_component(holding_slug),
                branch,
                encode_uri_component(department_slug)
            )
        }
    }
}

/// Exact port of `workspaceHref(scope, destination = "home")` for validated
/// slugs: `canonicalUiHref` rewrites nothing on `<base>/home`.
pub fn workspace_href(scope: &WorkspaceScope, destination: &str) -> String {
    format!(
        "{}/{}",
        workspace_base(scope),
        destination.trim_start_matches('/')
    )
}

/// Result of `parseHoldingWorkspace`: a holding scope plus the destination
/// segments after the workspace prefix.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParsedHoldingWorkspace {
    pub scope: WorkspaceScope,
    pub destination: Vec<String>,
}

fn truthy(value: Option<&str>) -> bool {
    // JavaScript truthiness for header/segment strings: "" is absent.
    matches!(value, Some(value) if !value.is_empty())
}

/// Exact port of `parseHoldingWorkspace`. The TypeScript function never
/// returns null: unknown shapes fall back to the holding scope. Empty-string
/// segments are falsy and skipped by the branch checks, as in TypeScript.
pub fn parse_holding_workspace(holding_slug: &str, segments: &[&str]) -> ParsedHoldingWorkspace {
    let owned = |segment: &str| segment.to_owned();
    if segments.first() == Some(&"branches") && truthy(segments.get(1).copied()) {
        let branch_slug = owned(segments[1]);
        if segments.get(2) == Some(&"departments") && truthy(segments.get(3).copied()) {
            return ParsedHoldingWorkspace {
                scope: WorkspaceScope::Department {
                    holding_slug: owned(holding_slug),
                    department_slug: owned(segments[3]),
                    branch_slug: Some(branch_slug),
                },
                destination: segments[4..].iter().map(|s| owned(s)).collect(),
            };
        }
        return ParsedHoldingWorkspace {
            scope: WorkspaceScope::Branch {
                holding_slug: owned(holding_slug),
                branch_slug,
            },
            destination: segments[2..].iter().map(|s| owned(s)).collect(),
        };
    }
    if segments.first() == Some(&"departments") && truthy(segments.get(1).copied()) {
        return ParsedHoldingWorkspace {
            scope: WorkspaceScope::Department {
                holding_slug: owned(holding_slug),
                department_slug: owned(segments[1]),
                branch_slug: None,
            },
            destination: segments[2..].iter().map(|s| owned(s)).collect(),
        };
    }
    ParsedHoldingWorkspace {
        scope: WorkspaceScope::Holding {
            holding_slug: owned(holding_slug),
        },
        destination: segments.iter().map(|s| owned(s)).collect(),
    }
}

/// Exact port of `createRequestedHoldingScope`: a department kind needs a
/// truthy department slug, a branch kind needs a truthy branch slug, and
/// every other combination resolves to the holding scope.
pub fn requested_holding_scope(
    holding_slug: &str,
    kind: Option<&str>,
    branch_slug: Option<&str>,
    department_slug: Option<&str>,
) -> WorkspaceScope {
    if kind == Some("department") && truthy(department_slug) {
        return WorkspaceScope::Department {
            holding_slug: holding_slug.to_owned(),
            department_slug: department_slug.unwrap().to_owned(),
            branch_slug: branch_slug
                .filter(|value| !value.is_empty())
                .map(str::to_owned),
        };
    }
    if kind == Some("branch") && truthy(branch_slug) {
        return WorkspaceScope::Branch {
            holding_slug: holding_slug.to_owned(),
            branch_slug: branch_slug.unwrap().to_owned(),
        };
    }
    WorkspaceScope::Holding {
        holding_slug: holding_slug.to_owned(),
    }
}

fn invalid_return_path() -> BusinessError {
    BusinessError::invalid("INVALID_RETURN_PATH", "Choose a valid workspace page.")
}

/// Exact port of `safeReturnPath` (`domain/access-problem.ts`). Only
/// application pages under `/holdings/<slug>/...` or `/platform/<slug>/...`
/// survive; the result is `pathname + search + hash` of the parsed URL.
pub fn safe_return_path(value: Option<&str>) -> Option<String> {
    let value = value?;
    // TypeScript `.length` counts UTF-16 code units.
    if value.encode_utf16().count() > 2000 || value.chars().any(|c| c <= ' ') {
        return None;
    }
    if !value.starts_with("/holdings/") && !value.starts_with("/platform/") {
        return None;
    }
    let path_part = value.split(['?', '#']).next().unwrap_or(value);
    if path_part.contains('\\') {
        return None;
    }
    let url = Url::parse(&format!("https://erpx.invalid{value}")).ok()?;
    if url.host_str() != Some("erpx.invalid") || url.scheme() != "https" {
        return None;
    }
    let pathname = url.path();
    let bytes = pathname.as_bytes();
    let mut index = 0;
    while index + 2 < bytes.len() {
        if bytes[index] == b'%' {
            let hex = &pathname[index + 1..index + 3];
            let lower = hex.to_ascii_lowercase();
            if lower == "2f"
                || lower == "5c"
                || (lower.starts_with('0') || lower.starts_with('1'))
                    && lower.chars().all(|c| c.is_ascii_hexdigit())
            {
                return None;
            }
            index += 3;
        } else {
            index += 1;
        }
    }
    let rest = pathname
        .strip_prefix("/holdings/")
        .or_else(|| pathname.strip_prefix("/platform/"))?;
    // Regex `[^/]+` for the slug segment, then optional `/.*`: the first
    // segment after the prefix must be non-empty.
    if rest.is_empty() || rest.starts_with('/') {
        return None;
    }
    let mut result = pathname.to_owned();
    if let Some(query) = url.query().filter(|query| !query.is_empty()) {
        result.push('?');
        result.push_str(query);
    }
    if let Some(fragment) = url.fragment().filter(|fragment| !fragment.is_empty()) {
        result.push('#');
        result.push_str(fragment);
    }
    Some(result)
}

/// Work-role branch of the retired request, validation half: resolve the
/// `from` return page to its holding workspace scope. Any failure is the
/// exact 422 `INVALID_RETURN_PATH` error the TypeScript branch threw.
pub fn work_role_scope_from_return_path(
    from: Option<&str>,
) -> Result<WorkspaceScope, BusinessError> {
    let from = safe_return_path(from).ok_or_else(invalid_return_path)?;
    let url =
        Url::parse(&format!("https://erpx.invalid{from}")).map_err(|_| invalid_return_path())?;
    let parts: Vec<&str> = url
        .path()
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    if parts.first() != Some(&"holdings") || !truthy(parts.get(1).copied()) {
        return Err(invalid_return_path());
    }
    Ok(parse_holding_workspace(parts[1], &parts[2..]).scope)
}

/// The work-role `contextKey`: `workspaceBase(parsed.scope)` for the
/// validated `from` page, byte-identical to the retired request.
pub fn work_role_context_key(from: Option<&str>) -> Result<String, BusinessError> {
    Ok(workspace_base(&work_role_scope_from_return_path(from)?))
}

fn native_work_role_response_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_WORK_ROLE_RESPONSE_INVALID",
        "The native workspace path is unavailable.",
    )
}

/// One native work-role option's scope facts, as `workRoleOptions` consumed
/// them (`scopeKind`, `branchSlug`, `departmentSlug`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkRoleOptionCandidate {
    pub scope_kind: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
}

/// Pure mapping half of `workRoleOptions`: build the option scope inside the
/// access holding and attach `workspaceHref(scope)`. A branch option without
/// a truthy branch slug, or a department option without a truthy department
/// slug, fails with the exact 502 code/message; any other kind (holding
/// included) resolves to the holding href, as in TypeScript.
pub fn work_role_option_href(
    holding_slug: &str,
    candidate: &WorkRoleOptionCandidate,
) -> Result<String, BusinessError> {
    let scope = match candidate.scope_kind.as_str() {
        "branch" => {
            if !truthy(candidate.branch_slug.as_deref()) {
                return Err(native_work_role_response_invalid());
            }
            WorkspaceScope::Branch {
                holding_slug: holding_slug.to_owned(),
                branch_slug: candidate.branch_slug.clone().unwrap(),
            }
        }
        "department" => {
            if !truthy(candidate.department_slug.as_deref()) {
                return Err(native_work_role_response_invalid());
            }
            WorkspaceScope::Department {
                holding_slug: holding_slug.to_owned(),
                department_slug: candidate.department_slug.clone().unwrap(),
                branch_slug: candidate
                    .branch_slug
                    .clone()
                    .filter(|value| !value.is_empty()),
            }
        }
        _ => WorkspaceScope::Holding {
            holding_slug: holding_slug.to_owned(),
        },
    };
    Ok(workspace_href(&scope, "home"))
}

/// The selection facts `workRoleOptions` read (`assignmentId`,
/// `assignmentVersion`, `expiresAt`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkRoleSelection {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub expires_at: i64,
}

/// Pure selection half of `workRoleOptions`: an unexpired selection
/// (`expires_at > now`) picks the first option with matching id and version;
/// an expired or absent selection picks nothing. Order is preserved.
pub fn find_selected_work_role_option<'a, T, F, G>(
    options: &'a [T],
    selection: Option<&WorkRoleSelection>,
    now_ms: i64,
    id_of: F,
    version_of: G,
) -> Option<&'a T>
where
    F: Fn(&T) -> &str,
    G: Fn(&T) -> i64,
{
    let selection = selection?;
    if selection.expires_at <= now_ms {
        return None;
    }
    options.iter().find(|option| {
        id_of(option) == selection.assignment_id
            && version_of(option) == selection.assignment_version
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(items: &[QuickAccessItem]) -> Vec<&str> {
        items.iter().map(|item| item.id).collect()
    }

    #[test]
    fn quick_access_area_parse_accepts_exact_union() {
        assert_eq!(
            parse_account_quick_access_area("my-access"),
            Ok(AccountQuickAccessArea::MyAccess)
        );
        assert_eq!(
            parse_account_quick_access_area("security"),
            Ok(AccountQuickAccessArea::Security)
        );
        assert_eq!(
            parse_account_quick_access_area("work-role"),
            Ok(AccountQuickAccessArea::WorkRole)
        );
        assert_eq!(AccountQuickAccessArea::MyAccess.as_str(), "my-access");
        assert_eq!(AccountQuickAccessArea::Security.as_str(), "security");
        assert_eq!(AccountQuickAccessArea::WorkRole.as_str(), "work-role");
    }

    #[test]
    fn quick_access_area_parse_rejects_everything_else() {
        for value in [
            "",
            "My-Access",
            "MY-ACCESS",
            "my_access",
            "workRole",
            "work role",
            "unknown",
            "platform",
            " work-role",
            "work-role ",
            "security\n",
        ] {
            let error = parse_account_quick_access_area(value).unwrap_err();
            assert_eq!(error.kind, FailureKind::NotFound, "value={value:?}");
            assert_eq!(error.code, "NOT_FOUND", "value={value:?}");
            assert_eq!(error.message, "Unknown account area.", "value={value:?}");
            assert!(account_quick_access_items_str(value, true, true).is_err());
            assert!(account_quick_access_available_ids_str(value, true, true).is_err());
        }
    }

    #[test]
    fn quick_access_items_my_access_matrix() {
        let bare = account_quick_access_items(AccountQuickAccessArea::MyAccess, false, false);
        assert_eq!(ids(&bare), ["roles", "security"]);
        assert_eq!(
            bare[0],
            QuickAccessItem {
                id: "roles",
                title: "Roles & permissions",
                description: Some("Review your current assignments"),
                href: "/my-access?widget=account-roles",
                icon: "account",
                tone: "blue",
            }
        );
        assert_eq!(
            bare[1],
            QuickAccessItem {
                id: "security",
                title: "Account security",
                description: Some("Authenticator and sessions"),
                href: "/security",
                icon: "security",
                tone: "violet",
            }
        );
        // hasRoles is unread on this branch in TypeScript.
        assert_eq!(
            account_quick_access_items(AccountQuickAccessArea::MyAccess, false, true),
            bare
        );
        let with_workspace =
            account_quick_access_items(AccountQuickAccessArea::MyAccess, true, false);
        assert_eq!(ids(&with_workspace), ["roles", "security", "workspace"]);
        assert_eq!(
            with_workspace[2],
            QuickAccessItem {
                id: "workspace",
                title: "Open workspace",
                description: None,
                href: "/",
                icon: "workspace",
                tone: "brand",
            }
        );
        assert_eq!(
            account_quick_access_items(AccountQuickAccessArea::MyAccess, true, true),
            with_workspace
        );
    }

    #[test]
    fn quick_access_items_security_matrix() {
        let bare = account_quick_access_items(AccountQuickAccessArea::Security, false, false);
        assert_eq!(ids(&bare), ["authenticator", "access"]);
        assert_eq!(
            bare[0],
            QuickAccessItem {
                id: "authenticator",
                title: "Authenticator & sessions",
                description: Some("Manage sign-in protection"),
                href: "/security?widget=account-security-controls",
                icon: "security",
                tone: "violet",
            }
        );
        assert_eq!(
            bare[1],
            QuickAccessItem {
                id: "access",
                title: "My access",
                description: Some("Roles and permissions"),
                href: "/my-access",
                icon: "account",
                tone: "blue",
            }
        );
        assert_eq!(
            account_quick_access_items(AccountQuickAccessArea::Security, false, true),
            bare
        );
        let with_workspace =
            account_quick_access_items(AccountQuickAccessArea::Security, true, true);
        assert_eq!(
            ids(&with_workspace),
            ["authenticator", "access", "workspace"]
        );
        assert_eq!(with_workspace[2].href, "/");
        assert_eq!(with_workspace[2].description, None);
    }

    #[test]
    fn quick_access_items_work_role_matrix() {
        let neither = account_quick_access_items(AccountQuickAccessArea::WorkRole, false, false);
        assert_eq!(ids(&neither), ["access", "security"]);
        assert_eq!(
            neither[0],
            QuickAccessItem {
                id: "access",
                title: "My access",
                description: Some("Review your assignments"),
                href: "/my-access",
                icon: "account",
                tone: "teal",
            }
        );
        assert_eq!(
            neither[1],
            QuickAccessItem {
                id: "security",
                title: "Account security",
                description: None,
                href: "/security",
                icon: "security",
                tone: "violet",
            }
        );
        let roles_only = account_quick_access_items(AccountQuickAccessArea::WorkRole, false, true);
        assert_eq!(ids(&roles_only), ["choose-role", "access", "security"]);
        assert_eq!(
            roles_only[0],
            QuickAccessItem {
                id: "choose-role",
                title: "Choose a role",
                description: Some("Select an active work assignment"),
                href: "#role-picker",
                icon: "account",
                tone: "blue",
            }
        );
        let workspace_only =
            account_quick_access_items(AccountQuickAccessArea::WorkRole, true, false);
        assert_eq!(ids(&workspace_only), ["workspaces", "access", "security"]);
        assert_eq!(workspace_only[0].href, "#available-workspaces");
        assert_eq!(workspace_only[0].description, None);
        let both = account_quick_access_items(AccountQuickAccessArea::WorkRole, true, true);
        assert_eq!(
            ids(&both),
            ["choose-role", "workspaces", "access", "security"]
        );
    }

    #[test]
    fn quick_access_available_ids_preserve_domain_order() {
        assert_eq!(
            account_quick_access_available_ids_str("my-access", true, false).unwrap(),
            ["roles", "security", "workspace"]
        );
        assert_eq!(
            account_quick_access_available_ids_str("security", false, true).unwrap(),
            ["authenticator", "access"]
        );
        assert_eq!(
            account_quick_access_available_ids_str("work-role", true, true).unwrap(),
            ["choose-role", "workspaces", "access", "security"]
        );
        assert_eq!(
            account_quick_access_available_ids(AccountQuickAccessArea::WorkRole, false, false),
            ["access", "security"]
        );
    }

    fn holding(slug: &str) -> WorkspaceScope {
        WorkspaceScope::Holding {
            holding_slug: slug.to_owned(),
        }
    }

    #[test]
    fn quick_access_workspace_base_all_kinds() {
        assert_eq!(workspace_base(&WorkspaceScope::Platform), "/platform");
        assert_eq!(workspace_base(&holding("acme")), "/holdings/acme");
        assert_eq!(
            workspace_base(&WorkspaceScope::Branch {
                holding_slug: "acme".into(),
                branch_slug: "north".into(),
            }),
            "/holdings/acme/branches/north"
        );
        assert_eq!(
            workspace_base(&WorkspaceScope::Department {
                holding_slug: "acme".into(),
                department_slug: "ops".into(),
                branch_slug: None,
            }),
            "/holdings/acme/departments/ops"
        );
        assert_eq!(
            workspace_base(&WorkspaceScope::Department {
                holding_slug: "acme".into(),
                department_slug: "ops".into(),
                branch_slug: Some("north".into()),
            }),
            "/holdings/acme/branches/north/departments/ops"
        );
        // TypeScript truthiness: an empty branch slug is absent.
        assert_eq!(
            workspace_base(&WorkspaceScope::Department {
                holding_slug: "acme".into(),
                department_slug: "ops".into(),
                branch_slug: Some(String::new()),
            }),
            "/holdings/acme/departments/ops"
        );
        // encodeURIComponent semantics, byte-exact.
        assert_eq!(workspace_base(&holding("a b/c")), "/holdings/a%20b%2Fc");
        assert_eq!(workspace_base(&holding("café")), "/holdings/caf%C3%A9");
        assert_eq!(
            workspace_href(&holding("acme"), "home"),
            "/holdings/acme/home"
        );
        assert_eq!(
            workspace_href(&holding("acme"), "/home"),
            "/holdings/acme/home"
        );
        assert_eq!(holding("acme").holding_slug(), Some("acme"));
        assert_eq!(WorkspaceScope::Platform.holding_slug(), None);
    }

    #[test]
    fn quick_access_parse_holding_workspace_branches() {
        let parsed = parse_holding_workspace("acme", &[]);
        assert_eq!(parsed.scope, holding("acme"));
        assert_eq!(parsed.destination, Vec::<String>::new());

        let parsed = parse_holding_workspace("acme", &["work"]);
        assert_eq!(parsed.scope, holding("acme"));
        assert_eq!(parsed.destination, ["work"]);

        let parsed = parse_holding_workspace("acme", &["branches", "north", "work"]);
        assert_eq!(
            parsed.scope,
            WorkspaceScope::Branch {
                holding_slug: "acme".into(),
                branch_slug: "north".into(),
            }
        );
        assert_eq!(parsed.destination, ["work"]);

        let parsed = parse_holding_workspace(
            "acme",
            &["branches", "north", "departments", "ops", "payroll"],
        );
        assert_eq!(
            parsed.scope,
            WorkspaceScope::Department {
                holding_slug: "acme".into(),
                department_slug: "ops".into(),
                branch_slug: Some("north".into()),
            }
        );
        assert_eq!(parsed.destination, ["payroll"]);

        let parsed = parse_holding_workspace("acme", &["departments", "ops", "work"]);
        assert_eq!(
            parsed.scope,
            WorkspaceScope::Department {
                holding_slug: "acme".into(),
                department_slug: "ops".into(),
                branch_slug: None,
            }
        );
        assert_eq!(parsed.destination, ["work"]);

        // Falsy segments fall back to holding, exactly as in TypeScript.
        for segments in [
            &["branches"][..],
            &["branches", ""][..],
            &["departments"][..],
            &["unknown", "x"][..],
        ] {
            let parsed = parse_holding_workspace("acme", segments);
            assert_eq!(parsed.scope, holding("acme"), "segments={segments:?}");
        }

        let parsed = parse_holding_workspace("acme", &["branches", "north", "departments"]);
        assert_eq!(
            parsed.scope,
            WorkspaceScope::Branch {
                holding_slug: "acme".into(),
                branch_slug: "north".into(),
            }
        );
        assert_eq!(parsed.destination, ["departments"]);
    }

    #[test]
    fn quick_access_requested_holding_scope_matrix() {
        assert_eq!(
            requested_holding_scope("acme", Some("department"), Some("north"), Some("ops")),
            WorkspaceScope::Department {
                holding_slug: "acme".into(),
                department_slug: "ops".into(),
                branch_slug: Some("north".into()),
            }
        );
        assert_eq!(
            requested_holding_scope("acme", Some("department"), None, Some("ops")),
            WorkspaceScope::Department {
                holding_slug: "acme".into(),
                department_slug: "ops".into(),
                branch_slug: None,
            }
        );
        assert_eq!(
            requested_holding_scope("acme", Some("department"), Some(""), Some("ops")),
            WorkspaceScope::Department {
                holding_slug: "acme".into(),
                department_slug: "ops".into(),
                branch_slug: None,
            }
        );
        assert_eq!(
            requested_holding_scope("acme", Some("branch"), Some("north"), None),
            WorkspaceScope::Branch {
                holding_slug: "acme".into(),
                branch_slug: "north".into(),
            }
        );
        for (kind, branch, department) in [
            (Some("department"), Some("north"), None),
            (Some("department"), None, Some("")),
            (Some("branch"), None, Some("ops")),
            (Some("branch"), Some(""), None),
            (Some("holding"), Some("north"), Some("ops")),
            (Some("platform"), Some("north"), Some("ops")),
            (None, Some("north"), Some("ops")),
        ] {
            assert_eq!(
                requested_holding_scope("acme", kind, branch, department),
                holding("acme"),
                "kind={kind:?} branch={branch:?} department={department:?}"
            );
        }
    }

    #[test]
    fn quick_access_safe_return_path_accepts_and_rejects() {
        assert_eq!(safe_return_path(None), None);
        assert_eq!(
            safe_return_path(Some("/holdings/acme")),
            Some("/holdings/acme".to_owned())
        );
        assert_eq!(
            safe_return_path(Some("/holdings/acme/work?view=today#top")),
            Some("/holdings/acme/work?view=today#top".to_owned())
        );
        assert_eq!(
            safe_return_path(Some("/platform/erpx-management/home")),
            Some("/platform/erpx-management/home".to_owned())
        );
        // Encoded separators are ordinary filter values in the query only.
        assert_eq!(
            safe_return_path(Some("/holdings/acme/work?next=%2f")),
            Some("/holdings/acme/work?next=%2f".to_owned())
        );
        for value in [
            "",
            "/login",
            "/holdings/",
            "/holdings",
            "/platform",
            "/platform/",
            "https://evil.test/holdings/acme",
            "//evil.test/holdings/acme",
            "/holdings/ac me",
            "/holdings/acme/work path",
            "/holdings\\acme",
            "/holdings/acme\\work",
            "/holdings/acme/%2f",
            "/holdings/acme/%2F",
            "/holdings/acme/%5c",
            "/holdings/acme/%00",
            "/holdings/acme/%1f",
            "/holdings//work",
        ] {
            assert_eq!(safe_return_path(Some(value)), None, "value={value:?}");
        }
        let too_long = format!("/holdings/acme/{}", "x".repeat(2000));
        assert_eq!(safe_return_path(Some(&too_long)), None);
    }

    #[test]
    fn quick_access_work_role_context_key_and_scope() {
        assert_eq!(
            work_role_scope_from_return_path(Some("/holdings/acme/work")),
            Ok(holding("acme"))
        );
        assert_eq!(
            work_role_context_key(Some("/holdings/acme")),
            Ok("/holdings/acme".to_owned())
        );
        assert_eq!(
            work_role_context_key(Some("/holdings/acme/branches/north/work")),
            Ok("/holdings/acme/branches/north".to_owned())
        );
        assert_eq!(
            work_role_context_key(Some("/holdings/acme/departments/ops/work")),
            Ok("/holdings/acme/departments/ops".to_owned())
        );
        assert_eq!(
            work_role_context_key(Some(
                "/holdings/acme/branches/north/departments/ops/payroll"
            )),
            Ok("/holdings/acme/branches/north/departments/ops".to_owned())
        );
        for from in [
            None,
            Some(""),
            Some("/login"),
            Some("/platform/erpx-management/home"),
            Some("https://evil.test/holdings/acme"),
            Some("/holdings/"),
            Some("/holdings/acme/%2f"),
        ] {
            let error = work_role_context_key(from).unwrap_err();
            assert_eq!(error.kind, FailureKind::InvalidInput, "from={from:?}");
            assert_eq!(error.code, "INVALID_RETURN_PATH", "from={from:?}");
            assert_eq!(
                error.message, "Choose a valid workspace page.",
                "from={from:?}"
            );
        }
    }

    #[test]
    fn quick_access_work_role_option_href_validation() {
        let candidate =
            |kind: &str, branch: Option<&str>, department: Option<&str>| WorkRoleOptionCandidate {
                scope_kind: kind.to_owned(),
                branch_slug: branch.map(str::to_owned),
                department_slug: department.map(str::to_owned),
            };
        assert_eq!(
            work_role_option_href("acme", &candidate("holding", None, None)),
            Ok("/holdings/acme/home".to_owned())
        );
        // Unknown kinds fall through to the holding scope, as in TypeScript.
        assert_eq!(
            work_role_option_href("acme", &candidate("platform", Some("north"), Some("ops"))),
            Ok("/holdings/acme/home".to_owned())
        );
        assert_eq!(
            work_role_option_href("acme", &candidate("branch", Some("north"), None)),
            Ok("/holdings/acme/branches/north/home".to_owned())
        );
        assert_eq!(
            work_role_option_href("acme", &candidate("department", Some("north"), Some("ops"))),
            Ok("/holdings/acme/branches/north/departments/ops/home".to_owned())
        );
        assert_eq!(
            work_role_option_href("acme", &candidate("department", Some(""), Some("ops"))),
            Ok("/holdings/acme/departments/ops/home".to_owned())
        );
        for missing in [
            candidate("branch", None, None),
            candidate("branch", Some(""), None),
            candidate("department", Some("north"), None),
            candidate("department", None, Some("")),
        ] {
            let error = work_role_option_href("acme", &missing).unwrap_err();
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(error.code, "NATIVE_WORK_ROLE_RESPONSE_INVALID");
            assert_eq!(error.message, "The native workspace path is unavailable.");
        }
    }

    #[test]
    fn quick_access_selected_work_role_option_rules() {
        let options: [(&str, i64); 3] = [("a1", 1), ("a2", 2), ("a2", 3)];
        let selection = WorkRoleSelection {
            assignment_id: "a2".to_owned(),
            assignment_version: 3,
            expires_at: 100,
        };
        let found = find_selected_work_role_option(
            &options,
            Some(&selection),
            99,
            |option| option.0,
            |option| option.1,
        );
        assert_eq!(found, Some(&("a2", 3)));
        // Expiry is strict: expires_at == now is already expired.
        assert_eq!(
            find_selected_work_role_option(
                &options,
                Some(&selection),
                100,
                |option| option.0,
                |option| option.1,
            ),
            None
        );
        assert_eq!(
            find_selected_work_role_option(&options, None, 0, |option| option.0, |option| option.1,),
            None
        );
        let wrong_version = WorkRoleSelection {
            assignment_version: 9,
            ..selection.clone()
        };
        assert_eq!(
            find_selected_work_role_option(
                &options,
                Some(&wrong_version),
                0,
                |option| option.0,
                |option| option.1,
            ),
            None
        );
    }
}
