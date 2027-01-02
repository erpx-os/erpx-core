pub(crate) fn href_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 128
        && segment != "."
        && segment != ".."
        && segment.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
        })
}

fn href_with_segment<'a>(href: &'a str, prefix: &str) -> Option<&'a str> {
    let segment = href.strip_prefix(prefix)?;
    href_segment(segment).then_some(href)
}

pub fn safe_href(href: &str) -> Option<&str> {
    if href.is_empty()
        || href.len() > 500
        || href.chars().any(char::is_control)
        || href.contains([' ', '\\', '%', '?', ':'])
    {
        return None;
    }
    if let Some((path, fragment)) = href.split_once('#') {
        return (fragment == "crm-activities"
            && href_with_segment(path, "/crm/").is_some())
        .then_some(href);
    }
    if href == "/field-service" || href == "/legal" {
        return Some(href);
    }
    for prefix in [
        "/commerce/orders/",
        "/customer-followups/",
        "/support/",
        "/field-service/",
        "/finance/invoices/",
        "/crm/",
    ] {
        if href_with_segment(href, prefix).is_some() {
            return Some(href);
        }
    }
    if let Some(base) = href.strip_suffix("/notes") {
        if href_with_segment(base, "/commerce/orders/").is_some() {
            return Some(href);
        }
    }
    None
}
