//! Gateway native route templates for the IAM, leave, executive, commerce,
//! expenses, invoicing and calendar families.
//!
//! Canonical owner-local copy of the slice of
//! `scripts/local/native-api-paths.json` (`holdingPaths`, the `calendar`
//! holding prefix and the platform executive entry) that the development
//! gateway expands via `expandNativeApiPaths` and matches with
//! `matchesNativeTemplate`. Order follows the pin file. Each
//! `(method, path)` has exactly one family: `commerce/fulfillments/{id}/invoice`
//! The TS mirror is `domain/gateway-native-templates.ts`; both are locked
//! against the pin file by the registered runtime suites.

/// One template family in this slice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GwFamily {
    Iam,
    Leave,
    Executive,
    Commerce,
    Expenses,
    Invoicing,
    Calendar,
}

impl GwFamily {
    pub const ALL: [Self; 7] = [
        Self::Iam,
        Self::Leave,
        Self::Executive,
        Self::Commerce,
        Self::Expenses,
        Self::Invoicing,
        Self::Calendar,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Iam => "iam",
            Self::Leave => "leave",
            Self::Executive => "executive",
            Self::Commerce => "commerce",
            Self::Expenses => "expenses",
            Self::Invoicing => "invoicing",
            Self::Calendar => "calendar",
        }
    }
}

/// One holding-relative `(method, path)` template. `path` carries no leading
/// slash and uses `{param}` segments, exactly as in the pin file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GwTemplate {
    pub family: GwFamily,
    pub method: &'static str,
    pub path: &'static str,
}

const fn t(family: GwFamily, method: &'static str, path: &'static str) -> GwTemplate {
    GwTemplate {
        family,
        method,
        path,
    }
}

pub const GW_TEMPLATES: &[GwTemplate] = &[
    t(GwFamily::Executive, "GET", "executive/connections"),
    t(GwFamily::Executive, "POST", "executive/{id}/generate"),
    t(GwFamily::Executive, "POST", "executive/{id}/cancel"),
    t(GwFamily::Executive, "GET", "executive/{id}/jobs"),
    t(GwFamily::Executive, "POST", "executive/connections"),
    t(GwFamily::Executive, "GET", "executive"),
    t(GwFamily::Executive, "POST", "executive"),
    t(GwFamily::Executive, "POST", "executive/{id}/save"),
    t(GwFamily::Executive, "POST", "executive/{id}/share"),
    t(GwFamily::Executive, "POST", "executive/{id}/preview"),
    t(GwFamily::Executive, "POST", "executive/{id}/transfer"),
    t(GwFamily::Executive, "POST", "executive/{id}/revoke"),
    t(GwFamily::Executive, "POST", "executive/{id}/restore"),
    t(GwFamily::Executive, "GET", "executive/{id}/recipients"),
    t(
        GwFamily::Executive,
        "GET",
        "executive/{id}/preview-contexts",
    ),
    t(
        GwFamily::Executive,
        "GET",
        "executive/{id}/transfer-candidates",
    ),
    t(GwFamily::Executive, "GET", "executive/{id}/events"),
    t(GwFamily::Executive, "POST", "executive/ezze-demo"),
    t(GwFamily::Leave, "GET", "leave/summary"),
    t(GwFamily::Leave, "GET", "leave/admin"),
    t(GwFamily::Leave, "POST", "leave/admin"),
    t(GwFamily::Leave, "GET", "leave-requests"),
    t(GwFamily::Leave, "POST", "leave-requests"),
    t(GwFamily::Leave, "POST", "leave-requests/preview"),
    t(GwFamily::Leave, "GET", "leave-requests/{id}"),
    t(GwFamily::Leave, "PATCH", "leave-requests/{id}"),
    t(GwFamily::Leave, "POST", "leave-requests/{id}/transition"),
    t(
        GwFamily::Leave,
        "POST",
        "leave-requests/{id}/cancellation-review",
    ),
    t(GwFamily::Leave, "POST", "leave-requests/{id}/approve"),
    t(GwFamily::Expenses, "GET", "expenses"),
    t(GwFamily::Expenses, "POST", "expenses"),
    t(GwFamily::Expenses, "POST", "expenses/preview"),
    t(GwFamily::Expenses, "GET", "expenses/{id}"),
    t(GwFamily::Expenses, "POST", "expenses/{id}"),
    t(GwFamily::Expenses, "GET", "expenses/{id}/ai"),
    t(GwFamily::Expenses, "POST", "expenses/{id}/ai"),
    t(GwFamily::Expenses, "POST", "expenses/{id}/submit"),
    t(GwFamily::Expenses, "POST", "expenses/{id}/accounting"),
    t(GwFamily::Expenses, "POST", "expenses/{id}/payments"),
    t(
        GwFamily::Expenses,
        "POST",
        "expenses/{id}/payments/{paymentId}/cancel",
    ),
    t(GwFamily::Expenses, "POST", "expenses/{id}/approve"),
    t(GwFamily::Expenses, "POST", "expenses/{id}/reject"),
    t(GwFamily::Expenses, "POST", "expenses/{id}/cancel"),
    t(GwFamily::Expenses, "POST", "expenses/{id}/post"),
    t(GwFamily::Expenses, "POST", "expenses/{id}/reverse"),
    t(
        GwFamily::Expenses,
        "POST",
        "expenses/{id}/payments/{paymentId}",
    ),
    t(
        GwFamily::Expenses,
        "POST",
        "expenses/{id}/attachments/{attachmentId}/revoke",
    ),
    t(
        GwFamily::Expenses,
        "POST",
        "expenses/{id}/payments/{paymentId}/attachments/{attachmentId}/revoke",
    ),
    t(
        GwFamily::Expenses,
        "POST",
        "expenses/{id}/payments/{paymentId}/confirm",
    ),
    t(GwFamily::Iam, "GET", "iam/assignments"),
    t(GwFamily::Iam, "GET", "iam/overview"),
    t(GwFamily::Iam, "GET", "iam/my-access"),
    t(GwFamily::Iam, "GET", "iam/audit"),
    t(GwFamily::Iam, "GET", "iam/inspector"),
    t(GwFamily::Iam, "GET", "iam/matrix/export"),
    t(GwFamily::Iam, "POST", "iam/assignments/{id}/revoke"),
    t(GwFamily::Iam, "POST", "iam/connections"),
    t(GwFamily::Iam, "POST", "iam/connections/{id}/test"),
    t(GwFamily::Iam, "POST", "iam/connections/{id}/activate"),
    t(GwFamily::Iam, "POST", "iam/connections/{id}/disable"),
    t(GwFamily::Commerce, "GET", "commerce/reorder-policies"),
    t(GwFamily::Commerce, "POST", "commerce/reorder-policies"),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/reorder-policies/{id}/{action}",
    ),
    t(GwFamily::Commerce, "GET", "commerce/sales-service-products"),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/sales-service-products",
    ),
    t(GwFamily::Commerce, "GET", "commerce/posting-setup"),
    t(GwFamily::Commerce, "POST", "commerce/posting-setup"),
    t(
        GwFamily::Commerce,
        "GET",
        "commerce/sales-goods-posting-setup",
    ),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/sales-goods-posting-setup",
    ),
    t(GwFamily::Commerce, "POST", "commerce/posting-setup/charts"),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/posting-setup/accounts",
    ),
    t(GwFamily::Commerce, "POST", "commerce/posting-setup/periods"),
    t(GwFamily::Commerce, "POST", "commerce/posting-setup/rates"),
    t(
        GwFamily::Commerce,
        "GET",
        "commerce/posting-setup/prerequisites",
    ),
    t(GwFamily::Commerce, "GET", "commerce/sales-posting-setup"),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/sales-posting-setup/charts",
    ),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/sales-posting-setup/accounts",
    ),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/sales-posting-setup/periods",
    ),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/sales-posting-setup/rates",
    ),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/sales-posting-setup/defaults",
    ),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/sales-posting-setup/defaults/{id}/decide",
    ),
    t(GwFamily::Commerce, "GET", "commerce/pending-quotations"),
    t(GwFamily::Commerce, "GET", "commerce/editor-options"),
    t(GwFamily::Commerce, "GET", "commerce/quality-receipt-origin"),
    t(GwFamily::Commerce, "POST", "commerce/orders"),
    t(GwFamily::Commerce, "GET", "commerce/orders/{id}"),
    t(GwFamily::Commerce, "POST", "commerce/orders/{id}"),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/orders/{id}/transition",
    ),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/orders/{id}/reservations",
    ),
    t(GwFamily::Commerce, "POST", "commerce/orders/{id}/fulfill"),
    t(GwFamily::Commerce, "GET", "commerce/orders/{id}/fulfillments"),
    t(GwFamily::Commerce, "GET", "commerce/pricing"),
    t(GwFamily::Commerce, "POST", "commerce/returns/{id}/approve"),
    t(GwFamily::Commerce, "POST", "commerce/returns/{id}/complete"),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/purchase-orders/{id}/goods-receipts",
    ),
    t(GwFamily::Commerce, "POST", "commerce/command-plan"),
    t(GwFamily::Commerce, "POST", "commerce/lock-plan"),
    t(GwFamily::Commerce, "POST", "commerce/products"),
    t(GwFamily::Commerce, "POST", "commerce/products/{id}"),
    t(GwFamily::Commerce, "POST", "commerce/parties"),
    t(GwFamily::Commerce, "POST", "commerce/parties/{id}"),
    t(GwFamily::Commerce, "POST", "commerce/warehouses"),
    t(GwFamily::Commerce, "POST", "commerce/warehouses/{id}"),
    t(
        GwFamily::Invoicing,
        "POST",
        "commerce/fulfillments/{id}/invoice",
    ),
    t(GwFamily::Commerce, "POST", "commerce/invoices/{id}/settle"),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/fulfillments/{id}/returns",
    ),
    t(GwFamily::Commerce, "POST", "commerce/returns/{id}/reject"),
    t(GwFamily::Commerce, "POST", "commerce/pricing"),
    t(GwFamily::Commerce, "POST", "commerce/pricing/{id}/edit"),
    t(GwFamily::Commerce, "POST", "commerce/pricing/{id}"),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/fulfillments/{id}/notify",
    ),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/customer-notifications/settings",
    ),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/customer-notifications/{id}/retry",
    ),
    t(
        GwFamily::Commerce,
        "POST",
        "commerce/customer-notifications/{id}/reconcile",
    ),
    t(GwFamily::Invoicing, "GET", "finance/invoices"),
    t(GwFamily::Invoicing, "GET", "finance/sales/invoices"),
    t(GwFamily::Invoicing, "POST", "finance/sales/invoices"),
    t(GwFamily::Invoicing, "GET", "finance/invoices/{id}"),
    t(GwFamily::Invoicing, "POST", "finance/invoices/{id}"),
    t(GwFamily::Invoicing, "POST", "finance/invoices/{id}/void"),
    t(GwFamily::Invoicing, "POST", "finance/invoices/{id}/post"),
    t(
        GwFamily::Invoicing,
        "POST",
        "finance/invoices/{id}/confirm-no-charge",
    ),
    t(
        GwFamily::Invoicing,
        "GET",
        "finance/invoices/{id}/workspace",
    ),
    t(GwFamily::Iam, "POST", "iam/roles"),
    t(GwFamily::Iam, "POST", "iam/reviews/{id}/decide"),
    t(GwFamily::Iam, "POST", "iam/access-reviews"),
    t(GwFamily::Iam, "POST", "iam/access-reviews/{id}/cancel"),
    t(GwFamily::Iam, "POST", "iam/access-review-items/{id}/decide"),
    t(GwFamily::Iam, "POST", "iam/user-management/preview"),
    t(GwFamily::Iam, "POST", "iam/user-management/save"),
    t(
        GwFamily::Iam,
        "POST",
        "iam/user-management/reviews/{id}/decide",
    ),
    t(GwFamily::Iam, "GET", "iam/people-relationships"),
    t(GwFamily::Iam, "POST", "iam/people-relationships/preview"),
    t(GwFamily::Iam, "POST", "iam/people-relationships/apply"),
    t(GwFamily::Iam, "GET", "iam/directory-operations"),
    t(GwFamily::Iam, "GET", "iam/people-access"),
    t(GwFamily::Iam, "POST", "iam/people-access/preview"),
    t(GwFamily::Iam, "POST", "iam/people-access/apply"),
    t(GwFamily::Calendar, "GET", "calendar"),
    t(GwFamily::Calendar, "GET", "calendar/availability"),
    t(GwFamily::Calendar, "GET", "calendar/announcements"),
    t(GwFamily::Calendar, "GET", "calendar/appointments"),
    t(GwFamily::Calendar, "GET", "calendar/hierarchy"),
    t(GwFamily::Calendar, "POST", "calendar/announcements"),
    t(GwFamily::Calendar, "POST", "calendar/appointments"),
    t(GwFamily::Calendar, "POST", "calendar"),
    t(GwFamily::Calendar, "POST", "calendar/tasks"),
    t(GwFamily::Calendar, "POST", "calendar/shifts"),
    t(GwFamily::Invoicing, "POST", "billing/invoices"),
    t(
        GwFamily::Invoicing,
        "POST",
        "billing/invoices/{invoice_id}/update",
    ),
    t(
        GwFamily::Invoicing,
        "POST",
        "billing/invoices/{invoice_id}/finalize",
    ),
    t(
        GwFamily::Invoicing,
        "POST",
        "billing/invoices/{invoice_id}/void",
    ),
    t(GwFamily::Executive, "GET", "executive/{id}"),
    t(GwFamily::Executive, "POST", "executive/{id}"),
    t(GwFamily::Executive, "GET", "executive/{id}/data"),
    t(GwFamily::Executive, "GET", "executive/{id}/context"),
    t(GwFamily::Executive, "GET", "executive/{id}/evidence"),
    t(
        GwFamily::Executive,
        "GET",
        "executive/{id}/evidence/{metric}/{recordId}",
    ),
    t(GwFamily::Iam, "GET", "iam/user-management"),
];

/// Holding prefixes: any method at or under the prefix is native. Mirrors the
/// pin file's `holdingPrefixes` entry for this slice (`calendar`).
pub const GW_PREFIXES: &[(GwFamily, &str)] = &[(GwFamily::Calendar, "calendar")];

/// Platform-host templates in this slice, verbatim from the pin file.
pub const GW_PLATFORM: &[(&str, &str, &str)] = &[
    ("admin.jesadakorn.com", "GET", "/api/v1/platform/executive"),
    (
        "erpx-internal.jesadakorn.com",
        "GET",
        "/api/v1/platform/executive",
    ),
    ("acme.jesadakorn.com", "GET", "/api/mcp/executive"),
    ("acme.jesadakorn.com", "POST", "/api/mcp/executive"),
    ("acme.jesadakorn.com", "DELETE", "/api/mcp/executive"),
    ("northstar.jesadakorn.com", "GET", "/api/mcp/executive"),
    ("northstar.jesadakorn.com", "POST", "/api/mcp/executive"),
    ("northstar.jesadakorn.com", "DELETE", "/api/mcp/executive"),
    ("admin.jesadakorn.com", "GET", "/api/mcp/executive"),
    ("admin.jesadakorn.com", "POST", "/api/mcp/executive"),
    ("admin.jesadakorn.com", "DELETE", "/api/mcp/executive"),
    ("ezze-dev.jesadakorn.com", "GET", "/api/mcp/executive"),
    ("ezze-dev.jesadakorn.com", "POST", "/api/mcp/executive"),
    ("ezze-dev.jesadakorn.com", "DELETE", "/api/mcp/executive"),
];

pub fn gw_count(family: GwFamily) -> usize {
    GW_TEMPLATES.iter().filter(|x| x.family == family).count()
}

fn is_param(part: &str) -> bool {
    let Some(inner) = part.strip_prefix('{').and_then(|s| s.strip_suffix('}')) else {
        return false;
    };
    let mut chars = inner.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Percent-decode one segment like `decodeURIComponent`: malformed escapes or
/// non-UTF-8 results fail closed.
fn decoded(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Mirror of the gateway `matchesNativeTemplate`: equal segment counts, literal
/// segments equal, `{param}` segments decode to a non-empty id that is not
/// `.`/`..` and carries no `/` or `\`.
pub fn gw_template_matches(template: &str, path: &str) -> bool {
    let pattern: Vec<&str> = template.split('/').collect();
    let segments: Vec<&str> = path.split('/').collect();
    if pattern.len() != segments.len() {
        return false;
    }
    pattern.iter().zip(&segments).all(|(part, segment)| {
        if !is_param(part) {
            return *part == *segment;
        }
        match decoded(segment) {
            Some(id) => !id.is_empty() && id != "." && id != ".." && !id.contains(['/', '\\']),
            None => false,
        }
    })
}

/// True when `path` (holding-relative, query already stripped) is native for
/// `method` under this slice: an exact template, or at/under a slice prefix.
pub fn gw_is_native(method: &str, path: &str) -> bool {
    if GW_TEMPLATES
        .iter()
        .any(|x| x.method == method && gw_template_matches(x.path, path))
    {
        return true;
    }
    GW_PREFIXES
        .iter()
        .any(|(_, prefix)| path == *prefix || path.starts_with(&format!("{prefix}/")))
}

/// Expand this slice into gateway env entries for one holding host, mirroring
/// `expandNativeApiPaths`: prefixes first, then templates in pin order. The
/// platform entries are host-fixed and always appended.
pub fn gw_expand(hostname: &str, slug: &str) -> Vec<String> {
    let mut entries = Vec::new();
    for (_, prefix) in GW_PREFIXES {
        entries.push(format!("{hostname}|/api/v1/holdings/{slug}/{prefix}"));
    }
    for x in GW_TEMPLATES {
        entries.push(format!(
            "{hostname}|{}|/api/v1/holdings/{slug}/{}",
            x.method, x.path
        ));
    }
    for (host, method, path) in GW_PLATFORM {
        entries.push(format!("{host}|{method}|{path}"));
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iam_directory_people_access_scope() {
        assert!(gw_is_native("GET", "iam/directory-operations"));
        assert!(gw_is_native("GET", "iam/people-access"));
        assert_eq!(
            GW_TEMPLATES
                .iter()
                .filter(|x| x.family == GwFamily::Iam && x.method == "GET")
                .filter(|x| {
                    x.path == "iam/directory-operations" || x.path == "iam/people-access"
                })
                .count(),
            2
        );
        assert_eq!(GW_TEMPLATES.len(), 159);
        assert_eq!(gw_count(GwFamily::Iam), 27);
        assert!(!gw_is_native("POST", "iam/directory-operations"));
        assert!(!gw_is_native("POST", "iam/people-access"));
        assert!(!gw_is_native("DELETE", "iam/people-access"));
        assert!(!gw_is_native("GET", "iam/directory-operations/extra"));
        assert!(!gw_is_native("GET", "iam/people-access/preview"));
        assert!(!gw_is_native("GET", "iam/people-accessx"));
        assert!(!gw_is_native("GET", "iam"));
    }
}
