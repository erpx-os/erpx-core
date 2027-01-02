use std::fmt;
use std::str::FromStr;

use erpx_client::wire::escape;

const MAX_RAW_LEN: usize = 24_576;
const MAX_FORM_ID_LEN: usize = 200;
const MAX_OPAQUE_UTF16: usize = 200;
const MAX_ATTEMPT_UTF16: usize = 200;
const MAX_ENROLL_TOKEN_UTF16: usize = 8_000;
const MAX_CONTINUE_HOLDING_LEN: usize = 100;
const MAX_CONTINUE_SHARE_LEN: usize = 200;
const MAX_TICKET_BINDING_LEN: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublicRouteError {
    Malformed,
    UnknownRoute,
    InvalidHoldingSlug,
    InvalidId,
    InvalidQuery,
    InvalidToken,
}

impl fmt::Display for PublicRouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            PublicRouteError::Malformed => "malformed public route",
            PublicRouteError::UnknownRoute => "unknown public route",
            PublicRouteError::InvalidHoldingSlug => "invalid holding slug",
            PublicRouteError::InvalidId => "invalid public route identifier",
            PublicRouteError::InvalidQuery => "invalid public route query",
            PublicRouteError::InvalidToken => "invalid public route token",
        };
        f.write_str(message)
    }
}

impl std::error::Error for PublicRouteError {}

#[derive(Clone, PartialEq, Eq)]
pub struct AttemptToken(String);

impl AttemptToken {
    pub fn new(value: impl Into<String>) -> Result<Self, PublicRouteError> {
        let value = value.into();
        if valid_attempt_token(&value) {
            Ok(Self(value))
        } else {
            Err(PublicRouteError::InvalidToken)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for AttemptToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("AttemptToken").field(&"***").finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct EnrollToken(String);

impl EnrollToken {
    pub fn new(value: impl Into<String>) -> Result<Self, PublicRouteError> {
        let value = value.into();
        if valid_enroll_token(&value) {
            Ok(Self(value))
        } else {
            Err(PublicRouteError::InvalidToken)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for EnrollToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("EnrollToken").field(&"***").finish()
    }
}

fn valid_form_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_FORM_ID_LEN
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn valid_property_id(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= MAX_OPAQUE_UTF16
        && !value.contains("/")
        && !value.contains("\\")
        && !value.chars().any(char::is_control)
        && value != "."
        && value != ".."
}

fn valid_share_id(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= MAX_OPAQUE_UTF16
        && !value.contains("/")
        && !value.chars().any(char::is_control)
}

fn valid_ticket_binding(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_TICKET_BINDING_LEN
        && !value.contains("/")
        && !value.chars().any(char::is_control)
}

fn valid_continue_token(value: &str, max_len: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn valid_attempt_token(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= MAX_ATTEMPT_UTF16
        && !value
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
}

fn valid_enroll_token(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= MAX_ENROLL_TOKEN_UTF16
        && !value.chars().any(char::is_control)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn has_percent_triplet(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() < 3 {
        return false;
    }
    (0..bytes.len() - 2).any(|index| {
        bytes[index] == b'%'
            && hex_value(bytes[index + 1]).is_some()
            && hex_value(bytes[index + 2]).is_some()
    })
}

fn decode_component(
    raw: &str,
    plus_as_space: bool,
    in_path: bool,
) -> Result<String, PublicRouteError> {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                if index + 2 >= bytes.len() {
                    return Err(PublicRouteError::Malformed);
                }
                let high = hex_value(bytes[index + 1]).ok_or(PublicRouteError::Malformed)?;
                let low = hex_value(bytes[index + 2]).ok_or(PublicRouteError::Malformed)?;
                decoded.push((high << 4) | low);
                index += 3;
            }
            b'+' if plus_as_space => {
                decoded.push(b' ');
                index += 1;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    let decoded = String::from_utf8(decoded).map_err(|_| PublicRouteError::Malformed)?;
    if decoded.chars().any(char::is_control) || has_percent_triplet(&decoded) {
        return Err(PublicRouteError::Malformed);
    }
    if in_path
        && (decoded.contains("/") || decoded.contains("\\") || decoded == "." || decoded == "..")
    {
        return Err(PublicRouteError::Malformed);
    }
    Ok(decoded)
}

fn parse_query(raw: &str) -> Result<Vec<(String, String)>, PublicRouteError> {
    if raw.is_empty() {
        return Err(PublicRouteError::InvalidQuery);
    }
    let mut pairs = Vec::new();
    for pair in raw.split("&") {
        if pair.is_empty() {
            return Err(PublicRouteError::InvalidQuery);
        }
        let (key, value) = pair.split_once("=").ok_or(PublicRouteError::InvalidQuery)?;
        pairs.push((
            decode_component(key, true, false)?,
            decode_component(value, true, false)?,
        ));
    }
    Ok(pairs)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PublicRoute {
    PublicForm {
        holding_slug: String,
        form_id: String,
    },
    BookingCatalog {
        holding_slug: String,
    },
    BookingProperty {
        holding_slug: String,
        property_id: String,
        attempt: Option<AttemptToken>,
    },
    BookingManage {
        holding_slug: String,
    },
    TicketList {
        holding_slug: String,
        binding_id: Option<String>,
    },
    PortalEnroll {
        token: Option<EnrollToken>,
    },
    LegalPortal {
        holding_slug: String,
        share_id: Option<String>,
    },
    LegalEnroll {
        token: Option<EnrollToken>,
    },
    LegalContinue {
        holding_slug: String,
        share_id: String,
    },
}

impl PublicRoute {
    pub fn public_form(
        holding_slug: impl Into<String>,
        form_id: impl Into<String>,
    ) -> Result<Self, PublicRouteError> {
        let holding_slug = holding_slug.into();
        let form_id = form_id.into();
        if !erpx_client::slug(&holding_slug) {
            return Err(PublicRouteError::InvalidHoldingSlug);
        }
        if !valid_form_id(&form_id) {
            return Err(PublicRouteError::InvalidId);
        }
        Ok(Self::PublicForm {
            holding_slug,
            form_id,
        })
    }

    pub fn booking_catalog(holding_slug: impl Into<String>) -> Result<Self, PublicRouteError> {
        let holding_slug = holding_slug.into();
        if !erpx_client::slug(&holding_slug) {
            return Err(PublicRouteError::InvalidHoldingSlug);
        }
        Ok(Self::BookingCatalog { holding_slug })
    }

    pub fn booking_property(
        holding_slug: impl Into<String>,
        property_id: impl Into<String>,
        attempt: Option<AttemptToken>,
    ) -> Result<Self, PublicRouteError> {
        let holding_slug = holding_slug.into();
        let property_id = property_id.into();
        if !erpx_client::slug(&holding_slug) {
            return Err(PublicRouteError::InvalidHoldingSlug);
        }
        if !valid_property_id(&property_id) {
            return Err(PublicRouteError::InvalidId);
        }
        Ok(Self::BookingProperty {
            holding_slug,
            property_id,
            attempt,
        })
    }

    pub fn booking_manage(holding_slug: impl Into<String>) -> Result<Self, PublicRouteError> {
        let holding_slug = holding_slug.into();
        if !erpx_client::slug(&holding_slug) {
            return Err(PublicRouteError::InvalidHoldingSlug);
        }
        Ok(Self::BookingManage { holding_slug })
    }

    pub fn ticket_list(holding_slug: impl Into<String>) -> Result<Self, PublicRouteError> {
        let holding_slug = holding_slug.into();
        if !erpx_client::slug(&holding_slug) {
            return Err(PublicRouteError::InvalidHoldingSlug);
        }
        Ok(Self::TicketList {
            holding_slug,
            binding_id: None,
        })
    }

    pub fn ticket_record(
        holding_slug: impl Into<String>,
        binding_id: &str,
    ) -> Result<Self, PublicRouteError> {
        let holding_slug = holding_slug.into();
        if !erpx_client::slug(&holding_slug) {
            return Err(PublicRouteError::InvalidHoldingSlug);
        }
        if !valid_ticket_binding(binding_id) {
            return Err(PublicRouteError::InvalidId);
        }
        Ok(Self::TicketList {
            holding_slug,
            binding_id: Some(binding_id.to_owned()),
        })
    }

    pub fn legal_portal(
        holding_slug: impl Into<String>,
        share_id: Option<&str>,
    ) -> Result<Self, PublicRouteError> {
        let holding_slug = holding_slug.into();
        if !erpx_client::slug(&holding_slug) {
            return Err(PublicRouteError::InvalidHoldingSlug);
        }
        let share_id = share_id.map(str::to_owned);
        if let Some(share_id) = share_id.as_deref() {
            if !valid_share_id(share_id) {
                return Err(PublicRouteError::InvalidId);
            }
        }
        Ok(Self::LegalPortal {
            holding_slug,
            share_id,
        })
    }

    pub fn legal_enroll(token: Option<EnrollToken>) -> Self {
        Self::LegalEnroll { token }
    }

    pub fn portal_enroll(token: Option<EnrollToken>) -> Self {
        Self::PortalEnroll { token }
    }

    pub fn legal_continue(
        holding_slug: impl Into<String>,
        share_id: impl Into<String>,
    ) -> Result<Self, PublicRouteError> {
        let holding_slug = holding_slug.into();
        let share_id = share_id.into();
        if !valid_continue_token(&holding_slug, MAX_CONTINUE_HOLDING_LEN) {
            return Err(PublicRouteError::InvalidHoldingSlug);
        }
        if !valid_continue_token(&share_id, MAX_CONTINUE_SHARE_LEN) {
            return Err(PublicRouteError::InvalidId);
        }
        Ok(Self::LegalContinue {
            holding_slug,
            share_id,
        })
    }

    pub fn parse(raw: &str) -> Result<Self, PublicRouteError> {
        if raw.is_empty() || raw.len() > MAX_RAW_LEN {
            return Err(PublicRouteError::Malformed);
        }
        if !raw.starts_with("/") || raw.starts_with("//") {
            return Err(PublicRouteError::UnknownRoute);
        }
        if raw
            .bytes()
            .any(|byte| byte <= 0x20 || byte >= 0x7f || byte == b'\\')
        {
            return Err(PublicRouteError::Malformed);
        }
        let (before_fragment, fragment) = match raw.split_once("#") {
            Some((before, fragment)) => (before, Some(fragment)),
            None => (raw, None),
        };
        if fragment.is_some_and(|value| value.contains("#")) {
            return Err(PublicRouteError::Malformed);
        }
        let (path_raw, query_raw) = match before_fragment.split_once("?") {
            Some((path, query)) => (path, Some(query)),
            None => (before_fragment, None),
        };
        if query_raw.is_some_and(|value| value.contains("?")) {
            return Err(PublicRouteError::Malformed);
        }
        let query = match query_raw {
            Some(value) => Some(parse_query(value)?),
            None => None,
        };
        let body = path_raw
            .strip_prefix("/")
            .ok_or(PublicRouteError::UnknownRoute)?;
        if body.is_empty() {
            return Err(PublicRouteError::UnknownRoute);
        }
        let mut segments = Vec::new();
        for segment in body.split("/") {
            if segment.is_empty() {
                return Err(PublicRouteError::Malformed);
            }
            segments.push(decode_component(segment, false, true)?);
        }
        let refs: Vec<&str> = segments.iter().map(String::as_str).collect();
        match refs.as_slice() {
            ["forms", slug, form_id] => {
                reject_query_fragment(&query, &fragment)?;
                Self::public_form(*slug, *form_id)
            }
            ["book", slug] => {
                reject_query_fragment(&query, &fragment)?;
                Self::booking_catalog(*slug)
            }
            ["book", slug, third] if *third == "manage" => {
                reject_query_fragment(&query, &fragment)?;
                Self::booking_manage(*slug)
            }
            ["book", slug, property_id] => {
                reject_fragment(&fragment)?;
                let attempt = match query.as_deref() {
                    None => None,
                    Some([(key, value)]) if key == "attempt" => {
                        Some(AttemptToken::new(value.clone())?)
                    }
                    Some(_) => return Err(PublicRouteError::InvalidQuery),
                };
                Self::booking_property(*slug, *property_id, attempt)
            }
            ["customer-portal", slug, third] if *third == "tickets" => {
                reject_fragment(&fragment)?;
                match query.as_deref() {
                    None => Self::ticket_list(*slug),
                    Some([(key, value)]) if key == "ticket" => {
                        Self::ticket_record(*slug, value)
                    }
                    Some(_) => Err(PublicRouteError::InvalidQuery),
                }
            }
            ["customer-portal", second] if *second == "enroll" => {
                reject_query(&query)?;
                Ok(Self::PortalEnroll {
                    token: match fragment {
                        None => None,
                        Some(value) => Some(parse_enroll_fragment(value)?),
                    },
                })
            }
            ["legal-portal", second] if *second == "enroll" => {
                reject_query(&query)?;
                Ok(Self::LegalEnroll {
                    token: match fragment {
                        None => None,
                        Some(value) => Some(parse_enroll_fragment(value)?),
                    },
                })
            }
            ["legal-portal", second] if *second == "continue" => {
                reject_fragment(&fragment)?;
                let pairs = query.ok_or(PublicRouteError::InvalidQuery)?;
                let mut holding_slug = None;
                let mut share_id = None;
                for (key, value) in pairs {
                    match (key.as_str(), &mut holding_slug, &mut share_id) {
                        ("holding", slot, _) if slot.is_none() => *slot = Some(value),
                        ("share", _, slot) if slot.is_none() => *slot = Some(value),
                        _ => return Err(PublicRouteError::InvalidQuery),
                    }
                }
                Self::legal_continue(
                    holding_slug.ok_or(PublicRouteError::InvalidQuery)?,
                    share_id.ok_or(PublicRouteError::InvalidQuery)?,
                )
            }
            ["legal-portal", slug] => {
                reject_fragment(&fragment)?;
                let share_id = match query.as_deref() {
                    None => None,
                    Some([(key, value)]) if key == "share" => {
                        let value = value.clone();
                        if !valid_share_id(&value) {
                            return Err(PublicRouteError::InvalidId);
                        }
                        Some(value)
                    }
                    Some(_) => return Err(PublicRouteError::InvalidQuery),
                };
                Self::legal_portal(*slug, share_id.as_deref())
            }
            _ => Err(PublicRouteError::UnknownRoute),
        }
    }

    pub fn scoped_to(&self, host_slug: &str) -> bool {
        match self.holding_slug() {
            Some(slug) => !host_slug.is_empty() && slug == host_slug,
            None => true,
        }
    }

    pub fn holding_slug(&self) -> Option<&str> {
        match self {
            Self::PublicForm { holding_slug, .. }
            | Self::BookingCatalog { holding_slug }
            | Self::BookingProperty { holding_slug, .. }
            | Self::BookingManage { holding_slug }
            | Self::TicketList { holding_slug, .. }
            | Self::LegalPortal { holding_slug, .. }
            | Self::LegalContinue { holding_slug, .. } => Some(holding_slug),
            Self::LegalEnroll { .. } | Self::PortalEnroll { .. } => None,
        }
    }

    pub fn attempt_token(&self) -> Option<&AttemptToken> {
        match self {
            Self::BookingProperty { attempt, .. } => attempt.as_ref(),
            _ => None,
        }
    }

    pub fn enroll_token(&self) -> Option<&EnrollToken> {
        match self {
            Self::LegalEnroll { token } | Self::PortalEnroll { token } => token.as_ref(),
            _ => None,
        }
    }

    pub fn legal_share(&self) -> Option<&str> {
        match self {
            Self::LegalPortal { share_id, .. } => share_id.as_deref(),
            Self::LegalContinue { share_id, .. } => Some(share_id),
            _ => None,
        }
    }

    pub fn ticket_binding(&self) -> Option<&str> {
        match self {
            Self::TicketList { binding_id, .. } => binding_id.as_deref(),
            _ => None,
        }
    }

    pub fn path(&self) -> String {
        match self {
            Self::PublicForm {
                holding_slug,
                form_id,
            } => format!("/forms/{}/{}", escape(holding_slug), escape(form_id)),
            Self::BookingCatalog { holding_slug } => {
                format!("/book/{}", escape(holding_slug))
            }
            Self::BookingProperty {
                holding_slug,
                property_id,
                attempt,
            } => {
                let base = format!("/book/{}/{}", escape(holding_slug), escape(property_id));
                match attempt {
                    Some(token) => format!("{base}?attempt={}", escape(token.as_str())),
                    None => base,
                }
            }
            Self::BookingManage { holding_slug } => {
                format!("/book/{}/manage", escape(holding_slug))
            }
            Self::TicketList {
                holding_slug,
                binding_id,
            } => {
                let base = format!("/customer-portal/{}/tickets", escape(holding_slug));
                match binding_id {
                    Some(binding) => format!("{base}?ticket={}", escape(binding)),
                    None => base,
                }
            }
            Self::LegalPortal {
                holding_slug,
                share_id,
            } => {
                let base = format!("/legal-portal/{}", escape(holding_slug));
                match share_id {
                    Some(share) => format!("{base}?share={}", escape(share)),
                    None => base,
                }
            }
            Self::LegalEnroll { .. } => "/legal-portal/enroll".to_owned(),
            Self::PortalEnroll { .. } => "/customer-portal/enroll".to_owned(),
            Self::LegalContinue {
                holding_slug,
                share_id,
            } => format!(
                "/legal-portal/continue?holding={}&share={}",
                escape(holding_slug),
                escape(share_id)
            ),
        }
    }
}

impl FromStr for PublicRoute {
    type Err = PublicRouteError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::parse(raw)
    }
}

fn reject_fragment(fragment: &Option<&str>) -> Result<(), PublicRouteError> {
    if fragment.is_some() {
        return Err(PublicRouteError::Malformed);
    }
    Ok(())
}

fn reject_query(query: &Option<Vec<(String, String)>>) -> Result<(), PublicRouteError> {
    if query.is_some() {
        return Err(PublicRouteError::InvalidQuery);
    }
    Ok(())
}

fn reject_query_fragment(
    query: &Option<Vec<(String, String)>>,
    fragment: &Option<&str>,
) -> Result<(), PublicRouteError> {
    reject_query(query)?;
    reject_fragment(fragment)
}

fn parse_enroll_fragment(raw: &str) -> Result<EnrollToken, PublicRouteError> {
    if raw.is_empty() || raw.contains("&") {
        return Err(PublicRouteError::InvalidToken);
    }
    let (key, value) = raw.split_once("=").ok_or(PublicRouteError::InvalidToken)?;
    if decode_component(key, true, false).ok().as_deref() != Some("token") {
        return Err(PublicRouteError::InvalidToken);
    }
    EnrollToken::new(decode_component(value, true, false)?)
}

#[cfg(test)]
mod tests {
    use super::{AttemptToken, EnrollToken, PublicRoute, PublicRouteError};

    #[test]
    fn parses_allowlisted_routes() {
        assert_eq!(
            PublicRoute::parse("/forms/acme/form-1").unwrap().path(),
            "/forms/acme/form-1"
        );
        assert_eq!(
            PublicRoute::parse("/forms/acme/ns:form.2").unwrap().path(),
            "/forms/acme/ns%3Aform.2"
        );
        assert_eq!(
            PublicRoute::parse("/book/acme").unwrap(),
            PublicRoute::booking_catalog("acme").unwrap()
        );
        assert_eq!(
            PublicRoute::parse("/book/acme/manage").unwrap(),
            PublicRoute::booking_manage("acme").unwrap()
        );
        assert_eq!(
            PublicRoute::parse("/customer-portal/acme/tickets").unwrap(),
            PublicRoute::ticket_list("acme").unwrap()
        );
        assert_eq!(
            PublicRoute::parse("/customer-portal/acme/tickets?ticket=bind-1").unwrap(),
            PublicRoute::ticket_record("acme", "bind-1").unwrap()
        );
        assert_eq!(
            PublicRoute::parse("/legal-portal/acme").unwrap(),
            PublicRoute::legal_portal("acme", None).unwrap()
        );
        assert_eq!(
            PublicRoute::parse("/legal-portal/enroll").unwrap(),
            PublicRoute::legal_enroll(None)
        );
        assert_eq!(
            PublicRoute::parse("/legal-portal/continue?share=share-1&holding=Acme01")
                .unwrap()
                .path(),
            "/legal-portal/continue?holding=Acme01&share=share-1"
        );
    }

    #[test]
    fn preserves_opaque_ids_per_owner() {
        let property = PublicRoute::booking_property(
            "acme",
            "โรงแรม 1",
            Some(AttemptToken::new("uuid.sig-1").unwrap()),
        )
        .unwrap();
        assert_eq!(PublicRoute::parse(&property.path()).unwrap(), property);
        let legal = PublicRoute::legal_portal("acme", Some("share:ไทย.1")).unwrap();
        assert_eq!(PublicRoute::parse(&legal.path()).unwrap(), legal);
        assert_eq!(
            PublicRoute::parse("/legal-portal/acme?share=a%2Eb%3Ac").unwrap(),
            PublicRoute::legal_portal("acme", Some("a.b:c")).unwrap()
        );
        let ticket = PublicRoute::ticket_record("acme", "bind:ไทย.1").unwrap();
        assert_eq!(PublicRoute::parse(&ticket.path()).unwrap(), ticket);
    }

    #[test]
    fn rejects_external_and_unknown_routes() {
        for raw in [
            "https://evil.test/forms/acme/form-1",
            "//evil.test/forms/acme/form-1",
            "/admin/acme",
            "/forms/acme",
            "/customer-portal/acme",
            "/legal-portal/acme/extra",
            "forms/acme/form-1",
        ] {
            assert_eq!(
                PublicRoute::parse(raw),
                Err(PublicRouteError::UnknownRoute),
                "{raw}"
            );
        }
    }

    #[test]
    fn launch_bridge_stays_server_owned() {
        for raw in [
            "/public/launch",
            "/public/launch?next=/customer-portal/acme/tickets",
            "/public/launch?next=%2Flegal-portal%2Facme%3Fshare%3Dshare-1",
            "/public/launch?next=//evil.example/customer-portal/acme",
            "/public/launch?next=https%3A%2F%2Fevil.example/x",
            "/PUBLIC/launch?next=/customer-portal/acme/tickets",
        ] {
            assert_eq!(
                PublicRoute::parse(raw),
                Err(PublicRouteError::UnknownRoute),
                "{raw}"
            );
        }
        for raw in [
            "/public/launch?next=/customer-portal/acme/tickets%00",
            "/public/launch?next=%252Fcustomer-portal%252Facme",
            "/public/launch?next=/customer-portal/acme\\tickets",
        ] {
            assert!(PublicRoute::parse(raw).is_err(), "{raw}");
        }
        let ticket =
            PublicRoute::parse("/customer-portal/acme/tickets?ticket=bind-1").unwrap();
        assert_eq!(ticket.ticket_binding(), Some("bind-1"));
        assert!(ticket.scoped_to("acme"));
        assert!(!ticket.scoped_to("other"));
        let legal = PublicRoute::parse("/legal-portal/acme?share=share-1").unwrap();
        assert_eq!(legal.legal_share(), Some("share-1"));
        assert!(legal.scoped_to("acme"));
        assert!(!legal.scoped_to("other"));
    }

    #[test]
    fn rejects_malformed_and_double_encoding() {
        for raw in [
            "/forms/acme/form%252F1",
            "/forms/acme/form%2F1",
            "/forms/acme/%2e%2e",
            "/forms/acme/form%zz",
            "/forms/acme/form%",
            "/forms//form-1",
            "/forms/acme/form-1/",
            "/forms/acme/form 1",
            "/forms\\acme\\form-1",
            "/legal-portal/acme?share=a%252Fb",
            "/book/acme/%252e%252e",
        ] {
            assert_eq!(
                PublicRoute::parse(raw),
                Err(PublicRouteError::Malformed),
                "{raw}"
            );
        }
    }

    #[test]
    fn rejects_bad_slug_form_and_query() {
        assert_eq!(
            PublicRoute::parse("/forms/Acme/form-1"),
            Err(PublicRouteError::InvalidHoldingSlug)
        );
        assert_eq!(
            PublicRoute::parse("/forms/acme/form%20id"),
            Err(PublicRouteError::InvalidId)
        );
        assert_eq!(
            PublicRoute::parse("/legal-portal/acme?share=a%2Fb"),
            Err(PublicRouteError::InvalidId)
        );
        assert_eq!(
            PublicRoute::parse("/customer-portal/acme/tickets?ticket=a%2Fb"),
            Err(PublicRouteError::InvalidId)
        );
        assert_eq!(
            PublicRoute::parse("/customer-portal/acme/tickets?ticket="),
            Err(PublicRouteError::InvalidId)
        );
        assert_eq!(PublicRoute::parse(""), Err(PublicRouteError::Malformed));
        for raw in [
            "/forms/acme/form-1?x=1",
            "/book/acme?attempt=x",
            "/book/acme/hotel-1?attempt=a&attempt=b",
            "/book/acme/hotel-1?other=a",
            "/book/acme/hotel-1?",
            "/customer-portal/acme/tickets?x=1",
            "/customer-portal/acme/tickets?ticket=a&ticket=b",
            "/legal-portal/acme?share=a&share=b",
            "/legal-portal/acme?token=secret",
            "/legal-portal/continue?holding=acme",
            "/legal-portal/continue?holding=acme&share=s&token=secret",
            "/legal-portal/continue?holding=acme&share=s&share=t",
            "/legal-portal/enroll?token=secret",
        ] {
            assert_eq!(
                PublicRoute::parse(raw),
                Err(PublicRouteError::InvalidQuery),
                "{raw}"
            );
        }
    }

    #[test]
    fn rejects_bad_fragments_and_tokens() {
        assert_eq!(
            PublicRoute::parse("/customer-portal/acme/tickets#token=x"),
            Err(PublicRouteError::Malformed)
        );
        assert_eq!(
            PublicRoute::parse("/legal-portal/continue?holding=acme&share=s#frag"),
            Err(PublicRouteError::Malformed)
        );
        assert_eq!(
            PublicRoute::parse("/book/acme/hotel-1?attempt=a%20b"),
            Err(PublicRouteError::InvalidToken)
        );
        assert_eq!(
            PublicRoute::parse("/legal-portal/enroll#token="),
            Err(PublicRouteError::InvalidToken)
        );
        assert_eq!(
            PublicRoute::parse("/legal-portal/enroll#token=a&other=b"),
            Err(PublicRouteError::InvalidToken)
        );
        assert_eq!(
            PublicRoute::parse("/legal-portal/enroll#other=a"),
            Err(PublicRouteError::InvalidToken)
        );
    }

    #[test]
    fn credentials_stay_out_of_debug_and_enroll_path() {
        let attempt = PublicRoute::parse("/book/acme/hotel-1?attempt=secret.sig").unwrap();
        assert!(!format!("{attempt:?}").contains("secret.sig"));
        assert_eq!(attempt.attempt_token().unwrap().as_str(), "secret.sig");
        let enroll = PublicRoute::parse("/legal-portal/enroll#token=secret-token").unwrap();
        assert!(!format!("{enroll:?}").contains("secret-token"));
        assert_eq!(enroll.path(), "/legal-portal/enroll");
        assert_eq!(enroll.enroll_token().unwrap().as_str(), "secret-token");
        assert_eq!(enroll.holding_slug(), None);
        assert_eq!(
            PublicRoute::legal_enroll(Some(EnrollToken::new("secret-token").unwrap()))
                .enroll_token()
                .unwrap()
                .as_str(),
            "secret-token"
        );
    }

    #[test]
    fn legal_share_comes_from_portal_and_continue_only() {
        let cont = PublicRoute::parse("/legal-portal/continue?holding=acme&share=share-1").unwrap();
        assert_eq!(cont.legal_share(), Some("share-1"));
        assert_eq!(cont.holding_slug(), Some("acme"));
        assert!(cont.scoped_to("acme"));
        assert!(!cont.scoped_to("other"));
        assert_eq!(
            PublicRoute::legal_continue("acme", "share-2")
                .unwrap()
                .legal_share(),
            Some("share-2")
        );
        assert_eq!(
            PublicRoute::legal_portal("acme", Some("share-3"))
                .unwrap()
                .legal_share(),
            Some("share-3")
        );
        assert_eq!(
            PublicRoute::legal_portal("acme", None).unwrap().legal_share(),
            None
        );
        assert_eq!(PublicRoute::legal_enroll(None).legal_share(), None);
        assert_eq!(
            PublicRoute::booking_catalog("acme").unwrap().legal_share(),
            None
        );
    }

    #[test]
    fn constructors_validate() {
        assert_eq!(
            PublicRoute::public_form("Acme", "form-1"),
            Err(PublicRouteError::InvalidHoldingSlug)
        );
        assert_eq!(
            PublicRoute::public_form("acme", "form/1"),
            Err(PublicRouteError::InvalidId)
        );
        assert_eq!(
            PublicRoute::booking_property("acme", "..", None),
            Err(PublicRouteError::InvalidId)
        );
        assert_eq!(
            PublicRoute::legal_portal("acme", Some("a/b")),
            Err(PublicRouteError::InvalidId)
        );
        assert_eq!(
            PublicRoute::legal_continue("acme", "a/b"),
            Err(PublicRouteError::InvalidId)
        );
        assert_eq!(
            PublicRoute::ticket_record("acme", "a/b"),
            Err(PublicRouteError::InvalidId)
        );
        assert_eq!(
            PublicRoute::ticket_record("Acme", "bind-1"),
            Err(PublicRouteError::InvalidHoldingSlug)
        );
        assert_eq!(
            PublicRoute::ticket_record("acme", &"x".repeat(201)),
            Err(PublicRouteError::InvalidId)
        );
        assert_eq!(AttemptToken::new(""), Err(PublicRouteError::InvalidToken));
        assert_eq!(
            EnrollToken::new("a\nb"),
            Err(PublicRouteError::InvalidToken)
        );
    }

    #[test]
    fn scopes_routes_to_the_host_holding() {
        for raw in [
            "/forms/acme/form-1",
            "/book/acme",
            "/book/acme/hotel-1",
            "/book/acme/manage",
            "/customer-portal/acme/tickets",
            "/customer-portal/acme/tickets?ticket=bind-1",
            "/legal-portal/acme",
            "/legal-portal/continue?holding=acme&share=share-1",
        ] {
            let route = PublicRoute::parse(raw).unwrap();
            assert!(route.scoped_to("acme"), "{raw}");
            assert!(!route.scoped_to("northstar"), "{raw}");
            assert!(!route.scoped_to(""), "{raw}");
        }
        assert!(
            PublicRoute::parse("/legal-portal/enroll")
                .unwrap()
                .scoped_to("acme")
        );
        assert!(
            PublicRoute::parse("/legal-portal/enroll")
                .unwrap()
                .scoped_to("")
        );
    }

    #[test]
    fn ticket_binding_comes_from_record_route_only() {
        let record = PublicRoute::parse("/customer-portal/acme/tickets?ticket=bind-1").unwrap();
        assert_eq!(record.ticket_binding(), Some("bind-1"));
        assert_eq!(record.holding_slug(), Some("acme"));
        assert!(record.scoped_to("acme"));
        assert!(!record.scoped_to("other"));
        assert_eq!(
            PublicRoute::ticket_list("acme").unwrap().ticket_binding(),
            None
        );
        assert_eq!(
            PublicRoute::legal_portal("acme", Some("share-1"))
                .unwrap()
                .ticket_binding(),
            None
        );
    }

    #[test]
    fn round_trips_canonical_paths() {
        for raw in [
            "/forms/acme/form-1",
            "/book/acme",
            "/book/acme/hotel-1",
            "/book/acme/hotel-1?attempt=uuid.sig",
            "/book/acme/manage",
            "/customer-portal/acme/tickets",
            "/customer-portal/acme/tickets?ticket=bind-1",
            "/legal-portal/acme",
            "/legal-portal/acme?share=share-1",
            "/legal-portal/enroll",
            "/legal-portal/continue?holding=acme&share=share-1",
        ] {
            let route = PublicRoute::parse(raw).unwrap();
            assert_eq!(PublicRoute::parse(&route.path()).unwrap(), route, "{raw}");
        }
    }
}
