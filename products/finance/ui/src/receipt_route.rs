use std::fmt;

const MAX_RAW_LEN: usize = 24_576;
const MAX_SLUG_LEN: usize = 128;
const MAX_ID_LEN: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptRouteError {
    Malformed,
    UnknownRoute,
    InvalidHoldingSlug,
    InvalidScope,
    ScopeMismatch,
    InvalidId,
    InvalidQuery,
    FormNotAccepted,
}

impl fmt::Display for ReceiptRouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            ReceiptRouteError::Malformed => "malformed receipt route",
            ReceiptRouteError::UnknownRoute => "unknown receipt route",
            ReceiptRouteError::InvalidHoldingSlug => "invalid holding slug",
            ReceiptRouteError::InvalidScope => "invalid receipt route scope",
            ReceiptRouteError::ScopeMismatch => "receipt route holding mismatch",
            ReceiptRouteError::InvalidId => "invalid receipt identifier",
            ReceiptRouteError::InvalidQuery => "invalid receipt route query",
            ReceiptRouteError::FormNotAccepted => "receipt route form not accepted",
        };
        f.write_str(message)
    }
}

impl std::error::Error for ReceiptRouteError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptRouteForm {
    HoldingsDocuments,
    HoldingsSales,
    ShortDocuments,
    ShortSales,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiptRoutePolicy {
    pub holdings_documents: bool,
    pub holdings_sales: bool,
    pub short_documents: bool,
    pub short_sales: bool,
}

impl ReceiptRoutePolicy {
    pub const CANONICAL: Self = Self {
        holdings_documents: true,
        holdings_sales: false,
        short_documents: false,
        short_sales: false,
    };

    pub const LEGACY: Self = Self {
        holdings_documents: true,
        holdings_sales: true,
        short_documents: true,
        short_sales: true,
    };

    pub const fn allows(self, form: ReceiptRouteForm) -> bool {
        match form {
            ReceiptRouteForm::HoldingsDocuments => self.holdings_documents,
            ReceiptRouteForm::HoldingsSales => self.holdings_sales,
            ReceiptRouteForm::ShortDocuments => self.short_documents,
            ReceiptRouteForm::ShortSales => self.short_sales,
        }
    }
}

fn slug_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_SLUG_LEN
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

fn id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ID_LEN
        && value != "."
        && value != ".."
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_part(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex_value)?;
            let low = bytes.get(index + 2).copied().and_then(hex_value)?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn query_ok(raw: Option<&str>) -> Result<(), ReceiptRouteError> {
    let Some(raw) = raw else {
        return Ok(());
    };
    let mut section_seen = false;
    let mut tab_seen = false;
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        let key = decode_part(key).ok_or(ReceiptRouteError::InvalidQuery)?;
        match key.as_str() {
            "recordSection" | "section" => {
                let value = decode_part(value).ok_or(ReceiptRouteError::InvalidQuery)?;
                if section_seen || value != "overview" {
                    return Err(ReceiptRouteError::InvalidQuery);
                }
                section_seen = true;
            }
            "tab" => {
                let value = decode_part(value).ok_or(ReceiptRouteError::InvalidQuery)?;
                if tab_seen || value != "receipts" {
                    return Err(ReceiptRouteError::InvalidQuery);
                }
                tab_seen = true;
            }
            _ => {}
        }
    }
    Ok(())
}

fn checked_scope(
    branch: Option<&str>,
    department: Option<&str>,
) -> Result<(Option<String>, Option<String>), ReceiptRouteError> {
    if branch.is_some_and(|value| !slug_ok(value))
        || department.is_some_and(|value| !slug_ok(value))
    {
        return Err(ReceiptRouteError::InvalidScope);
    }
    Ok((branch.map(str::to_owned), department.map(str::to_owned)))
}

fn classify(
    tail: &[&str],
    documents_form: ReceiptRouteForm,
    sales_form: ReceiptRouteForm,
) -> Result<(ReceiptRouteForm, Option<String>), ReceiptRouteError> {
    let (form, at) = match tail {
        ["documents", "sales", "receipts", ..] => (documents_form, 3),
        ["sales", "receipts", ..] => (sales_form, 2),
        _ => return Err(ReceiptRouteError::UnknownRoute),
    };
    match tail.len() - at {
        0 => Ok((form, None)),
        1 => Ok((form, Some(tail[at].to_owned()))),
        _ => Err(ReceiptRouteError::UnknownRoute),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReceiptRoute {
    #[non_exhaustive]
    List {
        holding_slug: String,
        branch: Option<String>,
        department: Option<String>,
        form: ReceiptRouteForm,
    },
    #[non_exhaustive]
    Detail {
        holding_slug: String,
        branch: Option<String>,
        department: Option<String>,
        receipt_id: String,
        form: ReceiptRouteForm,
    },
}

impl ReceiptRoute {
    pub fn list(
        holding_slug: impl Into<String>,
        branch: Option<&str>,
        department: Option<&str>,
    ) -> Result<Self, ReceiptRouteError> {
        let holding_slug = holding_slug.into();
        if !slug_ok(&holding_slug) {
            return Err(ReceiptRouteError::InvalidHoldingSlug);
        }
        let (branch, department) = checked_scope(branch, department)?;
        Ok(Self::List {
            holding_slug,
            branch,
            department,
            form: ReceiptRouteForm::HoldingsDocuments,
        })
    }

    pub fn detail(
        holding_slug: impl Into<String>,
        branch: Option<&str>,
        department: Option<&str>,
        receipt_id: impl Into<String>,
    ) -> Result<Self, ReceiptRouteError> {
        let holding_slug = holding_slug.into();
        if !slug_ok(&holding_slug) {
            return Err(ReceiptRouteError::InvalidHoldingSlug);
        }
        let (branch, department) = checked_scope(branch, department)?;
        let receipt_id = receipt_id.into();
        if !id_ok(&receipt_id) {
            return Err(ReceiptRouteError::InvalidId);
        }
        Ok(Self::Detail {
            holding_slug,
            branch,
            department,
            receipt_id,
            form: ReceiptRouteForm::HoldingsDocuments,
        })
    }

    pub fn parse(
        raw: &str,
        holding_slug: &str,
        policy: ReceiptRoutePolicy,
    ) -> Result<Self, ReceiptRouteError> {
        if !slug_ok(holding_slug) {
            return Err(ReceiptRouteError::InvalidHoldingSlug);
        }
        if raw.is_empty() || raw.len() > MAX_RAW_LEN {
            return Err(ReceiptRouteError::Malformed);
        }
        if !raw.starts_with('/') || raw.starts_with("//") {
            return Err(ReceiptRouteError::UnknownRoute);
        }
        if raw
            .bytes()
            .any(|byte| byte <= 0x20 || byte >= 0x7f || byte == b'\\')
        {
            return Err(ReceiptRouteError::Malformed);
        }
        let before_fragment = raw.split('#').next().unwrap_or_default();
        let (path, query) = match before_fragment.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (before_fragment, None),
        };
        query_ok(query)?;
        let mut segments: Vec<&str> = path.split('/').collect();
        if segments.iter().skip(1).any(|segment| segment.is_empty()) {
            return Err(ReceiptRouteError::Malformed);
        }
        if matches!(segments.get(1).copied(), Some("dom") | Some("blitz")) {
            segments.remove(1);
        }
        let parts: Vec<&str> = segments[1..].to_vec();
        let (slug, branch, department, tail) = match parts.first().copied() {
            Some("holdings") => {
                let slug = parts.get(1).copied().ok_or(ReceiptRouteError::UnknownRoute)?;
                let rest = &parts[2..];
                let (branch, department, at) = match rest.first().copied() {
                    Some("finance") => (None, None, 1),
                    Some("branches") => {
                        match (
                            rest.get(1).copied(),
                            rest.get(2).copied(),
                            rest.get(3).copied(),
                        ) {
                            (Some(branch), Some("finance"), _) => (Some(branch), None, 3),
                            (Some(branch), Some("departments"), Some(department))
                                if rest.get(4).copied() == Some("finance") =>
                            {
                                (Some(branch), Some(department), 5)
                            }
                            _ => return Err(ReceiptRouteError::UnknownRoute),
                        }
                    }
                    Some("departments") => match (rest.get(1).copied(), rest.get(2).copied()) {
                        (Some(department), Some("finance")) => (None, Some(department), 3),
                        _ => return Err(ReceiptRouteError::UnknownRoute),
                    },
                    _ => return Err(ReceiptRouteError::UnknownRoute),
                };
                (slug, branch, department, &rest[at..])
            }
            Some("finance") => {
                let slug = parts.get(1).copied().ok_or(ReceiptRouteError::UnknownRoute)?;
                (slug, None, None, &parts[2..])
            }
            _ => return Err(ReceiptRouteError::UnknownRoute),
        };
        let (documents_form, sales_form) = if parts.first().copied() == Some("holdings") {
            (
                ReceiptRouteForm::HoldingsDocuments,
                ReceiptRouteForm::HoldingsSales,
            )
        } else {
            (
                ReceiptRouteForm::ShortDocuments,
                ReceiptRouteForm::ShortSales,
            )
        };
        let (form, receipt_id) = classify(tail, documents_form, sales_form)?;
        if !slug_ok(slug) {
            return Err(ReceiptRouteError::InvalidHoldingSlug);
        }
        if slug != holding_slug {
            return Err(ReceiptRouteError::ScopeMismatch);
        }
        if branch.is_some_and(|value| !slug_ok(value))
            || department.is_some_and(|value| !slug_ok(value))
        {
            return Err(ReceiptRouteError::InvalidScope);
        }
        if let Some(receipt_id) = receipt_id.as_deref() {
            if !id_ok(receipt_id) {
                return Err(ReceiptRouteError::InvalidId);
            }
        }
        if !policy.allows(form) {
            return Err(ReceiptRouteError::FormNotAccepted);
        }
        Ok(match receipt_id {
            Some(receipt_id) => Self::Detail {
                holding_slug: slug.to_owned(),
                branch: branch.map(str::to_owned),
                department: department.map(str::to_owned),
                receipt_id,
                form,
            },
            None => Self::List {
                holding_slug: slug.to_owned(),
                branch: branch.map(str::to_owned),
                department: department.map(str::to_owned),
                form,
            },
        })
    }

    pub fn holding_slug(&self) -> &str {
        match self {
            Self::List { holding_slug, .. } | Self::Detail { holding_slug, .. } => holding_slug,
        }
    }

    pub fn branch(&self) -> Option<&str> {
        match self {
            Self::List { branch, .. } | Self::Detail { branch, .. } => branch.as_deref(),
        }
    }

    pub fn department(&self) -> Option<&str> {
        match self {
            Self::List { department, .. } | Self::Detail { department, .. } => {
                department.as_deref()
            }
        }
    }

    pub fn receipt_id(&self) -> Option<&str> {
        match self {
            Self::List { .. } => None,
            Self::Detail { receipt_id, .. } => Some(receipt_id),
        }
    }

    pub fn form(&self) -> ReceiptRouteForm {
        match self {
            Self::List { form, .. } | Self::Detail { form, .. } => *form,
        }
    }

    pub fn is_detail(&self) -> bool {
        matches!(self, Self::Detail { .. })
    }

    pub fn href(&self) -> String {
        self.href_for(ReceiptRouteForm::HoldingsDocuments)
            .unwrap_or_default()
    }

    pub fn href_for(&self, form: ReceiptRouteForm) -> Option<String> {
        let (holding_slug, branch, department, receipt_id) = match self {
            Self::List {
                holding_slug,
                branch,
                department,
                ..
            } => (holding_slug, branch.as_deref(), department.as_deref(), None),
            Self::Detail {
                holding_slug,
                branch,
                department,
                receipt_id,
                ..
            } => (
                holding_slug,
                branch.as_deref(),
                department.as_deref(),
                Some(receipt_id.as_str()),
            ),
        };
        if !slug_ok(holding_slug)
            || branch.is_some_and(|value| !slug_ok(value))
            || department.is_some_and(|value| !slug_ok(value))
            || receipt_id.is_some_and(|value| !id_ok(value))
        {
            return None;
        }
        let scope = match (branch, department) {
            (Some(branch), Some(department)) => format!("/branches/{branch}/departments/{department}"),
            (Some(branch), None) => format!("/branches/{branch}"),
            (None, Some(department)) => format!("/departments/{department}"),
            (None, None) => String::new(),
        };
        let tail = match receipt_id {
            Some(receipt_id) => format!("receipts/{receipt_id}"),
            None => "receipts".to_owned(),
        };
        match form {
            ReceiptRouteForm::HoldingsDocuments => {
                Some(format!("/holdings/{holding_slug}{scope}/finance/documents/sales/{tail}"))
            }
            ReceiptRouteForm::HoldingsSales => {
                Some(format!("/holdings/{holding_slug}{scope}/finance/sales/{tail}"))
            }
            ReceiptRouteForm::ShortDocuments if branch.is_none() && department.is_none() => {
                Some(format!("/finance/{holding_slug}/documents/sales/{tail}"))
            }
            ReceiptRouteForm::ShortSales if branch.is_none() && department.is_none() => {
                Some(format!("/finance/{holding_slug}/sales/{tail}"))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(raw: &str) -> Result<ReceiptRoute, ReceiptRouteError> {
        ReceiptRoute::parse(raw, "acme", ReceiptRoutePolicy::LEGACY)
    }

    #[test]
    fn canonical_scopes_round_trip() {
        for raw in [
            "/holdings/acme/finance/documents/sales/receipts",
            "/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/finance/documents/sales/receipts",
            "/holdings/acme/branches/bangkok/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/departments/ops/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/receipts",
            "/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/receipts/rcpt-1",
        ] {
            let route = parse(raw).expect("canonical receipt route");
            assert_eq!(route.href(), raw, "{raw}");
            assert_eq!(route.form(), ReceiptRouteForm::HoldingsDocuments, "{raw}");
            assert_eq!(route.holding_slug(), "acme", "{raw}");
        }
        let scoped =
            parse("/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/receipts/rcpt-1")
                .expect("scoped detail");
        assert_eq!(scoped.branch(), Some("bangkok"));
        assert_eq!(scoped.department(), Some("ops"));
        assert_eq!(scoped.receipt_id(), Some("rcpt-1"));
        assert!(scoped.is_detail());
        let list = parse("/holdings/acme/finance/documents/sales/receipts").expect("list");
        assert!(!list.is_detail());
        assert_eq!(list.receipt_id(), None);
        assert_eq!(list.branch(), None);
        assert_eq!(list.department(), None);
    }

    #[test]
    fn legacy_forms_parse_and_canonicalize() {
        let holdings_sales =
            parse("/holdings/acme/branches/bangkok/finance/sales/receipts/rcpt-1").expect("sales");
        assert_eq!(holdings_sales.form(), ReceiptRouteForm::HoldingsSales);
        assert_eq!(
            holdings_sales.href(),
            "/holdings/acme/branches/bangkok/finance/documents/sales/receipts/rcpt-1"
        );
        let short_documents = parse("/finance/acme/documents/sales/receipts").expect("short");
        assert_eq!(short_documents.form(), ReceiptRouteForm::ShortDocuments);
        assert_eq!(
            short_documents.href(),
            "/holdings/acme/finance/documents/sales/receipts"
        );
        assert_eq!(
            short_documents.href_for(ReceiptRouteForm::ShortDocuments).as_deref(),
            Some("/finance/acme/documents/sales/receipts")
        );
        let short_sales =
            parse("/blitz/finance/acme/sales/receipts/rcpt-1").expect("short sales");
        assert_eq!(short_sales.form(), ReceiptRouteForm::ShortSales);
        assert_eq!(
            short_sales.href_for(ReceiptRouteForm::ShortSales).as_deref(),
            Some("/finance/acme/sales/receipts/rcpt-1")
        );
        assert_eq!(
            holdings_sales.href_for(ReceiptRouteForm::ShortSales),
            None
        );
        assert!(parse("/dom/holdings/acme/finance/documents/sales/receipts/rcpt-1").is_ok());
        for raw in [
            "/holdings/acme/finance/sales/receipts",
            "/holdings/acme/finance/sales/receipts/rcpt-1",
            "/finance/acme/documents/sales/receipts/rcpt-1",
            "/finance/acme/sales/receipts",
        ] {
            assert_eq!(
                ReceiptRoute::parse(raw, "acme", ReceiptRoutePolicy::CANONICAL),
                Err(ReceiptRouteError::FormNotAccepted),
                "{raw}"
            );
        }
        assert!(ReceiptRoute::parse(
            "/holdings/acme/finance/documents/sales/receipts",
            "acme",
            ReceiptRoutePolicy::CANONICAL
        )
        .is_ok());
    }

    #[test]
    fn rejects_unsafe_segments_and_scope_mismatch() {
        assert_eq!(
            parse("/holdings/other/finance/documents/sales/receipts/rcpt-1"),
            Err(ReceiptRouteError::ScopeMismatch)
        );
        assert_eq!(
            parse("/holdings/ACME/finance/documents/sales/receipts"),
            Err(ReceiptRouteError::InvalidHoldingSlug)
        );
        assert_eq!(
            parse("/holdings/acme/branches/Bangkok/finance/documents/sales/receipts"),
            Err(ReceiptRouteError::InvalidScope)
        );
        assert_eq!(
            parse("/holdings/acme/finance/documents/sales/receipts/%2e%2e"),
            Err(ReceiptRouteError::InvalidId)
        );
        assert_eq!(
            parse("/holdings/acme/finance/documents/sales/receipts/.."),
            Err(ReceiptRouteError::InvalidId)
        );
        assert_eq!(
            parse(&format!(
                "/holdings/acme/finance/documents/sales/receipts/{}",
                "a".repeat(129)
            )),
            Err(ReceiptRouteError::InvalidId)
        );
        assert_eq!(
            parse("/holdings/acme/finance/documents/sales/receipts/has space"),
            Err(ReceiptRouteError::Malformed)
        );
        assert_eq!(
            parse("/holdings/acme/finance/documents/sales/receipts/"),
            Err(ReceiptRouteError::Malformed)
        );
        for raw in [
            "/holdings/acme/finance/documents/sales/receipts/rcpt-1/extra",
            "/holdings/acme/@record/finance/documents/sales/receipts",
            "/holdings/acme/branches/finance/documents/sales/receipts",
            "/holdings/acme/branches/bangkok/@record/finance/documents/sales/receipts",
            "/holdings/acme/finance/documents/sales/orders",
            "/dom/dom/holdings/acme/finance/documents/sales/receipts",
            "holdings/acme/finance/documents/sales/receipts",
            "/holdings/acme/finance/documents/sales/receipts/rcpt-1/overview",
        ] {
            assert_eq!(parse(raw), Err(ReceiptRouteError::UnknownRoute), "{raw}");
        }
    }

    #[test]
    fn query_rules_match_launcher_gates() {
        for raw in [
            "/holdings/acme/finance/documents/sales/receipts/rcpt-1?tab=receipts#detail",
            "/holdings/acme/finance/documents/sales/receipts?recordSection=overview",
            "/holdings/acme/finance/documents/sales/receipts?section=overview&tab=receipts",
            "/holdings/acme/finance/documents/sales/receipts/rcpt-1?access_token=synthetic",
        ] {
            assert!(parse(raw).is_ok(), "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/documents/sales/receipts?recordSection=bogus",
            "/holdings/acme/finance/documents/sales/receipts?recordSection=overview&recordSection=overview",
            "/holdings/acme/finance/documents/sales/receipts?recordSection=overview&section=overview",
            "/holdings/acme/finance/documents/sales/receipts?tab=orders",
            "/holdings/acme/finance/documents/sales/receipts?tab=receipts&tab=receipts",
        ] {
            assert_eq!(parse(raw), Err(ReceiptRouteError::InvalidQuery), "{raw}");
        }
    }

    #[test]
    fn constructors_validate_and_build_canonical() {
        let detail = ReceiptRoute::detail("acme", Some("bangkok"), Some("ops"), "rcpt-1")
            .expect("detail");
        assert_eq!(
            detail.href(),
            "/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/receipts/rcpt-1"
        );
        let list = ReceiptRoute::list("acme", None, Some("ops")).expect("list");
        assert_eq!(
            list.href(),
            "/holdings/acme/departments/ops/finance/documents/sales/receipts"
        );
        assert_eq!(
            ReceiptRoute::detail("ACME", None, None, "rcpt-1"),
            Err(ReceiptRouteError::InvalidHoldingSlug)
        );
        assert_eq!(
            ReceiptRoute::detail("acme", Some("a/b"), None, "rcpt-1"),
            Err(ReceiptRouteError::InvalidScope)
        );
        assert_eq!(
            ReceiptRoute::detail("acme", None, None, ".."),
            Err(ReceiptRouteError::InvalidId)
        );
        assert_eq!(
            ReceiptRoute::list("acme", None, Some("")),
            Err(ReceiptRouteError::InvalidScope)
        );
    }

    #[test]
    fn forged_variants_emit_no_href() {
        let forged = [
            ReceiptRoute::List {
                holding_slug: "acme/../../evil".to_owned(),
                branch: None,
                department: None,
                form: ReceiptRouteForm::HoldingsDocuments,
            },
            ReceiptRoute::List {
                holding_slug: "acme".to_owned(),
                branch: Some("../evil".to_owned()),
                department: None,
                form: ReceiptRouteForm::HoldingsDocuments,
            },
            ReceiptRoute::List {
                holding_slug: "acme".to_owned(),
                branch: None,
                department: Some("ops/../../evil".to_owned()),
                form: ReceiptRouteForm::HoldingsDocuments,
            },
            ReceiptRoute::Detail {
                holding_slug: "acme".to_owned(),
                branch: None,
                department: None,
                receipt_id: "../evil".to_owned(),
                form: ReceiptRouteForm::HoldingsDocuments,
            },
            ReceiptRoute::Detail {
                holding_slug: "acme".to_owned(),
                branch: None,
                department: None,
                receipt_id: "a/b".to_owned(),
                form: ReceiptRouteForm::HoldingsDocuments,
            },
            ReceiptRoute::Detail {
                holding_slug: "acme".to_owned(),
                branch: None,
                department: None,
                receipt_id: "..".to_owned(),
                form: ReceiptRouteForm::HoldingsDocuments,
            },
        ];
        for route in &forged {
            for form in [
                ReceiptRouteForm::HoldingsDocuments,
                ReceiptRouteForm::HoldingsSales,
                ReceiptRouteForm::ShortDocuments,
                ReceiptRouteForm::ShortSales,
            ] {
                assert_eq!(route.href_for(form), None);
            }
            assert_eq!(route.href(), "");
        }
        let valid = ReceiptRoute::List {
            holding_slug: "acme".to_owned(),
            branch: None,
            department: None,
            form: ReceiptRouteForm::HoldingsDocuments,
        };
        assert_eq!(
            valid.href(),
            "/holdings/acme/finance/documents/sales/receipts"
        );
    }
}
