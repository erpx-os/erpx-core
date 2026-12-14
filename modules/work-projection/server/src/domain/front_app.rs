//! Pure Front catch-all gates ported from `domain/front-app.ts` and
//! `domain/front-path.ts`: the app-kind gate, per-app operation allowlists,
//! location-scope parsing, cookie naming, and visible Front paths. The
//! catch-all route (`/api/v1/front/{holding}/{company}/{app}/{...path}`)
//! consults these before dispatching to the pms, pos, finance, and
//! collaboration owners; no IO or authority resolution happens here.

/// Mirror of `encodeURIComponent` (RFC 3986 unreserved set plus `!'()*`).
fn encode_uri_component(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrontAppKind {
    Pos,
    Pms,
}

impl FrontAppKind {
    /// The route gate: any other raw `app` segment is a 404.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "pos" => Some(Self::Pos),
            "pms" => Some(Self::Pms),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pos => "pos",
            Self::Pms => "pms",
        }
    }
}

pub const FRONT_POS_OPERATIONS: &[&str] = &[
    "sale.create",
    "sale.add",
    "sale.remove",
    "sale.hold",
    "sale.resume",
    "sale.update_line",
    "sale.discount",
    "sale.customer",
    "sale.move_table",
    "sale.split",
    "sale.merge",
    "customer.create",
    "sale.cancel",
    "sale.complete",
    "sale.charge_to_room",
    "payment.create",
    "payment.retry",
    "payment.cancel",
    "payment.cancel_transfer",
    "refund.request",
    "room_charge_reversal.request",
    "room_charge_reversal.approve_pos",
    "room_charge_reversal.reject_pos",
    "kitchen.send",
    "kitchen.start",
    "kitchen.ready",
    "kitchen.deliver",
    "kitchen.cancel",
    "shift.open",
    "shift.close",
    "cash.create",
];

pub const FRONT_PMS_OPERATIONS: &[&str] = &[
    "reservation.create",
    "reservation.cancel",
    "reservation.no_show",
    "stay.cancel",
    "stay.no_show",
    "stay.assign",
    "stay.move",
    "stay.upgrade",
    "stay.guest",
    "stay.route_guest_account",
    "stay.check_in",
    "stay.preview_checkout",
    "stay.check_out",
    "stay.change_dates",
    "charge.add",
    "payment.receive",
    "payment.deposit",
    "payment.apply_deposit",
    "payment.request_transfer",
    "payment.cancel_transfer",
    "refund.request",
    "refund.pay",
    "charge.correction.request",
    "guest_account.close",
    "shift.open",
    "cash.move",
    "shift.close",
    "task.create",
    "task.assign",
    "task.start",
    "task.complete",
    "task.inspect",
    "room.dnd",
    "room.observe",
    "maintenance.open",
    "maintenance.close",
    "night.start",
    "night.resume",
];

pub fn front_operation_allowed(app: FrontAppKind, operation: &str) -> bool {
    let operations = match app {
        FrontAppKind::Pos => FRONT_POS_OPERATIONS,
        FrontAppKind::Pms => FRONT_PMS_OPERATIONS,
    };
    operations.contains(&operation)
}

pub const FRONT_PMS_SECTIONS: &[&str] = &[
    "dashboard",
    "reservations",
    "front-desk",
    "rooms",
    "housekeeping",
    "guest-accounts",
    "cashier",
    "night-audit",
];

pub fn front_pms_section_allowed(section: &str) -> bool {
    FRONT_PMS_SECTIONS.contains(&section)
}

/// Mirror of the `HoldingWorkspaceScope` union minus the platform kind.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FrontWorkspaceScope {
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

/// Port of `frontLocationScope`: trims edge slashes, then accepts exactly
/// `holding`, `branches/{slug}`, `departments/{slug}`, or
/// `branches/{slug}/departments/{slug}` with every slug segment non-empty.
pub fn front_location_scope(
    holding_slug: &str,
    location_path: &str,
) -> Option<FrontWorkspaceScope> {
    let clean = location_path.trim_matches('/');
    if clean == "holding" {
        return Some(FrontWorkspaceScope::Holding {
            holding_slug: holding_slug.to_owned(),
        });
    }
    let parts: Vec<&str> = clean.split('/').collect();
    if parts.len() == 2 && parts[0] == "branches" && !parts[1].is_empty() {
        return Some(FrontWorkspaceScope::Branch {
            holding_slug: holding_slug.to_owned(),
            branch_slug: parts[1].to_owned(),
        });
    }
    if parts.len() == 2 && parts[0] == "departments" && !parts[1].is_empty() {
        return Some(FrontWorkspaceScope::Department {
            holding_slug: holding_slug.to_owned(),
            branch_slug: None,
            department_slug: parts[1].to_owned(),
        });
    }
    if parts.len() == 4
        && parts[0] == "branches"
        && !parts[1].is_empty()
        && parts[2] == "departments"
        && !parts[3].is_empty()
    {
        return Some(FrontWorkspaceScope::Department {
            holding_slug: holding_slug.to_owned(),
            branch_slug: Some(parts[1].to_owned()),
            department_slug: parts[3].to_owned(),
        });
    }
    None
}

/// Port of `frontCookieName`: allowed characters pass through, every other
/// character becomes `_`.
pub fn front_cookie_name(app: FrontAppKind, company_id: &str, user_id: &str) -> String {
    format!("erpx_front_{}_{}_{}", app.as_str(), company_id, user_id)
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

/// Port of `localPathFromDestination`. The TS prefix is
/// `canonicalUiHref("/holdings/")` (unchanged: no workspace match) plus the
/// encoded holding slug. A trailing `/home` segment (with anything after it)
/// is stripped, edge slashes are trimmed, and empty means `holding`.
pub fn local_path_from_destination(
    destination: Option<&str>,
    holding_slug: &str,
) -> Option<String> {
    let destination = destination?;
    let prefix = format!("/holdings/{}", encode_uri_component(holding_slug));
    let rest = destination.strip_prefix(&prefix)?;
    let cut = rest
        .match_indices("/home")
        .find_map(|(index, _)| {
            let after = &rest[index + "/home".len()..];
            if after.is_empty() || after.starts_with('/') {
                Some(index)
            } else {
                None
            }
        })
        .unwrap_or(rest.len());
    let cleaned = rest[..cut].trim_matches('/');
    if cleaned.is_empty() {
        Some("holding".to_owned())
    } else {
        Some(cleaned.to_owned())
    }
}

/// Port of `frontRouteForLocation`.
pub fn front_route_for_location(base: &str, app: FrontAppKind, location_path: &str) -> String {
    let location = if location_path == "holding" {
        "/holding".to_owned()
    } else {
        format!("/{}", location_path.trim_start_matches('/'))
    };
    format!("{}/{}{}/", base, app.as_str(), location)
}

/// Port of `frontVisiblePath` (`domain/front-path.ts`).
pub fn front_visible_path(holding: &str, company: &str, segments: &[&str]) -> String {
    let mut parts: Vec<String> = vec![holding.to_owned(), company.to_owned()];
    parts.extend(segments.iter().map(|segment| (*segment).to_owned()));
    let joined: Vec<String> = parts
        .iter()
        .map(|part| encode_uri_component(part))
        .collect();
    format!("/{}", joined.join("/"))
}

/// Port of `frontVisibleLocation`: visible path for the location segments
/// (empty segments dropped) with a trailing slash.
pub fn front_visible_location(holding: &str, company: &str, location: &str) -> String {
    let segments: Vec<&str> = location
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    format!("{}/", front_visible_path(holding, company, &segments))
}

/// Port of the route-local legacy-session test:
/// `/(?:^|;\s*)(?:(?:__Secure-)?better-auth|erpx-[a-z0-9_-]+)\.session_token/`
/// over the Cookie header value.
pub fn legacy_session_cookie(cookie_header: Option<&str>) -> bool {
    let Some(header) = cookie_header else {
        return false;
    };
    header.split(';').any(|raw| {
        let name = raw.trim_start_matches(|ch| ch == ' ' || ch == '\t');
        legacy_session_name(name)
    })
}

fn legacy_session_name(name: &str) -> bool {
    for prefix in ["__Secure-better-auth", "better-auth"] {
        if let Some(rest) = name.strip_prefix(prefix) {
            if rest.starts_with(".session_token") {
                return true;
            }
        }
    }
    if let Some(rest) = name.strip_prefix("erpx-") {
        let slug_len = rest
            .bytes()
            .take_while(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_' || *byte == b'-'
            })
            .count();
        return slug_len > 0 && rest[slug_len..].starts_with(".session_token");
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_kind_gate_matches_route() {
        assert_eq!(FrontAppKind::parse("pos"), Some(FrontAppKind::Pos));
        assert_eq!(FrontAppKind::parse("pms"), Some(FrontAppKind::Pms));
        assert_eq!(FrontAppKind::parse("finance"), None);
        assert_eq!(FrontAppKind::parse(""), None);
        assert_eq!(FrontAppKind::Pos.as_str(), "pos");
        assert_eq!(FrontAppKind::Pms.as_str(), "pms");
    }

    #[test]
    fn operation_allowlists_match_ts_sets() {
        assert_eq!(FRONT_POS_OPERATIONS.len(), 31);
        assert_eq!(FRONT_PMS_OPERATIONS.len(), 38);
        assert!(front_operation_allowed(FrontAppKind::Pos, "sale.create"));
        assert!(front_operation_allowed(FrontAppKind::Pos, "cash.create"));
        assert!(front_operation_allowed(
            FrontAppKind::Pos,
            "room_charge_reversal.approve_pos"
        ));
        assert!(!front_operation_allowed(
            FrontAppKind::Pos,
            "sale.configure"
        ));
        assert!(!front_operation_allowed(FrontAppKind::Pos, "stay.check_in"));
        assert!(front_operation_allowed(
            FrontAppKind::Pms,
            "stay.route_guest_account"
        ));
        assert!(front_operation_allowed(
            FrontAppKind::Pms,
            "guest_account.close"
        ));
        assert!(front_operation_allowed(FrontAppKind::Pms, "night.resume"));
        assert!(!front_operation_allowed(FrontAppKind::Pms, "cash.create"));
        assert!(!front_operation_allowed(FrontAppKind::Pms, ""));
    }

    #[test]
    fn pms_sections_match_ts_set() {
        assert_eq!(FRONT_PMS_SECTIONS.len(), 8);
        assert!(front_pms_section_allowed("front-desk"));
        assert!(front_pms_section_allowed("night-audit"));
        assert!(!front_pms_section_allowed("folios"));
        assert!(!front_pms_section_allowed("guest-accounts "));
    }

    #[test]
    fn location_scope_parses_all_shapes() {
        assert_eq!(
            front_location_scope("acme", "holding"),
            Some(FrontWorkspaceScope::Holding {
                holding_slug: "acme".into()
            })
        );
        assert_eq!(
            front_location_scope("acme", "/branches/hq/"),
            Some(FrontWorkspaceScope::Branch {
                holding_slug: "acme".into(),
                branch_slug: "hq".into()
            })
        );
        assert_eq!(
            front_location_scope("acme", "departments/front"),
            Some(FrontWorkspaceScope::Department {
                holding_slug: "acme".into(),
                branch_slug: None,
                department_slug: "front".into()
            })
        );
        assert_eq!(
            front_location_scope("acme", "branches/hq/departments/front"),
            Some(FrontWorkspaceScope::Department {
                holding_slug: "acme".into(),
                branch_slug: Some("hq".into()),
                department_slug: "front".into()
            })
        );
    }

    #[test]
    fn location_scope_rejects_other_shapes() {
        for bad in [
            "",
            "holdings",
            "branches",
            "branches/",
            "branches//departments/front",
            "branches/hq/departments",
            "branches/hq/extra/front",
            "departments/front/extra",
        ] {
            assert_eq!(front_location_scope("acme", bad), None, "{bad}");
        }
    }

    #[test]
    fn cookie_name_sanitizes_like_ts() {
        assert_eq!(
            front_cookie_name(FrontAppKind::Pms, "co-1", "u_2"),
            "erpx_front_pms_co-1_u_2"
        );
        assert_eq!(
            front_cookie_name(FrontAppKind::Pos, "co.1", "u/2"),
            "erpx_front_pos_co_1_u_2"
        );
    }

    #[test]
    fn local_path_strips_prefix_and_home() {
        let dest = |value: &str| local_path_from_destination(Some(value), "acme");
        assert_eq!(dest("/holdings/acme"), Some("holding".into()));
        assert_eq!(dest("/holdings/acme/"), Some("holding".into()));
        assert_eq!(dest("/holdings/acme/home"), Some("holding".into()));
        assert_eq!(dest("/holdings/acme/home/today"), Some("holding".into()));
        assert_eq!(
            dest("/holdings/acme/branches/hq/home"),
            Some("branches/hq".into())
        );
        assert_eq!(
            dest("/holdings/acme/branches/hq/departments/front"),
            Some("branches/hq/departments/front".into())
        );
        assert_eq!(dest("/holdings/acme/homeaway"), Some("homeaway".into()));
        assert_eq!(dest("/holdings/other/branches/hq"), None);
        assert_eq!(dest("/front/acme/beta/pms/holding"), None);
        assert_eq!(local_path_from_destination(None, "acme"), None);
    }

    #[test]
    fn route_and_visible_paths_match_ts() {
        assert_eq!(
            front_route_for_location("/front/acme/beta", FrontAppKind::Pms, "holding"),
            "/front/acme/beta/pms/holding/"
        );
        assert_eq!(
            front_route_for_location("/front/acme/beta", FrontAppKind::Pos, "/branches/hq"),
            "/front/acme/beta/pos/branches/hq/"
        );
        assert_eq!(
            front_visible_path("acme", "beta co", &["pms", "holding"]),
            "/acme/beta%20co/pms/holding"
        );
        assert_eq!(
            front_visible_location("acme", "beta", "branches/hq/departments/front"),
            "/acme/beta/branches/hq/departments/front/"
        );
        assert_eq!(front_visible_location("acme", "beta", ""), "/acme/beta/");
    }

    #[test]
    fn legacy_session_cookie_matches_route_regex() {
        assert!(legacy_session_cookie(Some("better-auth.session_token=abc")));
        assert!(legacy_session_cookie(Some(
            "other=1; __Secure-better-auth.session_token=abc"
        )));
        assert!(legacy_session_cookie(Some("erpx-pms.session_token=abc")));
        assert!(legacy_session_cookie(Some(
            "x=1;erpx-pos_2.session_token=abc"
        )));
        assert!(!legacy_session_cookie(Some("erpx-.session_token=abc")));
        assert!(!legacy_session_cookie(Some("erpx-PMS.session_token=abc")));
        assert!(!legacy_session_cookie(Some("session_token=abc")));
        assert!(!legacy_session_cookie(Some("better-auth.other=abc")));
        assert!(!legacy_session_cookie(None));
        assert!(!legacy_session_cookie(Some("")));
    }
}
