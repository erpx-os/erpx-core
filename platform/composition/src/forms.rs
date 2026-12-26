use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::Transport;
use erpx_forms_product_ui::{
    Config, FormPort, FormsEntry, HttpFormPort, PublicForm, PublicFormRoute, PublicFormRouteProps,
    route_config,
};

#[derive(Clone)]
pub struct Port(Arc<dyn FormPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub fn port<T: Transport + Send + Sync + 'static>(transport: T) -> Port {
    Port(Arc::new(HttpFormPort::new(transport)))
}

#[component]
pub fn EntryView(host_key: Option<String>) -> Element {
    FormsEntry(host_key)
}

#[component]
pub fn FormView(port: Port, config: Config) -> Element {
    PublicForm(port.0, config)
}

fn loopback_http(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if let Some(bracket) = authority.strip_prefix('[') {
        bracket.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn authority_of(value: &str) -> Option<&str> {
    let authority = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://").filter(|_| loopback_http(value)))?;
    let authority = authority.split('/').next()?;
    (!authority.is_empty()).then_some(authority)
}

fn host_only(authority: &str) -> &str {
    if let Some(inner) = authority.strip_prefix('[') {
        inner.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    }
}

fn holding_for_origin(origin: Option<&str>) -> Option<String> {
    let authority = origin.and_then(authority_of)?;
    erpx_client::slug_for_host(host_only(authority)).map(str::to_owned)
}

fn resolve_holding(holding_slug: String, form_id: &str, origin: Option<&str>) -> String {
    if !holding_slug.is_empty() || form_id.is_empty() {
        return holding_slug;
    }
    holding_for_origin(origin).unwrap_or_default()
}

fn slug_admits(authority: &str, holding_slug: &str) -> bool {
    match erpx_client::slug_for_host(host_only(authority)) {
        Some("local") | None => true,
        Some(want) => want == holding_slug,
    }
}

fn scoped(base_url: &str, holding_slug: &str, origin: Option<&str>) -> bool {
    let base = base_url.trim_end_matches('/');
    match origin.and_then(authority_of) {
        Some(authority) => {
            if !base.is_empty()
                && authority_of(base)
                    .is_none_or(|base_authority| !base_authority.eq_ignore_ascii_case(authority))
            {
                return false;
            }
            slug_admits(authority, holding_slug)
        }
        None if origin.is_none() => {
            authority_of(base).is_none_or(|authority| slug_admits(authority, holding_slug))
        }
        None => true,
    }
}

fn admitted(
    base_url: &str,
    host_key: Option<&str>,
    holding_slug: &str,
    form_id: &str,
    origin: Option<&str>,
    utm_source: Option<&str>,
    campaign_id: Option<&str>,
) -> bool {
    route_config(
        base_url,
        host_key,
        holding_slug,
        form_id,
        origin,
        utm_source,
        campaign_id,
    )
    .is_some()
        && scoped(base_url, holding_slug, origin)
}

#[allow(non_snake_case)]
pub fn Route<T: Transport + Send + Sync + 'static>(
    transport: T,
    host_key: Option<String>,
    base_url: String,
    holding_slug: String,
    form_id: String,
    origin: Option<String>,
    utm_source: Option<String>,
    campaign_id: Option<String>,
) -> Element {
    let holding_slug = resolve_holding(holding_slug, &form_id, origin.as_deref());
    if !admitted(
        &base_url,
        host_key.as_deref(),
        &holding_slug,
        &form_id,
        origin.as_deref(),
        utm_source.as_deref(),
        campaign_id.as_deref(),
    ) {
        return FormsEntry(None);
    }
    PublicFormRoute(
        transport,
        PublicFormRouteProps {
            host_key,
            base_url,
            holding_slug,
            form_id,
            origin,
            utm_source,
            campaign_id,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::{admitted, resolve_holding};

    #[test]
    fn short_link_resolves_holding_from_origin_host() {
        let acme = Some("https://acme.jesadakorn.com");
        assert_eq!(resolve_holding(String::new(), "contact", acme), "acme");
        assert_eq!(
            resolve_holding(
                String::new(),
                "contact",
                Some("https://northstar.jesadakorn.com"),
            ),
            "northstar"
        );
        assert_eq!(
            resolve_holding("northstar".to_owned(), "contact", acme),
            "northstar"
        );
        assert_eq!(resolve_holding(String::new(), "", acme), "");
        assert_eq!(
            resolve_holding(
                String::new(),
                "contact",
                Some("https://unknown.example.test"),
            ),
            ""
        );
        assert_eq!(resolve_holding(String::new(), "contact", None), "");
        assert_eq!(
            resolve_holding(
                String::new(),
                "contact",
                Some("https://acme.jesadakorn.com:443"),
            ),
            "acme"
        );
        assert_eq!(
            resolve_holding(
                String::new(),
                "contact",
                Some("https://acme.jesadakorn.com:8443"),
            ),
            "acme"
        );
        assert_eq!(
            resolve_holding(String::new(), "contact", Some("http://127.0.0.1:3100")),
            "local"
        );
    }

    #[test]
    fn mismatched_holding_is_not_admitted() {
        let acme = Some("https://acme.jesadakorn.com");
        assert!(admitted("", Some("forms"), "acme", "form-1", acme, None, None));
        assert!(!admitted(
            "", Some("forms"), "northstar", "form-1", acme, None, None
        ));
        assert!(!admitted(
            "https://northstar.jesadakorn.com",
            Some("forms"),
            "acme",
            "form-1",
            acme,
            None,
            None
        ));
    }

    #[test]
    fn explicit_port_does_not_bypass_holding_scope() {
        let acme8443 = Some("https://acme.jesadakorn.com:8443");
        assert!(admitted(
            "", Some("forms"), "acme", "form-1", acme8443, None, None
        ));
        assert!(!admitted(
            "", Some("forms"), "northstar", "form-1", acme8443, None, None
        ));
        assert!(!admitted(
            "https://acme.jesadakorn.com:8443",
            Some("forms"),
            "northstar",
            "form-1",
            acme8443,
            None,
            None
        ));
        assert!(!admitted(
            "https://acme.jesadakorn.com:8443",
            Some("forms"),
            "northstar",
            "form-1",
            None,
            None,
            None
        ));
        let loopback = Some("http://127.0.0.1:3100");
        assert!(admitted(
            "", Some("forms"), "local", "form-1", loopback, None, None
        ));
        assert!(admitted(
            "", Some("forms"), "acme", "form-1", loopback, None, None
        ));
        assert!(admitted(
            "http://127.0.0.1:3100",
            Some("forms"),
            "acme",
            "form-1",
            None,
            None,
            None
        ));
    }

    #[test]
    fn invalid_short_link_ids_are_not_admitted() {
        let acme = Some("https://acme.jesadakorn.com");
        assert!(!admitted("", Some("forms"), "", "form-1", acme, None, None));
        assert!(!admitted("", Some("forms"), "acme", "..", acme, None, None));
        assert!(!admitted("", Some("forms"), "acme", "", acme, None, None));
        assert!(!admitted("", None, "acme", "form-1", acme, None, None));
        assert!(!admitted("", Some("forms"), "Acme", "form-1", acme, None, None));
    }
}
