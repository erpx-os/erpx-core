use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::escape;

use crate::port::MarketingEngagementPort;
use crate::screens::EngagementTimelinePanel;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngagementAccess {
    pub company_id: String,
    pub can_read: bool,
    pub can_write: bool,
}

impl EngagementAccess {
    pub fn visible(&self) -> bool {
        engagement_entry_visible(&self.company_id, self.can_read)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngagementEntryState {
    Hidden,
    Cleared,
    Ready,
}

pub fn engagement_entry_visible(company_id: &str, can_read: bool) -> bool {
    can_read && valid_id(company_id)
}

pub fn engagement_entry_state(access: &EngagementAccess, revoked: bool) -> EngagementEntryState {
    if !access.visible() {
        EngagementEntryState::Hidden
    } else if revoked {
        EngagementEntryState::Cleared
    } else {
        EngagementEntryState::Ready
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngagementJourney {
    CrmQualify,
    MarketingPanel,
}

pub fn engagement_journey_record_enabled(journey: EngagementJourney) -> bool {
    matches!(journey, EngagementJourney::MarketingPanel)
}

pub fn engagement_shell_route(holding_slug: &str, candidate_id: &str) -> Option<String> {
    if !valid_slug(holding_slug) || !valid_id(candidate_id) {
        return None;
    }
    Some(format!(
        "/holdings/{}/customers-sales/sales/pipeline/{}",
        escape(holding_slug),
        escape(candidate_id)
    ))
}

pub fn engagement_journey_route(
    journey: EngagementJourney,
    holding_slug: &str,
    candidate_id: &str,
) -> Option<String> {
    let _ = journey;
    engagement_shell_route(holding_slug, candidate_id)
}

pub fn engagement_report_href(holding_slug: &str, candidate_id: &str) -> Option<String> {
    engagement_shell_route(holding_slug, candidate_id)
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

#[derive(Clone)]
pub struct EngagementPort(pub Arc<dyn MarketingEngagementPort>);

impl PartialEq for EngagementPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
pub fn EngagementReportEntry(
    port: EngagementPort,
    access: EngagementAccess,
    holding_slug: String,
    candidate_id: String,
    candidate_version: i64,
    candidate_status: String,
    revoked: bool,
    journey: EngagementJourney,
    on_recorded_version: Option<Callback<i64>>,
) -> Element {
    match engagement_entry_state(&access, revoked) {
        EngagementEntryState::Hidden => rsx! {},
        EngagementEntryState::Cleared => rsx! {
            section { class: "marketing-card", aria_label: "Engagement activity",
                p { class: "marketing-muted", "Engagement activity is not available in this workspace." }
            }
        },
        EngagementEntryState::Ready => {
            let href = engagement_journey_route(journey, &holding_slug, &candidate_id);
            let record_enabled = engagement_journey_record_enabled(journey);
            rsx! {
                nav { class: "marketing-nav", aria_label: "Marketing",
                    if let Some(href) = href {
                        a { href: "{href}", "Engagement activity" }
                    }
                }
                EngagementTimelinePanel {
                    port: port.clone(),
                    candidate_id,
                    candidate_version,
                    candidate_status,
                    can_write: access.can_write,
                    record_enabled,
                    on_recorded_version,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::HttpMarketingEngagementPort;
    use erpx_client::{Transport, TransportResponse};

    struct FakeTransport;

    impl Transport for FakeTransport {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            unreachable!()
        }

        fn post(&self, _url: &str, _headers: &[(String, String)], _body: &str) -> Result<TransportResponse, String> {
            unreachable!()
        }

        fn patch(&self, _url: &str, _headers: &[(String, String)], _body: &str) -> Result<TransportResponse, String> {
            unreachable!()
        }
    }

    fn access(company_id: &str, can_read: bool) -> EngagementAccess {
        EngagementAccess {
            company_id: company_id.to_owned(),
            can_read,
            can_write: can_read,
        }
    }

    #[test]
    fn entry_needs_company_and_read_role() {
        assert!(engagement_entry_visible("co-1", true));
        assert!(!engagement_entry_visible("co-1", false));
        assert!(!engagement_entry_visible("", true));
        assert!(!engagement_entry_visible("co\n1", true));
        assert!(!engagement_entry_visible(&"c".repeat(201), true));
        assert!(access("co-1", true).visible());
        assert!(!access("co-1", false).visible());
    }

    #[test]
    fn read_only_access_shows_report_without_record() {
        let read_only = EngagementAccess {
            company_id: "co-1".to_owned(),
            can_read: true,
            can_write: false,
        };
        assert!(read_only.visible());
        assert!(!read_only.can_write);
        assert_eq!(
            engagement_entry_state(&read_only, false),
            EngagementEntryState::Ready
        );
    }

    #[test]
    fn entry_state_hides_clears_and_readies() {
        assert_eq!(
            engagement_entry_state(&access("co-1", false), false),
            EngagementEntryState::Hidden
        );
        assert_eq!(
            engagement_entry_state(&access("", true), true),
            EngagementEntryState::Hidden
        );
        assert_eq!(
            engagement_entry_state(&access("co-1", true), true),
            EngagementEntryState::Cleared
        );
        assert_eq!(
            engagement_entry_state(&access("co-1", true), false),
            EngagementEntryState::Ready
        );
    }

    #[test]
    fn report_href_is_canonical_and_rejects_bad_scope() {
        assert_eq!(
            engagement_report_href("acme", "cand-1").as_deref(),
            Some("/holdings/acme/customers-sales/sales/pipeline/cand-1")
        );
        assert_eq!(
            engagement_report_href("acme", "cand 1/x").as_deref(),
            Some("/holdings/acme/customers-sales/sales/pipeline/cand%201%2Fx")
        );
        assert_eq!(engagement_report_href("Acme", "cand-1"), None);
        assert_eq!(engagement_report_href("", "cand-1"), None);
        assert_eq!(engagement_report_href("acme", ""), None);
        assert_eq!(engagement_report_href("acme", "cand\n1"), None);
    }

    #[test]
    fn journey_binds_one_record_surface_at_the_shell_route() {
        assert!(engagement_journey_record_enabled(EngagementJourney::MarketingPanel));
        assert!(!engagement_journey_record_enabled(EngagementJourney::CrmQualify));
        let shell = engagement_shell_route("acme", "cand-1");
        assert_eq!(
            shell.as_deref(),
            Some("/holdings/acme/customers-sales/sales/pipeline/cand-1")
        );
        assert_eq!(
            engagement_journey_route(EngagementJourney::CrmQualify, "acme", "cand-1"),
            shell
        );
        assert_eq!(
            engagement_journey_route(EngagementJourney::MarketingPanel, "acme", "cand-1"),
            shell
        );
        assert_eq!(
            engagement_journey_route(EngagementJourney::MarketingPanel, "Acme", "cand-1"),
            None
        );
        assert_eq!(
            engagement_journey_route(EngagementJourney::CrmQualify, "acme", ""),
            None
        );
    }

    #[test]
    fn http_scope_stamp_tracks_slug_and_context_headers() {
        let headers = vec![("x-company".to_owned(), "co-1".to_owned())];
        let first = HttpMarketingEngagementPort::new("http://127.0.0.1:3100", "acme", headers.clone(), FakeTransport);
        let same = HttpMarketingEngagementPort::new("http://127.0.0.1:3100", "acme", headers.clone(), FakeTransport);
        let other_company = HttpMarketingEngagementPort::new(
            "http://127.0.0.1:3100",
            "acme",
            vec![("x-company".to_owned(), "co-2".to_owned())],
            FakeTransport,
        );
        let other_slug = HttpMarketingEngagementPort::new("http://127.0.0.1:3100", "north", headers, FakeTransport);
        assert_eq!(first.scope_stamp(), same.scope_stamp());
        assert_ne!(first.scope_stamp(), other_company.scope_stamp());
        assert_ne!(first.scope_stamp(), other_slug.scope_stamp());
        assert!(!first.scope_stamp().is_empty());
    }
}
