use std::sync::Arc;

use dioxus::prelude::*;
use erpx_customer_product_ui::{
    BookingPort, CustomerHomeWithPorts, CustomerPort, CustomerPublicRoute,
    CustomerRouteUnavailable, HomePorts, HttpBookingPort, HttpCustomerPort, HttpLegalPortalPort,
    HttpPublicFormPort, LegalPortalPort, PublicFormConfig, PublicFormPort, PublicRoute,
    PublicRouteError,
};

#[component]
pub fn CustomerStandalone() -> Element {
    let stand = crate::select::stand("CUSTOMER");
    let mut http = HttpCustomerPort::new(
        stand.base.clone(),
        stand.slug.clone(),
        stand.headers.clone(),
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("CUSTOMER") {
        http = http.with_context(context);
    }
    let port: Arc<dyn CustomerPort> = Arc::new(http);
    let Some(raw) = raw_route(&stand) else {
        return home(port, &stand);
    };
    match PublicRoute::parse(&raw) {
        Ok(route) if route.scoped_to(&stand.slug) => {
            let ports = route_ports(&stand, &route);
            rsx! {
                { CustomerPublicRoute(port, ports, stand.slug.clone(), route) }
            }
        }
        Ok(_) => rsx! {
            { CustomerRouteUnavailable() }
        },
        Err(PublicRouteError::UnknownRoute) => home(port, &stand),
        Err(_) => rsx! {
            { CustomerRouteUnavailable() }
        },
    }
}

fn home(port: Arc<dyn CustomerPort>, stand: &crate::select::Stand) -> Element {
    let mut ports = HomePorts::none();
    if let Some(booking) = booking_port(stand, &stand.slug) {
        ports = ports.with_booking(booking);
    }
    rsx! {
        { CustomerHomeWithPorts(port, ports, stand.slug.clone()) }
    }
}

fn route_ports(stand: &crate::select::Stand, route: &PublicRoute) -> HomePorts {
    let mut ports = HomePorts::none();
    match route {
        PublicRoute::BookingCatalog { holding_slug }
        | PublicRoute::BookingProperty { holding_slug, .. }
        | PublicRoute::BookingManage { holding_slug } => {
            if let Some(booking) = booking_port(stand, holding_slug) {
                ports = ports.with_booking(booking);
            }
        }
        PublicRoute::PublicForm {
            holding_slug,
            form_id,
        } => {
            if let Some(config) = form_config(stand, holding_slug, form_id) {
                let forms: Arc<dyn PublicFormPort> =
                    Arc::new(HttpPublicFormPort::new(erpx_ui::live_transport()));
                ports = ports.with_form(forms, config);
            }
        }
        PublicRoute::LegalEnroll { .. } => {
            if let Some(legal) = enroll_port(stand) {
                ports = HomePorts::with_legal(legal);
            }
        }
        _ => {}
    }
    ports
}

fn booking_port(stand: &crate::select::Stand, slug: &str) -> Option<Arc<dyn BookingPort>> {
    let origin = page_origin()?;
    let base = if stand.base.is_empty() {
        origin.clone()
    } else {
        stand.base.clone()
    };
    let port = HttpBookingPort::new(
        base,
        slug.to_owned(),
        origin,
        public_headers(&stand.headers),
        erpx_ui::live_transport(),
    )
    .ok()?;
    let port: Arc<dyn BookingPort> = Arc::new(port);
    Some(port)
}

fn enroll_port(stand: &crate::select::Stand) -> Option<Arc<dyn LegalPortalPort>> {
    let account = crate::select::account_origin()?;
    let port = HttpLegalPortalPort::for_enroll(
        account,
        stand.slug.clone(),
        stand.headers.clone(),
        erpx_ui::live_transport(),
    )?;
    let port: Arc<dyn LegalPortalPort> = Arc::new(port);
    Some(port)
}

fn public_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| {
            !name.eq_ignore_ascii_case("cookie") && !name.eq_ignore_ascii_case("authorization")
        })
        .cloned()
        .collect()
}

fn form_config(
    stand: &crate::select::Stand,
    slug: &str,
    form_id: &str,
) -> Option<PublicFormConfig> {
    let origin = page_origin().or_else(|| base_origin(&stand.base))?;
    let config = PublicFormConfig::new(stand.base.clone(), slug.to_owned(), form_id.to_owned())
        .with_origin(origin);
    Some(config)
}

fn raw_route(stand: &crate::select::Stand) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let location = web_sys::window()?.location();
        let raw = format!(
            "{}{}{}",
            location.pathname().ok()?,
            location.search().unwrap_or_default(),
            location.hash().unwrap_or_default()
        );
        Some(raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(route) = crate::select::setting("ERPX_CUSTOMER_ROUTE") {
            return Some(route);
        }
        let form_id = crate::select::setting("ERPX_CUSTOMER_FORM_ID")?;
        synthesized_form_route(&stand.slug, &form_id)
    }
}

fn synthesized_form_route(slug: &str, form_id: &str) -> Option<String> {
    if slug.is_empty() || form_id.is_empty() {
        return None;
    }
    Some(format!("/forms/{slug}/{form_id}"))
}

fn page_origin() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|window| window.location().origin().ok())
            .filter(|origin| origin.starts_with("https://"))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

fn base_origin(base: &str) -> Option<String> {
    let rest = base.trim_end_matches('/').strip_prefix("https://")?;
    let authority = rest.split('/').next().filter(|a| !a.is_empty())?;
    Some(format!("https://{authority}"))
}

#[cfg(test)]
mod tests {
    use super::{public_headers, synthesized_form_route};

    #[test]
    fn public_headers_drop_session_credentials() {
        let headers = public_headers(&[
            ("cookie".to_owned(), "session=secret".to_owned()),
            ("Authorization".to_owned(), "Bearer secret".to_owned()),
            ("host".to_owned(), "acme.example".to_owned()),
        ]);
        assert_eq!(
            headers,
            vec![("host".to_owned(), "acme.example".to_owned())]
        );
    }

    #[test]
    fn synthesized_form_route_needs_slug_and_form() {
        assert_eq!(
            synthesized_form_route("acme", "form-1").as_deref(),
            Some("/forms/acme/form-1")
        );
        assert_eq!(synthesized_form_route("", "form-1"), None);
        assert_eq!(synthesized_form_route("acme", ""), None);
    }
}
