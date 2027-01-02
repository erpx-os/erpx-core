use crate::entry::{EntryView, entry_view};
use crate::port::{Config, tracking_from_query, valid_id, valid_slug};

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

fn authority_of(origin: &str) -> Option<&str> {
    let authority = origin.strip_prefix("https://").or_else(|| {
        origin
            .strip_prefix("http://")
            .filter(|_| loopback_http(origin))
    })?;
    let authority = authority.split('/').next()?;
    (!authority.is_empty()).then_some(authority)
}

fn origin_supported(origin: &str) -> bool {
    let Some(authority) = authority_of(origin) else {
        return false;
    };
    if origin.contains(['?', '#', '@'])
        || origin
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
        || authority.len() > 253
        || authority.starts_with(['-', '.', ':', ']'])
        || (!authority.starts_with('[') && authority.ends_with(['-', '.', ':', ']']))
        || (authority.starts_with('[') && !authority.ends_with(']') && !authority.contains("]:"))
    {
        return false;
    }
    authority.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b':' | b'[' | b']')
    })
}

pub fn route_config(
    base_url: &str,
    host_key: Option<&str>,
    holding_slug: &str,
    form_id: &str,
    origin: Option<&str>,
    utm_source: Option<&str>,
    campaign_id: Option<&str>,
) -> Option<Config> {
    if entry_view(host_key) != EntryView::Guidance {
        return None;
    }
    if !valid_slug(holding_slug) || !valid_id(form_id) {
        return None;
    }
    if origin.is_some_and(|value| !origin_supported(value)) {
        return None;
    }
    let mut config = Config::new(
        base_url.to_owned(),
        holding_slug.to_owned(),
        form_id.to_owned(),
    )
    .with_tracking(utm_source, campaign_id);
    if let Some(origin) = origin {
        config = config.with_origin(origin.to_owned());
    }
    Some(config)
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push((high << 4) | low);
                        index += 3;
                    }
                    _ => {
                        out.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn tracking_conflict(query: &str) -> bool {
    let query = query
        .trim_start_matches('?')
        .split('#')
        .next()
        .unwrap_or_default();
    for name in ["utm_source", "campaignId", "campaign_id"] {
        let mut seen: Vec<String> = Vec::new();
        for pair in query.split('&') {
            let Some((key, raw)) = pair.split_once('=') else {
                continue;
            };
            if decode(key) != name {
                continue;
            }
            let (source, campaign) = tracking_from_query(&format!("{name}={raw}"));
            let usable = if name == "utm_source" {
                source
            } else {
                campaign
            };
            if let Some(value) = usable
                && !seen.contains(&value)
            {
                seen.push(value);
            }
        }
        if seen.len() > 1 {
            return true;
        }
    }
    false
}

pub fn route_config_from_query(
    base_url: &str,
    host_key: Option<&str>,
    holding_slug: &str,
    form_id: &str,
    origin: Option<&str>,
    query: Option<&str>,
) -> Option<Config> {
    if query.is_some_and(tracking_conflict) {
        return None;
    }
    let (source, campaign) = query.map(tracking_from_query).unwrap_or_default();
    route_config(
        base_url,
        host_key,
        holding_slug,
        form_id,
        origin,
        source.as_deref(),
        campaign.as_deref(),
    )
}
