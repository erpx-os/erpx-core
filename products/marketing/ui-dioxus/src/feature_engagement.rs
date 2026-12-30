use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::escape;

use crate::port::{MarketingCampaignCostPort, MarketingEngagementPort};
use crate::screens::{CostPort, EngagementTimelinePanel};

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

fn valid_campaign_id(value: &str) -> bool {
    value.trim() == value && valid_id(value) && !value.trim().is_empty()
}

fn engagement_cost_link(
    port: &EngagementPort,
    access: &EngagementAccess,
    journey: EngagementJourney,
    campaign_cost_port: Option<CostPort>,
    campaign_id: Option<String>,
) -> (Option<CostPort>, Option<String>) {
    let (Some(cost), Some(campaign_id)) = (campaign_cost_port, campaign_id) else {
        return (None, None);
    };
    if !access.visible()
        || !access.can_write
        || !engagement_journey_record_enabled(journey)
        || !valid_campaign_id(&campaign_id)
    {
        return (None, None);
    }
    let stamp = port.0.scope_stamp();
    let cost_stamp = cost.0.scope_stamp();
    if stamp.is_empty() || cost_stamp.is_empty() || stamp != cost_stamp {
        return (None, None);
    }
    (Some(cost), Some(campaign_id))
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
    campaign_cost_port: Option<CostPort>,
    campaign_id: Option<String>,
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
            let (campaign_cost_port, campaign_id) = engagement_cost_link(
                &port,
                &access,
                journey,
                campaign_cost_port,
                campaign_id,
            );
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
                    campaign_cost_port,
                    campaign_id,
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
    fn cost_link_forwards_only_a_validated_pair_in_the_engagement_scope() {
        fn cost_port(slug: &str, company: &str) -> crate::screens::CostPort {
            let http: std::sync::Arc<dyn crate::port::MarketingCampaignCostPort> =
                std::sync::Arc::new(HttpMarketingEngagementPort::new(
                    "http://127.0.0.1:3100",
                    slug,
                    vec![("x-company".to_owned(), company.to_owned())],
                    FakeTransport,
                ));
            crate::screens::CostPort(http)
        }
        let headers = vec![("x-company".to_owned(), "co-1".to_owned())];
        let engagement_port: std::sync::Arc<dyn crate::port::MarketingEngagementPort> =
            std::sync::Arc::new(HttpMarketingEngagementPort::new(
                "http://127.0.0.1:3100",
                "acme",
                headers,
                FakeTransport,
            ));
        let engagement = EngagementPort(engagement_port);
        let write = access("co-1", true);
        let (port, campaign) = engagement_cost_link(
            &engagement,
            &write,
            EngagementJourney::MarketingPanel,
            Some(cost_port("acme", "co-1")),
            Some("camp-1".to_owned()),
        );
        assert!(port.is_some());
        assert_eq!(campaign.as_deref(), Some("camp-1"));
        let read_only = EngagementAccess {
            company_id: "co-1".to_owned(),
            can_read: true,
            can_write: false,
        };
        let dropped = |held_access: &EngagementAccess,
                       journey: EngagementJourney,
                       held_port: Option<crate::screens::CostPort>,
                       held_campaign: Option<String>| {
            engagement_cost_link(&engagement, held_access, journey, held_port, held_campaign)
                == (None, None)
        };
        assert!(dropped(
            &read_only,
            EngagementJourney::MarketingPanel,
            Some(cost_port("acme", "co-1")),
            Some("camp-1".to_owned())
        ));
        assert!(dropped(
            &write,
            EngagementJourney::CrmQualify,
            Some(cost_port("acme", "co-1")),
            Some("camp-1".to_owned())
        ));
        assert!(dropped(
            &access("co-1", false),
            EngagementJourney::MarketingPanel,
            Some(cost_port("acme", "co-1")),
            Some("camp-1".to_owned())
        ));
        assert!(dropped(
            &write,
            EngagementJourney::MarketingPanel,
            Some(cost_port("north", "co-1")),
            Some("camp-1".to_owned())
        ));
        assert!(dropped(
            &write,
            EngagementJourney::MarketingPanel,
            None,
            Some("camp-1".to_owned())
        ));
        assert!(dropped(
            &write,
            EngagementJourney::MarketingPanel,
            Some(cost_port("acme", "co-1")),
            None
        ));
        for held in ["", " camp-1", "camp-1 ", "camp\n1"] {
            assert!(dropped(
                &write,
                EngagementJourney::MarketingPanel,
                Some(cost_port("acme", "co-1")),
                Some(held.to_owned())
            ));
        }
        assert!(dropped(
            &write,
            EngagementJourney::MarketingPanel,
            Some(cost_port("acme", "co-1")),
            Some("c".repeat(201))
        ));
    }

    struct StubEngagement {
        stamp: &'static str,
    }

    impl crate::port::MarketingEngagementPort for StubEngagement {
        fn scope_stamp(&self) -> String {
            self.stamp.to_owned()
        }

        fn get_timeline<'a>(
            &'a self,
            _candidate_id: &'a str,
            _limit: usize,
            _cursor_version: Option<i64>,
        ) -> crate::port::Fut<'a, crate::port::TimelinePage> {
            Box::pin(async {
                Err(crate::port::EngagementError::Unavailable("stub".into()))
            })
        }

        fn record_engagement<'a>(
            &'a self,
            _candidate_id: &'a str,
            _input: &'a crate::port::RecordEngagement,
        ) -> crate::port::Fut<'a, crate::port::EngagementReceipt> {
            Box::pin(async {
                Err(crate::port::EngagementError::Unavailable("stub".into()))
            })
        }
    }

    struct StubCost {
        stamp: &'static str,
    }

    impl crate::port::MarketingCampaignCostPort for StubCost {
        fn scope_stamp(&self) -> String {
            self.stamp.to_owned()
        }

        fn link_campaign_cost<'a>(
            &'a self,
            _input: &'a crate::port::LinkCampaignCost,
        ) -> crate::port::Fut<'a, crate::port::CampaignCostReceipt> {
            Box::pin(async {
                Err(crate::port::EngagementError::Unavailable("stub".into()))
            })
        }
    }

    #[test]
    fn cost_link_drops_on_empty_stamp_and_forwards_on_match() {
        fn link(
            eng: &'static str,
            cost: &'static str,
        ) -> (Option<crate::screens::CostPort>, Option<String>) {
            let eng_port: std::sync::Arc<dyn crate::port::MarketingEngagementPort> =
                std::sync::Arc::new(StubEngagement { stamp: eng });
            let cost_port: std::sync::Arc<dyn crate::port::MarketingCampaignCostPort> =
                std::sync::Arc::new(StubCost { stamp: cost });
            engagement_cost_link(
                &EngagementPort(eng_port),
                &access("co-1", true),
                EngagementJourney::MarketingPanel,
                Some(crate::screens::CostPort(cost_port)),
                Some("camp-1".to_owned()),
            )
        }
        assert!(link("", "scope-a") == (None, None));
        assert!(link("scope-a", "") == (None, None));
        assert!(link("", "") == (None, None));
        assert!(link("scope-a", "scope-b") == (None, None));
        let (port, campaign) = link("scope-a", "scope-a");
        assert!(port.is_some());
        assert_eq!(campaign.as_deref(), Some("camp-1"));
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
        assert_eq!(
            crate::port::MarketingEngagementPort::scope_stamp(&first),
            crate::port::MarketingEngagementPort::scope_stamp(&same)
        );
        assert_ne!(
            crate::port::MarketingEngagementPort::scope_stamp(&first),
            crate::port::MarketingEngagementPort::scope_stamp(&other_company)
        );
        assert_ne!(
            crate::port::MarketingEngagementPort::scope_stamp(&first),
            crate::port::MarketingEngagementPort::scope_stamp(&other_slug)
        );
        assert!(!crate::port::MarketingEngagementPort::scope_stamp(&first).is_empty());
    }
}
