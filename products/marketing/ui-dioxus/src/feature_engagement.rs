use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use dioxus::prelude::*;
use erpx_client::wire::{escape, valid_command_key};

use crate::port::{
    CampaignCostReceipt, EngagementError, EngagementEvent, EngagementReceipt, LinkCampaignCost,
    MarketingCampaignCostPort, MarketingEngagementPort, RecordEngagement, TimelinePage,
    append_timeline, build_link_campaign_cost, build_record_engagement, engagement_meta,
    engagement_roi_lines, engagement_title,
};
use crate::shared::CSS;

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

pub(crate) fn recordable_version(signal: i64, page_version: Option<i64>) -> i64 {
    page_version.map_or(signal, |page| page.max(signal))
}
pub fn engagement_record_allowed(
    record_enabled: bool,
    loaded: bool,
    status: &str,
    version: i64,
) -> bool {
    record_enabled && loaded && engagement_can_record(status, version)
}
fn same_content(left: &RecordEngagement, right: &RecordEngagement) -> bool {
    left.event_type == right.event_type
        && left.channel == right.channel
        && left.reason == right.reason
}
pub(crate) enum RetryAction {
    Send(RecordEngagement),
    AlreadyRecorded,
    HeldConflict,
}
fn held_recorded(held: &RecordEngagement, rows: &[EngagementEvent]) -> bool {
    rows.iter().any(|event| {
        event.version == held.expected_version + 1
            && event.event_type == held.event_type
            && event.channel == held.channel
            && event.evidence == held.reason
    })
}
pub(crate) fn persisted_engagement(
    candidate_id: &str,
    built: &RecordEngagement,
    receipt: &EngagementReceipt,
    page: &TimelinePage,
) -> bool {
    receipt.id == candidate_id
        && receipt.version == built.expected_version + 1
        && page.candidate_id == candidate_id
        && page.candidate_version == receipt.version
        && held_recorded(built, &page.items)
}
pub(crate) fn retry_action(
    pending: &Option<RecordEngagement>,
    fresh: &RecordEngagement,
    version_now: i64,
    rows: &[EngagementEvent],
) -> RetryAction {
    match pending {
        Some(held) if same_content(held, fresh) => {
            if version_now > held.expected_version {
                if held_recorded(held, rows) {
                    RetryAction::AlreadyRecorded
                } else {
                    RetryAction::HeldConflict
                }
            } else {
                RetryAction::Send(held.clone())
            }
        }
        _ => RetryAction::Send(fresh.clone()),
    }
}
pub fn engagement_rows(first: &TimelinePage, older: &[EngagementEvent]) -> Vec<EngagementEvent> {
    let mut merged = append_timeline(&first.items, &TimelinePage {
        candidate_id: first.candidate_id.clone(),
        candidate_status: first.candidate_status.clone(),
        candidate_version: first.candidate_version,
        items: older.to_vec(),
        next_cursor_version: None,
        roi: first.roi.clone(),
    });
    merged.sort_by(|left, right| right.version.cmp(&left.version));
    merged
}
pub fn engagement_cleared(error: &EngagementError) -> bool {
    matches!(
        error,
        EngagementError::Unauthorized | EngagementError::Denied(_) | EngagementError::NotFound
    )
}
pub fn engagement_can_record(status: &str, version: i64) -> bool {
    status == "pending" && version >= 1
}
#[derive(Clone)]
pub struct CostPort(pub Arc<dyn MarketingCampaignCostPort>);

impl PartialEq for CostPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) && self.0.scope_stamp() == other.0.scope_stamp()
    }
}
pub fn campaign_cost_allowed(
    can_write: bool,
    record_enabled: bool,
    loaded: bool,
    campaign_id: &str,
) -> bool {
    can_write
        && record_enabled
        && loaded
        && !campaign_id.trim().is_empty()
        && campaign_id.trim() == campaign_id
        && campaign_id.chars().count() <= 200
        && !campaign_id.chars().any(char::is_control)
}
pub(crate) fn cost_scope_key(port: &Arc<dyn MarketingCampaignCostPort>) -> String {
    format!(
        "{}:{}",
        Arc::as_ptr(port).cast::<()>() as usize,
        port.scope_stamp()
    )
}
pub(crate) fn persisted_campaign_cost(
    candidate_id: &str,
    receipt: &CampaignCostReceipt,
    page: &TimelinePage,
    linked_before: Option<i64>,
) -> bool {
    let linked_now = page.roi.as_ref().and_then(|roi| roi.linked_cost_minor);
    receipt.version == 1
        && receipt
            .id
            .strip_prefix("campaign-cost-")
            .map_or(false, valid_command_key)
        && page.candidate_id == candidate_id
        && match (linked_before, linked_now) {
            (Some(before), Some(now)) => now > before,
            (None, Some(now)) => now > 0,
            _ => false,
        }
}
pub(crate) enum CostRetryAction {
    Send(LinkCampaignCost),
    ReloadOnly,
    AlreadyRecorded,
}
pub(crate) fn cost_retry_action(
    pending: &Option<(LinkCampaignCost, CampaignCostReceipt, Option<i64>)>,
    fresh: &LinkCampaignCost,
    candidate_id: &str,
    page: Option<&TimelinePage>,
) -> CostRetryAction {
    match pending {
        Some((held, receipt, linked_before)) if held == fresh => {
            if page.map_or(false, |page| {
                persisted_campaign_cost(candidate_id, receipt, page, *linked_before)
            }) {
                CostRetryAction::AlreadyRecorded
            } else {
                CostRetryAction::ReloadOnly
            }
        }
        _ => CostRetryAction::Send(fresh.clone()),
    }
}
pub(crate) fn cost_receipt_line(receipt: &CampaignCostReceipt) -> String {
    format!(
        "Linked campaign cost {} · revision {}",
        receipt.id, receipt.version
    )
}
static PORT_SCOPES: OnceLock<Mutex<HashMap<usize, (usize, Weak<dyn MarketingEngagementPort>, String)>>> =
    OnceLock::new();
static NEXT_PORT_SCOPE: AtomicUsize = AtomicUsize::new(1);

pub fn port_scope(port: &Arc<dyn MarketingEngagementPort>) -> usize {
    let key = Arc::as_ptr(port).cast::<()>() as usize;
    let stamp = port.scope_stamp();
    let mut scopes = PORT_SCOPES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    scopes.retain(|_, (_, weak, _)| weak.upgrade().is_some());
    if let Some((id, weak, seen)) = scopes.get(&key) {
        if seen == &stamp {
            if let Some(live) = weak.upgrade() {
                if Arc::ptr_eq(&live, port) {
                    return *id;
                }
            }
        }
    }
    let id = NEXT_PORT_SCOPE.fetch_add(1, Ordering::Relaxed);
    scopes.insert(key, (id, Arc::downgrade(port), stamp));
    id
}
#[component]
pub fn EngagementTimelinePanel(
    port: EngagementPort,
    candidate_id: String,
    candidate_version: i64,
    candidate_status: String,
    can_write: bool,
    record_enabled: bool,
    on_recorded_version: Option<Callback<i64>>,
    campaign_cost_port: Option<CostPort>,
    campaign_id: Option<String>,
) -> Element {
    let port = port.0;
    let mut stamp = use_signal(|| 0_i64);
    let mut version = use_signal(|| candidate_version);
    let mut status = use_signal(|| candidate_status.clone());
    let mut extra = use_signal(Vec::<EngagementEvent>::new);
    let mut next_cursor = use_signal(|| None::<i64>);
    let mut older_loading = use_signal(|| false);
    let mut load_error = use_signal(|| None::<String>);
    let mut f_event = use_signal(String::new);
    let mut f_channel = use_signal(String::new);
    let mut f_reason = use_signal(String::new);
    let mut form_error = use_signal(|| None::<String>);
    let mut recording = use_signal(|| false);
    let mut pending_retry = use_signal(|| None::<RecordEngagement>);
    let mut c_journal = use_signal(String::new);
    let mut c_evidence = use_signal(String::new);
    let mut c_error = use_signal(|| None::<String>);
    let mut c_receipt = use_signal(|| None::<String>);
    let mut cost_page = use_signal(|| None::<TimelinePage>);
    let mut linking = use_signal(|| false);
    let mut pending_cost = use_signal(|| None::<(LinkCampaignCost, CampaignCostReceipt, Option<i64>)>);
    let mut cost_key_sig = use_signal(|| {
        campaign_cost_port
            .as_ref()
            .map(|held| cost_scope_key(&held.0))
    });
    let mut scope_sig = use_signal(|| port_scope(&port));
    let scope_now = port_scope(&port);
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now);
        let mut held = extra;
        held.set(Vec::new());
        let mut held = next_cursor;
        held.set(None);
        let mut held = f_event;
        held.set(String::new());
        let mut held = f_channel;
        held.set(String::new());
        let mut held = f_reason;
        held.set(String::new());
        let mut held = form_error;
        held.set(None);
        let mut held = load_error;
        held.set(None);
        let mut held = status;
        held.set(candidate_status.clone());
        let mut held = version;
        held.set(candidate_version);
        let mut held = c_journal;
        held.set(String::new());
        let mut held = c_evidence;
        held.set(String::new());
        let mut held = c_error;
        held.set(None);
        let mut held = c_receipt;
        held.set(None);
        let mut held = cost_page;
        held.set(None);
        let mut held = linking;
        held.set(false);
        let mut held = pending_cost;
        held.set(None);
    }
    let cost_key_now = campaign_cost_port
        .as_ref()
        .map(|held| cost_scope_key(&held.0));
    if *cost_key_sig.peek() != cost_key_now {
        cost_key_sig.set(cost_key_now);
        let mut held = c_journal;
        held.set(String::new());
        let mut held = c_evidence;
        held.set(String::new());
        let mut held = c_error;
        held.set(None);
        let mut held = c_receipt;
        held.set(None);
        let mut held = cost_page;
        held.set(None);
        let mut held = linking;
        held.set(false);
        let mut held = pending_cost;
        held.set(None);
    }
    let first_port = port.clone();
    let first_candidate = candidate_id.clone();
    let first = use_resource(move || {
        let p = first_port.clone();
        let candidate = first_candidate.clone();
        async move {
            let fetched = *scope_sig.read();
            let _ = stamp.read().clone();
            (fetched, p.get_timeline(&candidate, 50, None).await)
        }
    });
    let snapshot = first.read();
    let scoped_page: Option<&Result<TimelinePage, EngagementError>> = match (*snapshot).as_ref() {
        Some((tag, result)) if *tag == scope_now => Some(result),
        _ => None,
    };
    let waiting = scoped_page.is_none() && snapshot.is_none();
    let cleared_now = matches!(scoped_page, Some(Err(error)) if engagement_cleared(error));
    let error_text = match scoped_page {
        Some(Err(error)) if !engagement_cleared(error) => Some(error.to_string()),
        _ => None,
    };
    let resource_page: Option<TimelinePage> = match scoped_page {
        Some(Ok(page)) => Some(page.clone()),
        _ => None,
    };
    let page_owned: Option<TimelinePage> = match (cost_page.read().clone(), resource_page) {
        (Some(cost), Some(resource))
            if cost.candidate_id == resource.candidate_id
                && cost.candidate_version >= resource.candidate_version =>
        {
            Some(cost)
        }
        (Some(cost), None) => Some(cost),
        (_, resource) => resource,
    };
    let rows: Vec<EngagementEvent> = match &page_owned {
        Some(page) => engagement_rows(page, &extra.read().clone()),
        None => Vec::new(),
    };
    let cursor_now = match &page_owned {
        Some(page) => page.next_cursor_version.or_else(|| {
            if extra.read().is_empty() {
                None
            } else {
                next_cursor.read().clone()
            }
        }),
        None => None,
    };
    let status_now = match &page_owned {
        Some(page) => page.candidate_status.clone(),
        None => status.read().clone(),
    };
    let version_now = recordable_version(
        version.read().clone(),
        page_owned.as_ref().map(|page| page.candidate_version),
    );
    let can_record = can_write
        && engagement_record_allowed(
            record_enabled,
            page_owned.is_some(),
            &status_now,
            version_now,
        );
    let port_more = port.clone();
    let candidate_more = candidate_id.clone();
    let load_older = move |_: MouseEvent| {
        let Some(cursor) = cursor_now else {
            return;
        };
        if older_loading.read().clone() {
            return;
        }
        let p = port_more.clone();
        let candidate = candidate_more.clone();
        let scope_at = scope_now;
        spawn(async move {
            let mut loading = older_loading;
            loading.set(true);
            let result = p.get_timeline(&candidate, 50, Some(cursor)).await;
            if port_scope(&p) != scope_at {
                let mut loading = older_loading;
                loading.set(false);
                return;
            }
            match result {
                Ok(page) => {
                    let merged = append_timeline(&extra.read().clone(), &page);
                    let mut held = extra;
                    held.set(merged);
                    let mut held_cursor = next_cursor;
                    held_cursor.set(page.next_cursor_version);
                    let mut held_error = load_error;
                    held_error.set(None);
                }
                Err(error) => {
                    let mut held_error = load_error;
                    held_error.set(Some(error.to_string()));
                }
            }
            let mut loading = older_loading;
            loading.set(false);
        });
    };
    let retry_port_stamp = stamp;
    let retry = move |_: MouseEvent| {
        let mut held = retry_port_stamp;
        let next = *held.read() + 1;
        held.set(next);
    };
    let port_submit = port.clone();
    let candidate_submit = candidate_id.clone();
    let rows_submit = rows.clone();
    let recorded_callback = on_recorded_version.clone();
    let submit = move |_: MouseEvent| {
        if recording.read().clone() {
            return;
        }
        let fresh = build_record_engagement(
            version_now,
            &f_event.read().clone(),
            &f_channel.read().clone(),
            &f_reason.read().clone(),
        );
        let fresh = match fresh {
            Ok(fresh) => fresh,
            Err(error) => {
                let mut held = form_error;
                held.set(Some(error.to_string()));
                return;
            }
        };
        let built = match retry_action(
            &pending_retry.read().clone(),
            &fresh,
            version_now,
            &rows_submit,
        ) {
            RetryAction::Send(built) => built,
            RetryAction::HeldConflict => {
                let mut held_error = form_error;
                held_error.set(Some(
                    "conflict: candidate changed before this engagement was recorded; your entries were kept, review the timeline and edit before recording again"
                        .to_owned(),
                ));
                return;
            }
            RetryAction::AlreadyRecorded => {
                let mut held_pending = pending_retry;
                held_pending.set(None);
                let mut held_event = f_event;
                held_event.set(String::new());
                let mut held_channel = f_channel;
                held_channel.set(String::new());
                let mut held_reason = f_reason;
                held_reason.set(String::new());
                let mut held_error = form_error;
                held_error.set(None);
                return;
            }
        };
        let mut busy = recording;
        busy.set(true);
        let mut held_pending = pending_retry;
        held_pending.set(Some(built.clone()));
        let p = port_submit.clone();
        let candidate = candidate_submit.clone();
        let scope_at = scope_now;
        let recorded_callback = recorded_callback.clone();
        spawn(async move {
            let mut failed = form_error;
            failed.set(None);
            let recorded = p.record_engagement(&candidate, &built).await;
            if port_scope(&p) != scope_at {
                let mut busy = recording;
                busy.set(false);
                return;
            }
            match recorded {
                Ok(receipt) => match p.get_timeline(&candidate, 50, None).await {
                    Ok(page) if port_scope(&p) == scope_at => {
                        if !persisted_engagement(&candidate, &built, &receipt, &page) {
                            let mut held_version = version;
                            held_version.set(page.candidate_version);
                            let mut held = form_error;
                            held.set(Some(
                                "conflict: recorded engagement was not confirmed in the persisted timeline; your entries were kept, review the timeline before recording again"
                                    .to_owned(),
                            ));
                            let mut held_stamp = stamp;
                            let next = *held_stamp.read() + 1;
                            held_stamp.set(next);
                            let mut busy = recording;
                            busy.set(false);
                            return;
                        }
                        let recorded_version = receipt.version;
                        let mut held_version = version;
                        held_version.set(recorded_version);
                        if let Some(callback) = recorded_callback {
                            callback.call(recorded_version);
                        }
                        let mut held_event = f_event;
                        held_event.set(String::new());
                        let mut held_channel = f_channel;
                        held_channel.set(String::new());
                        let mut held_reason = f_reason;
                        held_reason.set(String::new());
                        let mut held_extra = extra;
                        held_extra.set(Vec::new());
                        let mut held_cursor = next_cursor;
                        held_cursor.set(None);
                        let mut held_status = status;
                        held_status.set(page.candidate_status.clone());
                        let mut held_pending = pending_retry;
                        held_pending.set(None);
                        let mut held_stamp = stamp;
                        let next = *held_stamp.read() + 1;
                        held_stamp.set(next);
                    }
                    Ok(_) => {}
                    Err(error) => {
                        let mut held = form_error;
                        held.set(Some(error.to_string()));
                        let mut held_stamp = stamp;
                        let next = *held_stamp.read() + 1;
                        held_stamp.set(next);
                    }
                },
                Err(error) => {
                    let mut held = form_error;
                    held.set(Some(error.to_string()));
                    let mut held_stamp = stamp;
                    let next = *held_stamp.read() + 1;
                    held_stamp.set(next);
                }
            }
            let mut busy = recording;
            busy.set(false);
        });
    };
    let can_link_cost = campaign_cost_port.is_some()
        && campaign_cost_allowed(
            can_write,
            record_enabled,
            page_owned.is_some(),
            campaign_id.as_deref().unwrap_or_default(),
        );
    let cost_submit_port = campaign_cost_port.clone();
    let campaign_cost_id = campaign_id.clone();
    let candidate_cost = candidate_id.clone();
    let tile_cost = port.clone();
    let cost_loaded = page_owned.is_some();
    let cost_linked_before = page_owned
        .as_ref()
        .and_then(|page| page.roi.as_ref())
        .and_then(|roi| roi.linked_cost_minor);
    let cost_key_at = cost_key_sig;
    let scope_sig_at = scope_sig;
    let page_cost = page_owned.clone();
    let link_cost = move |_: MouseEvent| {
        if linking.read().clone() || recording.read().clone() || older_loading.read().clone() {
            return;
        }
        let Some(cost_port) = cost_submit_port.clone() else {
            return;
        };
        let Some(campaign) = campaign_cost_id.clone() else {
            return;
        };
        if !campaign_cost_allowed(can_write, record_enabled, cost_loaded, &campaign) {
            return;
        }
        let fresh = match build_link_campaign_cost(
            &campaign,
            &c_journal.read().clone(),
            &c_evidence.read().clone(),
        ) {
            Ok(built) => built,
            Err(error) => {
                let mut held_receipt = c_receipt;
                held_receipt.set(None);
                let mut held = c_error;
                held.set(Some(error.to_string()));
                return;
            }
        };
        let tile = tile_cost.clone();
        let sent_scope = cost_scope_key(&cost_port.0);
        let candidate = candidate_cost.clone();
        let scope_at = scope_now;
        let page_now = page_cost.clone();
        match cost_retry_action(
            &pending_cost.read().clone(),
            &fresh,
            &candidate,
            page_now.as_ref(),
        ) {
            CostRetryAction::AlreadyRecorded => {
                if let Some((_, receipt, _)) = pending_cost.read().clone() {
                    if let Some(page) = page_now.clone() {
                        let mut held_page = cost_page;
                        held_page.set(Some(page));
                    }
                    let mut held_receipt = c_receipt;
                    held_receipt.set(Some(cost_receipt_line(&receipt)));
                }
                let mut held_pending = pending_cost;
                held_pending.set(None);
                let mut held_journal = c_journal;
                held_journal.set(String::new());
                let mut held_evidence = c_evidence;
                held_evidence.set(String::new());
                let mut held_error = c_error;
                held_error.set(None);
                return;
            }
            CostRetryAction::ReloadOnly => {
                let Some((_, receipt, linked_before)) = pending_cost.read().clone() else {
                    return;
                };
                let mut held_receipt = c_receipt;
                held_receipt.set(None);
                let mut busy = linking;
                busy.set(true);
                let tile = tile.clone();
                spawn(async move {
                    let mut held_error = c_error;
                    held_error.set(None);
                    let readback = tile.get_timeline(&candidate, 50, None).await;
                    if port_scope(&tile) != scope_at
                        || *scope_sig_at.peek() != scope_at
                        || cost_key_at.peek().as_deref() != Some(sent_scope.as_str())
                    {
                        let mut busy = linking;
                        busy.set(false);
                        return;
                    }
                    match readback {
                        Ok(page) => {
                            if persisted_campaign_cost(
                                &candidate,
                                &receipt,
                                &page,
                                linked_before,
                            ) {
                                let mut held_page = cost_page;
                                held_page.set(Some(page.clone()));
                                let mut held_receipt = c_receipt;
                                held_receipt.set(Some(cost_receipt_line(&receipt)));
                                let mut held_version = version;
                                held_version.set(page.candidate_version);
                                let mut held_extra = extra;
                                held_extra.set(Vec::new());
                                let mut held_cursor = next_cursor;
                                held_cursor.set(None);
                                let mut held_status = status;
                                held_status.set(page.candidate_status.clone());
                                let mut held_journal = c_journal;
                                held_journal.set(String::new());
                                let mut held_evidence = c_evidence;
                                held_evidence.set(String::new());
                                let mut held_pending = pending_cost;
                                held_pending.set(None);
                            } else {
                                let mut held_version = version;
                                held_version.set(page.candidate_version);
                                let mut held_status = status;
                                held_status.set(page.candidate_status.clone());
                                let mut held = c_error;
                                held.set(Some(
                                    "conflict: linked campaign cost was not confirmed in the ROI readback; your entries were kept, review the ROI readback before linking again"
                                        .to_owned(),
                                ));
                                let mut held_stamp = stamp;
                                let next = *held_stamp.read() + 1;
                                held_stamp.set(next);
                            }
                        }
                        Err(_) => {
                            let mut held = c_error;
                            held.set(Some(
                                "campaign cost link was recorded but the ROI readback could not be loaded; retry to reload the readback without linking again, your entries were kept"
                                    .to_owned(),
                            ));
                            let mut held_stamp = stamp;
                            let next = *held_stamp.read() + 1;
                            held_stamp.set(next);
                        }
                    }
                    let mut busy = linking;
                    busy.set(false);
                });
                return;
            }
            CostRetryAction::Send(built) => {
                let mut held_receipt = c_receipt;
                held_receipt.set(None);
                let mut busy = linking;
                busy.set(true);
                spawn(async move {
            let mut held_error = c_error;
            held_error.set(None);
            let linked = cost_port.0.link_campaign_cost(&built).await;
            if *scope_sig_at.peek() != scope_at
                || cost_key_at.peek().as_deref() != Some(sent_scope.as_str())
            {
                let mut busy = linking;
                busy.set(false);
                return;
            }
            match linked {
                Ok(receipt) => {
                    let mut held_pending = pending_cost;
                    held_pending.set(Some((built.clone(), receipt.clone(), cost_linked_before)));
                    match tile.get_timeline(&candidate, 50, None).await {
                    Ok(page)
                        if *scope_sig_at.peek() == scope_at
                            && port_scope(&tile) == scope_at
                            && cost_key_at.peek().as_deref() == Some(sent_scope.as_str()) =>
                    {
                        if !persisted_campaign_cost(
                            &candidate,
                            &receipt,
                            &page,
                            cost_linked_before,
                        ) {
                            let mut held_version = version;
                            held_version.set(page.candidate_version);
                            let mut held_status = status;
                            held_status.set(page.candidate_status.clone());
                            let mut held = c_error;
                            held.set(Some(
                                "conflict: linked campaign cost was not confirmed in the ROI readback; your entries were kept, review the ROI readback before linking again"
                                    .to_owned(),
                            ));
                            let mut held_stamp = stamp;
                            let next = *held_stamp.read() + 1;
                            held_stamp.set(next);
                            let mut busy = linking;
                            busy.set(false);
                            return;
                        }
                        let mut held_page = cost_page;
                        held_page.set(Some(page.clone()));
                        let mut held_receipt = c_receipt;
                        held_receipt.set(Some(cost_receipt_line(&receipt)));
                        let mut held_version = version;
                        held_version.set(page.candidate_version);
                        let mut held_extra = extra;
                        held_extra.set(Vec::new());
                        let mut held_cursor = next_cursor;
                        held_cursor.set(None);
                        let mut held_status = status;
                        held_status.set(page.candidate_status.clone());
                        let mut held_journal = c_journal;
                        held_journal.set(String::new());
                        let mut held_evidence = c_evidence;
                        held_evidence.set(String::new());
                        let mut held_pending = pending_cost;
                        held_pending.set(None);
                    }
                    Ok(_) => {}
                    Err(_) => {
                        if *scope_sig_at.peek() == scope_at
                            && cost_key_at.peek().as_deref() == Some(sent_scope.as_str())
                        {
                            let mut held = c_error;
                            held.set(Some(
                                "campaign cost link was recorded but the ROI readback could not be loaded; retry to reload the readback without linking again, your entries were kept"
                                    .to_owned(),
                            ));
                            let mut held_stamp = stamp;
                            let next = *held_stamp.read() + 1;
                            held_stamp.set(next);
                        }
                    }
                    }
                }
                Err(error) => {
                    if *scope_sig_at.peek() == scope_at
                        && cost_key_at.peek().as_deref() == Some(sent_scope.as_str())
                    {
                        let mut held = c_error;
                        held.set(Some(error.to_string()));
                        let mut held_stamp = stamp;
                        let next = *held_stamp.read() + 1;
                        held_stamp.set(next);
                    }
                }
            }
            let mut busy = linking;
            busy.set(false);
                });
            }
        }
    };
    let event_text = f_event.read().clone();
    let channel_text = f_channel.read().clone();
    let reason_text = f_reason.read().clone();
    let journal_text = c_journal.read().clone();
    let evidence_text = c_evidence.read().clone();
    let cost_error_now = c_error.read().clone();
    let cost_receipt_now = c_receipt.read().clone();
    let linking_now = linking.read().clone();
    let cost_pending_now = pending_cost.read().clone().is_some();
    let link_label = if linking_now {
        "Linking…"
    } else if cost_pending_now {
        "Reload ROI readback"
    } else {
        "Link campaign cost"
    };
    let campaign_text = campaign_id.clone().unwrap_or_default();
    let form_error_now = form_error.read().clone();
    let load_error_now = load_error.read().clone();
    let busy_now = recording.read().clone() || older_loading.read().clone();
    let page_line: Option<String> = page_owned.as_ref().map(|page| {
        format!(
            "Candidate status {} · revision {}",
            page.candidate_status, page.candidate_version
        )
    });
    let roi_lines: Vec<String> = page_owned
        .as_ref()
        .map(|page| engagement_roi_lines(page.roi.as_ref()))
        .unwrap_or_default();
    rsx! {
        div { class: "marketing-root",
            style { "{CSS}" }
            section { class: "marketing-card", aria_label: "Engagement activity timeline",
                h2 { class: "marketing-h2", "Engagement activity" }
                p { class: "marketing-muted", "Scoped to this lead candidate in your current workspace. Newest activity first." }
                if waiting {
                    p { class: "marketing-muted", "Loading engagement activity…" }
                }
                if cleared_now {
                    p { class: "marketing-muted", "Engagement activity is not available in this workspace." }
                    button {
                        class: "marketing-button",
                        r#type: "button",
                        onclick: retry,
                        "Retry"
                    }
                }
                if let Some(message) = error_text {
                    p { class: "marketing-error", role: "alert", "{message}" }
                    button {
                        class: "marketing-button",
                        r#type: "button",
                        onclick: retry,
                        "Retry"
                    }
                }
                if page_line.is_some() {
                    p { class: "marketing-muted", "{page_line.clone().unwrap_or_default()}" }
                }
                if rows.is_empty() && page_owned.is_some() {
                    p { class: "marketing-muted", "No engagement activity recorded yet." }
                }
                if page_owned.is_some() {
                    section { class: "marketing-card", aria_label: "Engagement ROI",
                        h3 { class: "marketing-h2", "ROI readback" }
                        for line in &roi_lines {
                            p { class: "marketing-muted", "{line}" }
                        }
                    }
                }
                if can_link_cost {
                    section { class: "marketing-card", aria_label: "Link campaign cost",
                        h3 { class: "marketing-h2", "Link campaign cost" }
                        p { class: "marketing-muted", "Link a posted finance journal line to campaign {campaign_text}. The ROI readback above updates after linking." }
                        label { class: "marketing-form-label",
                            "Journal line"
                            input {
                                class: "marketing-input",
                                r#type: "text",
                                value: "{journal_text}",
                                maxlength: "200",
                                oninput: move |event| {
                                    let mut held = c_journal;
                                    held.set(event.value());
                                },
                            }
                        }
                        label { class: "marketing-form-label",
                            "Evidence"
                            textarea {
                                class: "marketing-input",
                                value: "{evidence_text}",
                                maxlength: "2000",
                                oninput: move |event| {
                                    let mut held = c_evidence;
                                    held.set(event.value());
                                },
                            }
                        }
                        if let Some(message) = cost_error_now {
                            p { class: "marketing-error", role: "alert", "{message}" }
                        }
                        if let Some(message) = cost_receipt_now {
                            p { class: "marketing-muted", "{message}" }
                        }
                        button {
                            class: "marketing-button",
                            r#type: "button",
                            disabled: busy_now || linking_now,
                            onclick: link_cost,
                            "{link_label}"
                        }
                    }
                }
                ol { class: "marketing-timeline",
                    for event in &rows {
                        li { key: "{event.id}", class: "marketing-timeline-item",
                            strong { "{engagement_title(event)}" }
                            div { class: "marketing-muted", "{engagement_meta(event)}" }
                            p { "{event.evidence}" }
                            small { class: "marketing-muted", "by {event.actor_id}" }
                        }
                    }
                }
                if cursor_now.is_some() {
                    button {
                        class: "marketing-button",
                        r#type: "button",
                        disabled: busy_now,
                        onclick: load_older,
                        if older_loading.read().clone() { "Loading…" } else { "Load older activity" }
                    }
                }
                if let Some(message) = load_error_now {
                    p { class: "marketing-error", role: "alert", "{message}" }
                }
            }
            if can_record {
                section { class: "marketing-card", aria_label: "Record engagement",
                    h2 { class: "marketing-h2", "Record engagement" }
                    label { class: "marketing-form-label",
                        "Event"
                        input {
                            class: "marketing-input",
                            r#type: "text",
                            value: "{event_text}",
                            maxlength: "80",
                            oninput: move |event| {
                                let mut held = f_event;
                                held.set(event.value());
                            },
                        }
                    }
                    label { class: "marketing-form-label",
                        "Channel"
                        input {
                            class: "marketing-input",
                            r#type: "text",
                            value: "{channel_text}",
                            maxlength: "80",
                            oninput: move |event| {
                                let mut held = f_channel;
                                held.set(event.value());
                            },
                        }
                    }
                    label { class: "marketing-form-label",
                        "Evidence"
                        textarea {
                            class: "marketing-input",
                            value: "{reason_text}",
                            maxlength: "3000",
                            oninput: move |event| {
                                let mut held = f_reason;
                                held.set(event.value());
                            },
                        }
                    }
                    if let Some(message) = form_error_now {
                        p { class: "marketing-error", role: "alert", "{message}" }
                    }
                    button {
                        class: "marketing-button",
                        r#type: "button",
                        disabled: busy_now,
                        onclick: submit,
                        if recording.read().clone() { "Recording…" } else { "Record engagement" }
                    }
                }
            }
        }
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
        fn cost_port(slug: &str, company: &str) -> CostPort {
            let http: std::sync::Arc<dyn crate::port::MarketingCampaignCostPort> =
                std::sync::Arc::new(HttpMarketingEngagementPort::new(
                    "http://127.0.0.1:3100",
                    slug,
                    vec![("x-company".to_owned(), company.to_owned())],
                    FakeTransport,
                ));
            CostPort(http)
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
                       held_port: Option<CostPort>,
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
        ) -> (Option<CostPort>, Option<String>) {
            let eng_port: std::sync::Arc<dyn crate::port::MarketingEngagementPort> =
                std::sync::Arc::new(StubEngagement { stamp: eng });
            let cost_port: std::sync::Arc<dyn crate::port::MarketingCampaignCostPort> =
                std::sync::Arc::new(StubCost { stamp: cost });
            engagement_cost_link(
                &EngagementPort(eng_port),
                &access("co-1", true),
                EngagementJourney::MarketingPanel,
                Some(CostPort(cost_port)),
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
