use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use dioxus::prelude::*;
use erpx_client::wire::valid_command_key;

use crate::asset_port::{
    ASSET_KINDS, AssetAction, AssetReceipt, AssetRow, CreateAsset, MarketingAssetPort, ReviewAsset,
    asset_action_ready, asset_preview_lines, asset_readiness, build_create_asset, build_review_asset,
};
use crate::feature_engagement::EngagementPort;
use crate::port::{
    CampaignCostReceipt, EngagementError, EngagementEvent, EngagementReceipt, LinkCampaignCost,
    MarketingCampaignCostPort, MarketingEngagementPort, RecordEngagement, TimelinePage,
    append_timeline, build_link_campaign_cost, build_record_engagement, engagement_meta,
    engagement_roi_lines, engagement_title,
};

pub(crate) const CSS: &str = include_str!("marketing.css");

fn recordable_version(signal: i64, page_version: Option<i64>) -> i64 {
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

enum RetryAction {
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

fn persisted_engagement(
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

fn retry_action(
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

#[derive(Clone)]
pub struct AssetPort(pub Arc<dyn MarketingAssetPort>);

impl PartialEq for AssetPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) && self.0.scope_stamp() == other.0.scope_stamp()
    }
}

pub fn asset_create_allowed(can_write: bool, loaded: bool) -> bool {
    can_write && loaded
}

pub fn asset_decision_allowed(
    can_write: bool,
    row: &AssetRow,
    action: AssetAction,
    actor_id: Option<&str>,
) -> bool {
    can_write && asset_action_ready(row, action, actor_id).is_ok()
}

fn decision_asset(
    rows: &[AssetRow],
    manual_id: &str,
    selected_asset: Option<&str>,
    action: AssetAction,
) -> Option<AssetRow> {
    let expected_status = action.expected_status();
    match selected_asset {
        Some(id) => rows
            .iter()
            .find(|row| {
                row.id == id
                    && ASSET_KINDS.contains(&row.kind.as_str())
                    && row.status == expected_status
            })
            .cloned(),
        None => {
            if manual_id.is_empty() {
                return None;
            }
            rows.iter()
                .find(|row| {
                    row.id == manual_id
                        && ASSET_KINDS.contains(&row.kind.as_str())
                        && row.status == expected_status
                })
                .cloned()
        }
    }
}

fn asset_scope_key(port: &Arc<dyn MarketingAssetPort>) -> String {
    format!(
        "{}:{}",
        Arc::as_ptr(port).cast::<()>() as usize,
        port.scope_stamp()
    )
}

fn asset_completion_stale(current_scope: &str, scope_at: &str, current_generation: i64, generation_at: i64) -> bool {
    current_scope != scope_at || current_generation != generation_at
}

fn parse_asset_json(text: &str, field: &str) -> Result<serde_json::Map<String, serde_json::Value>, EngagementError> {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(serde_json::Value::Object(map)) => Ok(map),
        _ => Err(EngagementError::Invalid(format!(
            "{field} must be a JSON object"
        ))),
    }
}

fn persisted_created(rows: &[AssetRow], receipt: &AssetReceipt) -> bool {
    receipt.status == "draft"
        && receipt.version == 1
        && rows
            .iter()
            .any(|row| row.id == receipt.id && row.status == "draft" && row.version == 1)
}

fn persisted_reviewed(
    rows: &[AssetRow],
    receipt: &AssetReceipt,
    action: AssetAction,
    expected_version: i64,
) -> bool {
    receipt.status == action.status()
        && receipt.version == expected_version + 1
        && rows
            .iter()
            .any(|row| row.id == receipt.id && row.status == receipt.status && row.version == receipt.version)
}

fn asset_receipt_line(receipt: &AssetReceipt) -> String {
    format!(
        "Recorded asset {} · {} · revision {}",
        receipt.id, receipt.status, receipt.version
    )
}

fn cost_scope_key(port: &Arc<dyn MarketingCampaignCostPort>) -> String {
    format!(
        "{}:{}",
        Arc::as_ptr(port).cast::<()>() as usize,
        port.scope_stamp()
    )
}

fn persisted_campaign_cost(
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

enum CostRetryAction {
    Send(LinkCampaignCost),
    ReloadOnly,
    AlreadyRecorded,
}

fn cost_retry_action(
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

fn cost_receipt_line(receipt: &CampaignCostReceipt) -> String {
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
pub fn MarketingAssetsPanel(port: AssetPort, can_write: bool, selected_asset: Option<String>) -> Element {
    let port = port.0;
    let mut stamp = use_signal(|| 0_i64);
    let mut verified_rows = use_signal(|| None::<Vec<AssetRow>>);
    let mut scope_sig = use_signal(|| asset_scope_key(&port));
    let mut gen_sig = use_signal(|| 0_i64);
    let scope_now = asset_scope_key(&port);
    let mut f_kind = use_signal(|| "content".to_owned());
    let mut f_name = use_signal(String::new);
    let mut f_config = use_signal(|| "{}".to_owned());
    let mut f_preview = use_signal(|| "{}".to_owned());
    let mut create_error = use_signal(|| None::<String>);
    let mut create_receipt = use_signal(|| None::<String>);
    let mut creating = use_signal(|| false);
    let mut pending_create = use_signal(|| None::<(CreateAsset, Option<AssetReceipt>)>);
    let mut f_asset = use_signal(String::new);
    let mut f_action = use_signal(|| "activate".to_owned());
    let mut f_reason = use_signal(String::new);
    let mut review_error = use_signal(|| None::<String>);
    let mut review_receipt = use_signal(|| None::<String>);
    let mut reviewing = use_signal(|| false);
    let mut pending_review = use_signal(|| None::<(String, ReviewAsset, Option<AssetReceipt>)>);
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        let mut held = gen_sig;
        let next_generation = *held.peek() + 1;
        held.set(next_generation);
        let mut held = verified_rows;
        held.set(None);
        let mut held = f_kind;
        held.set("content".to_owned());
        let mut held = f_name;
        held.set(String::new());
        let mut held = f_config;
        held.set("{}".to_owned());
        let mut held = f_preview;
        held.set("{}".to_owned());
        let mut held = create_error;
        held.set(None);
        let mut held = create_receipt;
        held.set(None);
        let mut held = creating;
        held.set(false);
        let mut held = pending_create;
        held.set(None);
        let mut held = f_action;
        held.set("activate".to_owned());
        let mut held = f_reason;
        held.set(String::new());
        let mut held = review_error;
        held.set(None);
        let mut held = review_receipt;
        held.set(None);
        let mut held = reviewing;
        held.set(false);
        let mut held = pending_review;
        held.set(None);
    }
    let list_port = port.clone();
    let first = use_resource(move || {
        let p = list_port.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let _ = stamp.read().clone();
            (fetched, p.list_assets().await)
        }
    });
    let snapshot = first.read();
    let scoped_list: Option<&Result<Vec<AssetRow>, EngagementError>> = match (*snapshot).as_ref() {
        Some((tag, result)) if *tag == scope_now => Some(result),
        _ => None,
    };
    let waiting = scoped_list.is_none() && snapshot.is_none() && verified_rows.read().is_none();
    let cleared_now = matches!(scoped_list, Some(Err(error)) if engagement_cleared(error));
    if cleared_now && verified_rows.read().is_some() {
        let mut held = verified_rows;
        held.set(None);
    }
    let error_text = match scoped_list {
        Some(Err(error)) if !cleared_now => Some(error.to_string()),
        _ => None,
    };
    let rows: Vec<AssetRow> = if cleared_now {
        Vec::new()
    } else {
        match verified_rows.read().clone() {
            Some(rows) => rows,
            None => match scoped_list {
                Some(Ok(rows)) => rows.clone(),
                _ => Vec::new(),
            },
        }
    };
    let loaded = !cleared_now
        && (verified_rows.read().is_some() || matches!(scoped_list, Some(Ok(_))));
    let retry_stamp = stamp;
    let retry = move |_: MouseEvent| {
        let mut held = retry_stamp;
        let next = *held.read() + 1;
        held.set(next);
    };
    let create_port = port.clone();
    let create_scope_at = scope_now.clone();
    let create_loaded = loaded;
    let submit_create = move |_: MouseEvent| {
        if creating.read().clone() || reviewing.read().clone() {
            return;
        }
        if !asset_create_allowed(can_write, create_loaded) {
            return;
        }
        let configuration = match parse_asset_json(&f_config.read().clone(), "Configuration") {
            Ok(value) => value,
            Err(error) => {
                let mut held = create_error;
                held.set(Some(error.to_string()));
                return;
            }
        };
        let preview = match parse_asset_json(&f_preview.read().clone(), "Preview") {
            Ok(value) => value,
            Err(error) => {
                let mut held = create_error;
                held.set(Some(error.to_string()));
                return;
            }
        };
        let built = match build_create_asset(&f_kind.read().clone(), &f_name.read().clone(), &configuration, &preview) {
            Ok(built) => built,
            Err(error) => {
                let mut held = create_error;
                held.set(Some(error.to_string()));
                return;
            }
        };
        let pending = pending_create.read().clone();
        let reload_receipt = match &pending {
            Some((_, Some(receipt))) => Some(receipt.clone()),
            _ if pending.is_some() => return,
            _ => None,
        };
        let send_input = if reload_receipt.is_none() { Some(built.clone()) } else { None };
        let mut busy = creating;
        busy.set(true);
        if let Some(input) = &send_input {
            let mut held_pending = pending_create;
            held_pending.set(Some((input.clone(), None)));
        }
        let p = create_port.clone();
        let scope_at = create_scope_at.clone();
        let generation_at = *gen_sig.peek();
        spawn(async move {
            let current_scope = scope_sig.peek().clone();
            if asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                || asset_scope_key(&p) != scope_at
            {
                return;
            }
            let mut failed = create_error;
            failed.set(None);
            let receipt = match reload_receipt {
                Some(receipt) => Some(receipt),
                None => match send_input {
                    Some(input) => match p.create_asset(&input).await {
                        Ok(receipt) => {
                            let current_scope = scope_sig.peek().clone();
                            if asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                                || asset_scope_key(&p) != scope_at
                            {
                                return;
                            }
                            let mut held_pending = pending_create;
                            held_pending.set(Some((input, Some(receipt.clone()))));
                            Some(receipt)
                        }
                        Err(error) => {
                            let current_scope = scope_sig.peek().clone();
                            if !asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                                && asset_scope_key(&p) == scope_at
                            {
                                let mut held_pending = pending_create;
                                held_pending.set(None);
                                let mut held = create_error;
                                held.set(Some(error.to_string()));
                            }
                            None
                        }
                    },
                    None => None,
                },
            };
            let Some(receipt) = receipt else {
                let current_scope = scope_sig.peek().clone();
                if !asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                    && asset_scope_key(&p) == scope_at
                {
                    let mut busy = creating;
                    busy.set(false);
                }
                return;
            };
            match p.list_assets().await {
                Ok(fresh) => {
                    let current_scope = scope_sig.peek().clone();
                    if asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                        || asset_scope_key(&p) != scope_at
                    {
                        return;
                    }
                    if persisted_created(&fresh, &receipt) {
                        let mut held_rows = verified_rows;
                        held_rows.set(Some(fresh));
                        let mut held_receipt = create_receipt;
                        held_receipt.set(Some(asset_receipt_line(&receipt)));
                        let mut held_name = f_name;
                        held_name.set(String::new());
                        let mut held_config = f_config;
                        held_config.set("{}".to_owned());
                        let mut held_preview = f_preview;
                        held_preview.set("{}".to_owned());
                        let mut held_pending = pending_create;
                        held_pending.set(None);
                    } else {
                        let mut held = create_error;
                        held.set(Some(
                            "conflict: created asset was not confirmed in the asset list; your entries were kept, reload the asset list before creating again"
                                .to_owned(),
                        ));
                    }
                }
                Err(_) => {
                    let current_scope = scope_sig.peek().clone();
                    if !asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                        && asset_scope_key(&p) == scope_at
                    {
                        let mut held = create_error;
                        held.set(Some(
                            "asset creation was recorded but the asset list could not be loaded; retry to reload the asset list without creating again, your entries were kept"
                                .to_owned(),
                        ));
                    }
                }
            }
            let current_scope = scope_sig.peek().clone();
            if asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                || asset_scope_key(&p) != scope_at
            {
                return;
            }
            let mut held_stamp = stamp;
            let next = *held_stamp.read() + 1;
            held_stamp.set(next);
            let mut busy = creating;
            busy.set(false);
        });
    };
    let action_now =
        AssetAction::from_wire(&f_action.read().clone()).unwrap_or(AssetAction::Activate);
    let decision_row: Option<AssetRow> = {
        let selected = f_asset.read().clone();
        decision_asset(&rows, &selected, selected_asset.as_deref(), action_now)
    };
    let actor_now = port.actor_id();
    let mut decision_blockers: Vec<String> = decision_row
        .as_ref()
        .filter(|row| row.status == "draft")
        .map(|row| asset_readiness(row).blockers)
        .unwrap_or_default();
    if action_now.requires_independent_review()
        && let Some(row) = &decision_row
        && let Err(error) = asset_action_ready(row, action_now, actor_now.as_deref())
    {
        let message = error.to_string();
        if message.contains("independent reviewer")
            && !decision_blockers.iter().any(|blocker| blocker == &message)
        {
            decision_blockers.push(message);
        }
    }
    let can_decide = can_write
        && loaded
        && decision_row.as_ref().map_or(false, |row| {
            asset_decision_allowed(can_write, row, action_now, actor_now.as_deref())
        });
    let decide_port = port.clone();
    let decide_scope_at = scope_now.clone();
    let decide_loaded = loaded;
    let decide_actor = actor_now.clone();
    let decide_row = decision_row.clone();
    let submit_decision = move |_: MouseEvent| {
        if creating.read().clone() || reviewing.read().clone() {
            return;
        }
        let Some(row) = decide_row.clone() else {
            return;
        };
        if !can_write || !decide_loaded {
            return;
        }
        let pending = pending_review.read().clone();
        let reload = match &pending {
            Some((held_id, held_input, Some(receipt))) if *held_id == row.id => {
                Some((held_id.clone(), held_input.clone(), receipt.clone()))
            }
            Some((_, _, None)) => return,
            _ => None,
        };
        let send = match &reload {
            Some(_) => None,
            None => {
                if let Err(error) =
                    asset_action_ready(&row, action_now, decide_actor.as_deref())
                {
                    let mut held = review_error;
                    held.set(Some(error.to_string()));
                    return;
                }
                match build_review_asset(action_now, row.version, &f_reason.read().clone()) {
                    Ok(built) => Some((row.id.clone(), built)),
                    Err(error) => {
                        let mut held = review_error;
                        held.set(Some(error.to_string()));
                        return;
                    }
                }
            }
        };
        let mut busy = reviewing;
        busy.set(true);
        if let Some((id, input)) = &send {
            let mut held_pending = pending_review;
            held_pending.set(Some((id.clone(), input.clone(), None)));
        }
        let p = decide_port.clone();
        let scope_at = decide_scope_at.clone();
        let generation_at = *gen_sig.peek();
        spawn(async move {
            let current_scope = scope_sig.peek().clone();
            if asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                || asset_scope_key(&p) != scope_at
            {
                return;
            }
            let mut failed = review_error;
            failed.set(None);
            let settled = match reload {
                Some((id, input, receipt)) => Some((id, input, receipt)),
                None => match send {
                    Some((id, input)) => match p.review_asset(&id, &input).await {
                        Ok(receipt) => {
                            let current_scope = scope_sig.peek().clone();
                            if asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                                || asset_scope_key(&p) != scope_at
                            {
                                return;
                            }
                            let mut held_pending = pending_review;
                            held_pending.set(Some((id.clone(), input.clone(), Some(receipt.clone()))));
                            Some((id, input, receipt))
                        }
                        Err(error) => {
                            let current_scope = scope_sig.peek().clone();
                            if !asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                                && asset_scope_key(&p) == scope_at
                            {
                                let mut held_pending = pending_review;
                                held_pending.set(None);
                                let mut held = review_error;
                                held.set(Some(error.to_string()));
                            }
                            None
                        }
                    },
                    None => None,
                },
            };
            let Some((_, input, receipt)) = settled else {
                let current_scope = scope_sig.peek().clone();
                if !asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                    && asset_scope_key(&p) == scope_at
                {
                    let mut busy = reviewing;
                    busy.set(false);
                }
                return;
            };
            match p.list_assets().await {
                Ok(fresh) => {
                    let current_scope = scope_sig.peek().clone();
                    if asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                        || asset_scope_key(&p) != scope_at
                    {
                        return;
                    }
                    if persisted_reviewed(&fresh, &receipt, input.action, input.expected_version) {
                        let mut held_rows = verified_rows;
                        held_rows.set(Some(fresh));
                        let mut held_receipt = review_receipt;
                        held_receipt.set(Some(asset_receipt_line(&receipt)));
                        let mut held_reason = f_reason;
                        held_reason.set(String::new());
                        let mut held_pending = pending_review;
                        held_pending.set(None);
                    } else {
                        let mut held = review_error;
                        held.set(Some(
                            "conflict: recorded asset decision was not confirmed in the asset list; your reason was kept, reload the asset list before deciding again"
                                .to_owned(),
                        ));
                    }
                }
                Err(_) => {
                    let current_scope = scope_sig.peek().clone();
                    if !asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                        && asset_scope_key(&p) == scope_at
                    {
                        let mut held = review_error;
                        held.set(Some(
                            "asset decision was recorded but the asset list could not be loaded; retry to reload the asset list without deciding again, your reason was kept"
                                .to_owned(),
                        ));
                    }
                }
            }
            let current_scope = scope_sig.peek().clone();
            if asset_completion_stale(&current_scope, &scope_at, *gen_sig.peek(), generation_at)
                || asset_scope_key(&p) != scope_at
            {
                return;
            }
            let mut held_stamp = stamp;
            let next = *held_stamp.read() + 1;
            held_stamp.set(next);
            let mut busy = reviewing;
            busy.set(false);
        });
    };
    let kind_text = f_kind.read().clone();
    let name_text = f_name.read().clone();
    let config_text = f_config.read().clone();
    let preview_text = f_preview.read().clone();
    let create_error_now = create_error.read().clone();
    let create_receipt_now = create_receipt.read().clone();
    let creating_now = creating.read().clone();
    let create_pending_now = pending_create.read().clone().is_some();
    let create_label = if creating_now {
        "Creating…"
    } else if create_pending_now {
        "Reload asset list"
    } else {
        "Create asset"
    };
    let reason_text = f_reason.read().clone();
    let review_error_now = review_error.read().clone();
    let review_receipt_now = review_receipt.read().clone();
    let reviewing_now = reviewing.read().clone();
    let review_pending_now = pending_review.read().clone().is_some();
    let review_label = if reviewing_now {
        "Recording…"
    } else if review_pending_now {
        "Reload asset list"
    } else {
        "Record decision"
    };
    let busy_now = creating_now || reviewing_now;
    rsx! {
        div { class: "marketing-root",
            style { "{CSS}" }
            section { class: "marketing-card", aria_label: "Marketing assets",
                h2 { class: "marketing-h2", "Marketing assets" }
                p { class: "marketing-muted", "Saved assets in your current workspace. Preview shows saved preview fields as text only." }
                if waiting {
                    p { class: "marketing-muted", "Loading marketing assets…" }
                }
                if cleared_now {
                    p { class: "marketing-muted", "Marketing assets are not available in this workspace." }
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
                if loaded && rows.is_empty() {
                    p { class: "marketing-muted", "No marketing assets saved yet." }
                }
                ol { class: "marketing-timeline",
                    for row in &rows {
                        li { key: "{row.id}", class: "marketing-timeline-item",
                            strong { "{row.name}" }
                            div { class: "marketing-muted", "{row.kind} · {row.status} · revision {row.version}" }
                            ul {
                                for line in asset_preview_lines(row) {
                                    li { class: "marketing-muted", "{line}" }
                                }
                            }
                            if can_write && row.status == "draft" {
                                for blocker in asset_readiness(row).blockers {
                                    p { class: "marketing-muted", "{blocker}" }
                                }
                            }
                        }
                    }
                }
            }
            if can_write && loaded && !cleared_now {
                section { class: "marketing-card", aria_label: "Create marketing asset",
                    h2 { class: "marketing-h2", "Create marketing asset" }
                    label { class: "marketing-form-label",
                        "Kind"
                        select {
                            class: "marketing-input",
                            onchange: move |event| {
                                let mut held = f_kind;
                                held.set(event.value());
                            },
                            for kind in ASSET_KINDS {
                                option {
                                    value: "{kind}",
                                    selected: kind_text.as_str() == kind,
                                    "{kind}"
                                }
                            }
                        }
                    }
                    label { class: "marketing-form-label",
                        "Name"
                        input {
                            class: "marketing-input",
                            r#type: "text",
                            value: "{name_text}",
                            maxlength: "160",
                            oninput: move |event| {
                                let mut held = f_name;
                                held.set(event.value());
                            },
                        }
                    }
                    label { class: "marketing-form-label",
                        "Configuration (JSON object)"
                        textarea {
                            class: "marketing-input",
                            value: "{config_text}",
                            maxlength: "65536",
                            oninput: move |event| {
                                let mut held = f_config;
                                held.set(event.value());
                            },
                        }
                    }
                    p { class: "marketing-muted", "Form assets must set consentRequired to true in configuration." }
                    label { class: "marketing-form-label",
                        "Preview (JSON object)"
                        textarea {
                            class: "marketing-input",
                            value: "{preview_text}",
                            maxlength: "65536",
                            oninput: move |event| {
                                let mut held = f_preview;
                                held.set(event.value());
                            },
                        }
                    }
                    if let Some(message) = create_error_now {
                        p { class: "marketing-error", role: "alert", "{message}" }
                    }
                    if let Some(message) = create_receipt_now {
                        p { class: "marketing-muted", "{message}" }
                    }
                    button {
                        class: "marketing-button",
                        r#type: "button",
                        disabled: busy_now,
                        onclick: submit_create,
                        "{create_label}"
                    }
                }
                if decision_row.is_some() || selected_asset.is_none() {
                    section { class: "marketing-card", aria_label: "Review marketing asset",
                        h2 { class: "marketing-h2", "Review marketing asset" }
                        label { class: "marketing-form-label",
                            "Asset"
                            select {
                                class: "marketing-input",
                                onchange: move |event| {
                                    let mut held = f_asset;
                                    held.set(event.value());
                                },
                                option {
                                    value: "",
                                    selected: decision_row.is_none(),
                                    "Choose an asset"
                                }
                                for row in &rows {
                                    option {
                                        value: "{row.id}",
                                        selected: decision_row.as_ref().map_or(false, |target| target.id == row.id),
                                        "{row.name} · {row.status} · revision {row.version}"
                                    }
                                }
                            }
                        }
                        label { class: "marketing-form-label",
                            "Decision"
                            select {
                                class: "marketing-input",
                                onchange: move |event| {
                                    let mut held = f_action;
                                    held.set(event.value());
                                },
                                option { value: "activate", selected: action_now == AssetAction::Activate, "Activate" }
                                option { value: "reject", selected: action_now == AssetAction::Reject, "Reject" }
                                option { value: "retire", selected: action_now == AssetAction::Retire, "Retire" }
                            }
                        }
                        for blocker in &decision_blockers {
                            p { class: "marketing-muted", "{blocker}" }
                        }
                        label { class: "marketing-form-label",
                            "Reason"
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
                        if let Some(message) = review_error_now {
                            p { class: "marketing-error", role: "alert", "{message}" }
                        }
                        if let Some(message) = review_receipt_now {
                            p { class: "marketing-muted", "{message}" }
                        }
                        button {
                            class: "marketing-button",
                            r#type: "button",
                            disabled: busy_now || (!can_decide && !review_pending_now),
                            onclick: submit_decision,
                            "{review_label}"
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record_engagement_key;

    #[test]
    fn revoked_errors_clear_the_view() {
        assert!(engagement_cleared(&EngagementError::Unauthorized));
        assert!(engagement_cleared(&EngagementError::Denied("no".into())));
        assert!(engagement_cleared(&EngagementError::NotFound));
        assert!(!engagement_cleared(&EngagementError::Unavailable("down".into())));
        assert!(!engagement_cleared(&EngagementError::Invalid("bad".into())));
        assert!(!engagement_cleared(&EngagementError::Conflict("stale".into())));
    }

    #[test]
    fn record_gate_needs_pending_loaded_candidate() {
        assert!(engagement_can_record("pending", 1));
        assert!(!engagement_can_record("pending", 0));
        assert!(!engagement_can_record("qualified", 2));
        assert!(!engagement_can_record("", 2));
        assert!(engagement_record_allowed(true, true, "pending", 1));
        assert!(!engagement_record_allowed(false, true, "pending", 1));
        assert!(!engagement_record_allowed(true, false, "pending", 1));
        assert!(!engagement_record_allowed(true, true, "qualified", 2));
    }

    #[test]
    fn recordable_version_never_regresses_after_write() {
        assert_eq!(recordable_version(3, None), 3);
        assert_eq!(recordable_version(4, Some(3)), 4);
        assert_eq!(recordable_version(3, Some(4)), 4);
        assert_eq!(recordable_version(4, Some(4)), 4);
    }

    fn built(expected_version: i64, reason: &str) -> RecordEngagement {
        RecordEngagement {
            expected_version,
            event_type: "called".to_owned(),
            channel: "phone".to_owned(),
            reason: reason.to_owned(),
        }
    }

    fn recorded(version: i64, reason: &str) -> EngagementEvent {
        EngagementEvent {
            id: format!("cand-1-{version}"),
            candidate_id: "cand-1".to_owned(),
            version,
            event_type: "called".to_owned(),
            channel: "phone".to_owned(),
            evidence: reason.to_owned(),
            actor_id: "actor-1".to_owned(),
            created_at: version,
        }
    }

    #[test]
    fn unchanged_retry_after_acknowledged_write_is_not_resent_at_new_version() {
        let pending = built(3, "left a message");
        let fresh = built(4, "left a message");
        let rows = vec![recorded(4, "left a message")];
        match retry_action(&Some(pending), &fresh, 4, &rows) {
            RetryAction::AlreadyRecorded => {}
            RetryAction::Send(sent) => {
                panic!("unchanged retry must not send at version 4, sent {sent:?}")
            }
            RetryAction::HeldConflict => panic!("proven retry must not conflict"),
        }
    }

    #[test]
    fn unchanged_retry_before_refetch_preserves_original_command_key() {
        let pending = built(3, "left a message");
        let fresh = built(3, "left a message");
        match retry_action(&Some(pending.clone()), &fresh, 3, &[]) {
            RetryAction::Send(sent) => {
                assert_eq!(sent, pending);
                assert_eq!(
                    record_engagement_key("cand-1", &sent),
                    record_engagement_key("cand-1", &pending)
                );
            }
            RetryAction::AlreadyRecorded => panic!("retry at version 3 must send the held input"),
            RetryAction::HeldConflict => panic!("retry at version 3 must not conflict"),
        }
    }

    #[test]
    fn edited_retry_at_new_version_sends_the_fresh_input() {
        let pending = built(3, "left a message");
        let fresh = built(4, "spoke to the lead");
        match retry_action(&Some(pending), &fresh.clone(), 4, &[]) {
            RetryAction::Send(sent) => assert_eq!(sent, fresh),
            RetryAction::AlreadyRecorded => panic!("edited retry must send the fresh input"),
            RetryAction::HeldConflict => panic!("edited retry must not conflict"),
        }
    }

    #[test]
    fn first_submit_without_pending_sends_the_fresh_input() {
        let fresh = built(2, "left a message");
        match retry_action(&None, &fresh.clone(), 2, &[]) {
            RetryAction::Send(sent) => assert_eq!(sent, fresh),
            RetryAction::AlreadyRecorded => panic!("first submit must send the fresh input"),
            RetryAction::HeldConflict => panic!("first submit must not conflict"),
        }
    }

    #[test]
    fn unchanged_retry_after_conflicting_writer_retains_intent_without_sending() {
        let pending = built(3, "left a message");
        let fresh = built(4, "left a message");
        let rows = vec![recorded(4, "spoke to the lead")];
        match retry_action(&Some(pending), &fresh, 4, &rows) {
            RetryAction::HeldConflict => {}
            RetryAction::Send(sent) => {
                panic!("conflicting retry must not send, sent {sent:?}")
            }
            RetryAction::AlreadyRecorded => {
                panic!("conflicting writer content must not prove the held write")
            }
        }
    }

    #[test]
    fn version_advance_without_held_event_at_next_version_retains_intent() {
        let pending = built(3, "left a message");
        let fresh = built(5, "left a message");
        let rows = vec![recorded(5, "left a message"), recorded(4, "spoke to the lead")];
        match retry_action(&Some(pending), &fresh, 5, &rows) {
            RetryAction::HeldConflict => {}
            RetryAction::Send(sent) => panic!("unproven retry must not send, sent {sent:?}"),
            RetryAction::AlreadyRecorded => panic!("unproven retry must not clear as recorded"),
        }
    }

    #[test]
    fn held_event_at_next_version_proves_write_before_later_writer() {
        let pending = built(3, "left a message");
        let fresh = built(5, "left a message");
        let rows = vec![recorded(5, "spoke to the lead"), recorded(4, "left a message")];
        match retry_action(&Some(pending), &fresh, 5, &rows) {
            RetryAction::AlreadyRecorded => {}
            RetryAction::Send(sent) => panic!("proven retry must not send, sent {sent:?}"),
            RetryAction::HeldConflict => panic!("proven retry must not conflict"),
        }
    }

    fn page(candidate_version: i64, items: Vec<EngagementEvent>) -> TimelinePage {
        TimelinePage {
            candidate_id: "cand-1".to_owned(),
            candidate_status: "pending".to_owned(),
            candidate_version,
            items,
            next_cursor_version: None,
            roi: None,
        }
    }

    fn receipt(id: &str, version: i64) -> EngagementReceipt {
        EngagementReceipt {
            id: id.to_owned(),
            version,
        }
    }

    #[test]
    fn persisted_readback_matching_receipt_and_content_proves_write() {
        let sent = built(3, "left a message");
        let readback = page(4, vec![recorded(4, "left a message")]);
        assert!(persisted_engagement(
            "cand-1",
            &sent,
            &receipt("cand-1", 4),
            &readback
        ));
    }

    #[test]
    fn persisted_readback_rejects_stale_later_and_conflicting_pages() {
        let sent = built(3, "left a message");
        let committed = receipt("cand-1", 4);
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &committed,
            &page(3, vec![recorded(3, "left a message")])
        ));
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &committed,
            &page(
                5,
                vec![
                    recorded(5, "spoke to the lead"),
                    recorded(4, "left a message")
                ]
            )
        ));
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &committed,
            &page(4, vec![recorded(4, "spoke to the lead")])
        ));
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &committed,
            &page(4, vec![])
        ));
    }

    #[test]
    fn campaign_cost_gate_needs_write_record_loaded_campaign() {
        assert!(campaign_cost_allowed(true, true, true, "camp-1"));
        assert!(!campaign_cost_allowed(false, true, true, "camp-1"));
        assert!(!campaign_cost_allowed(true, false, true, "camp-1"));
        assert!(!campaign_cost_allowed(true, true, false, "camp-1"));
        assert!(!campaign_cost_allowed(true, true, true, ""));
        assert!(!campaign_cost_allowed(true, true, true, "   "));
        assert!(!campaign_cost_allowed(true, true, true, " camp-1"));
        assert!(!campaign_cost_allowed(true, true, true, "camp-1 "));
        assert!(!campaign_cost_allowed(true, true, true, "camp\n1"));
        assert!(!campaign_cost_allowed(
            true,
            true,
            true,
            &"c".repeat(201)
        ));
    }

    #[test]
    fn campaign_cost_receipt_line_names_persisted_link() {
        let receipt = CampaignCostReceipt {
            id: "campaign-cost-key-12345".to_owned(),
            version: 1,
        };
        assert_eq!(
            cost_receipt_line(&receipt),
            "Linked campaign cost campaign-cost-key-12345 · revision 1"
        );
    }

    struct StubCostPort {
        stamp: Mutex<String>,
    }

    impl MarketingCampaignCostPort for StubCostPort {
        fn scope_stamp(&self) -> String {
            self.stamp.lock().expect("stamp lock").clone()
        }

        fn link_campaign_cost<'a>(
            &'a self,
            _input: &'a LinkCampaignCost,
        ) -> crate::port::Fut<'a, CampaignCostReceipt> {
            Box::pin(async { Err(EngagementError::Unavailable("stub".into())) })
        }
    }

    #[test]
    fn cost_scope_key_changes_on_stamp_drift_for_same_port() {
        let stub = Arc::new(StubCostPort {
            stamp: Mutex::new("tok-a".to_owned()),
        });
        let port: Arc<dyn MarketingCampaignCostPort> = stub.clone();
        let at = cost_scope_key(&port);
        assert_eq!(cost_scope_key(&port), at);
        stub.stamp.lock().expect("stamp lock").push_str("-b");
        assert_ne!(cost_scope_key(&port), at);
        let other: Arc<dyn MarketingCampaignCostPort> = Arc::new(StubCostPort {
            stamp: Mutex::new("tok-a".to_owned()),
        });
        assert_ne!(cost_scope_key(&other), at);
    }

    fn cost_page(linked: Option<i64>) -> TimelinePage {
        TimelinePage {
            candidate_id: "cand-1".to_owned(),
            candidate_status: "pending".to_owned(),
            candidate_version: 4,
            items: Vec::new(),
            next_cursor_version: None,
            roi: linked.map(|amount| crate::port::EngagementRoi {
                finance_posted_revenue_minor: None,
                linked_cost_minor: Some(amount),
                currency: "THB".to_owned(),
            }),
        }
    }

    #[test]
    fn persisted_campaign_cost_needs_changed_linked_roi() {
        let receipt = CampaignCostReceipt {
            id: "campaign-cost-key-12345".to_owned(),
            version: 1,
        };
        assert!(persisted_campaign_cost(
            "cand-1",
            &receipt,
            &cost_page(Some(5000)),
            None
        ));
        assert!(persisted_campaign_cost(
            "cand-1",
            &receipt,
            &cost_page(Some(9000)),
            Some(5000)
        ));
        assert!(!persisted_campaign_cost(
            "cand-1",
            &receipt,
            &cost_page(Some(5000)),
            Some(5000)
        ));
        assert!(!persisted_campaign_cost(
            "cand-1",
            &receipt,
            &cost_page(None),
            None
        ));
        assert!(!persisted_campaign_cost(
            "cand-1",
            &receipt,
            &cost_page(Some(5000)),
            Some(9000)
        ));
        assert!(!persisted_campaign_cost(
            "cand-1",
            &receipt,
            &cost_page(Some(0)),
            None
        ));
    }

    #[test]
    fn persisted_campaign_cost_rejects_wrong_candidate_and_receipt() {
        let receipt = CampaignCostReceipt {
            id: "campaign-cost-key-12345".to_owned(),
            version: 1,
        };
        assert!(!persisted_campaign_cost(
            "cand-2",
            &receipt,
            &cost_page(Some(5000)),
            None
        ));
        assert!(!persisted_campaign_cost(
            "cand-1",
            &CampaignCostReceipt {
                id: "campaign-cost-key-12345".to_owned(),
                version: 2,
            },
            &cost_page(Some(5000)),
            None
        ));
        assert!(!persisted_campaign_cost(
            "cand-1",
            &CampaignCostReceipt {
                id: String::new(),
                version: 1,
            },
            &cost_page(Some(5000)),
            None
        ));
        assert!(!persisted_campaign_cost(
            "cand-1",
            &CampaignCostReceipt {
                id: "cost-12345".to_owned(),
                version: 1,
            },
            &cost_page(Some(5000)),
            None
        ));
        assert!(!persisted_campaign_cost(
            "cand-1",
            &CampaignCostReceipt {
                id: "campaign-cost-".to_owned(),
                version: 1,
            },
            &cost_page(Some(5000)),
            None
        ));
        assert!(!persisted_campaign_cost(
            "cand-1",
            &CampaignCostReceipt {
                id: "campaign-cost-key-1".to_owned(),
                version: 1,
            },
            &cost_page(Some(5000)),
            None
        ));
        assert!(!persisted_campaign_cost(
            "cand-1",
            &CampaignCostReceipt {
                id: "campaign-cost-key 12345".to_owned(),
                version: 1,
            },
            &cost_page(Some(5000)),
            None
        ));
    }

    fn link(journal_line_id: &str) -> LinkCampaignCost {
        build_link_campaign_cost("camp-1", journal_line_id, "Spring spend evidence")
            .expect("valid link")
    }

    fn cost_pending(linked_before: Option<i64>) -> (LinkCampaignCost, CampaignCostReceipt, Option<i64>) {
        (
            link("journal-1"),
            CampaignCostReceipt {
                id: "campaign-cost-key-12345".to_owned(),
                version: 1,
            },
            linked_before,
        )
    }

    #[test]
    fn cost_retry_without_pending_sends_the_link() {
        let fresh = link("journal-1");
        match cost_retry_action(&None, &fresh, "cand-1", None) {
            CostRetryAction::Send(sent) => assert_eq!(sent, fresh),
            CostRetryAction::ReloadOnly => panic!("first link must send"),
            CostRetryAction::AlreadyRecorded => panic!("first link must send"),
        }
    }

    #[test]
    fn cost_retry_after_committed_link_reloads_only_until_readback_proves_it() {
        let pending = cost_pending(None);
        let fresh = link("journal-1");
        match cost_retry_action(&Some(pending.clone()), &fresh, "cand-1", None) {
            CostRetryAction::ReloadOnly => {}
            CostRetryAction::Send(sent) => {
                panic!("committed link must not be sent again, sent {sent:?}")
            }
            CostRetryAction::AlreadyRecorded => panic!("missing readback must reload"),
        }
        match cost_retry_action(&Some(pending.clone()), &fresh, "cand-1", Some(&cost_page(None))) {
            CostRetryAction::ReloadOnly => {}
            CostRetryAction::Send(sent) => panic!("unproven link must not be sent again, sent {sent:?}"),
            CostRetryAction::AlreadyRecorded => panic!("unlinked readback must reload"),
        }
        let unchanged = cost_pending(Some(5000));
        match cost_retry_action(
            &Some(unchanged),
            &fresh,
            "cand-1",
            Some(&cost_page(Some(5000))),
        ) {
            CostRetryAction::ReloadOnly => {}
            CostRetryAction::Send(sent) => panic!("unchanged amount must not resend, sent {sent:?}"),
            CostRetryAction::AlreadyRecorded => panic!("unchanged amount must reload"),
        }
    }

    #[test]
    fn cost_retry_after_committed_link_and_proving_readback_is_recorded() {
        let pending = cost_pending(None);
        let fresh = link("journal-1");
        match cost_retry_action(
            &Some(pending),
            &fresh,
            "cand-1",
            Some(&cost_page(Some(5000))),
        ) {
            CostRetryAction::AlreadyRecorded => {}
            CostRetryAction::Send(sent) => panic!("proven link must not resend, sent {sent:?}"),
            CostRetryAction::ReloadOnly => panic!("proven link must not reload"),
        }
    }

    #[test]
    fn cost_retry_with_edited_entries_sends_the_fresh_link() {
        let pending = cost_pending(None);
        let fresh = link("journal-2");
        match cost_retry_action(&Some(pending), &fresh, "cand-1", None) {
            CostRetryAction::Send(sent) => assert_eq!(sent, fresh),
            CostRetryAction::ReloadOnly => panic!("edited link must send"),
            CostRetryAction::AlreadyRecorded => panic!("edited link must send"),
        }
    }

    #[test]
    fn persisted_readback_rejects_wrong_receipt_identity() {
        let sent = built(3, "left a message");
        let readback = page(4, vec![recorded(4, "left a message")]);
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &receipt("cand-2", 4),
            &readback
        ));
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &receipt("cand-1", 5),
            &readback
        ));
        assert!(!persisted_engagement(
            "cand-1",
            &sent,
            &receipt("cand-1", 3),
            &readback
        ));
    }

    fn asset_row(status: &str, version: i64) -> AssetRow {
        AssetRow {
            id: "asset-1".to_owned(),
            kind: "content".to_owned(),
            name: "Spring page".to_owned(),
            status: status.to_owned(),
            version,
            configuration_valid: true,
            consent_required: true,
            references_valid: true,
            files_readiness_required: false,
            preview_json: "{\"title\":\"Spring\"}".to_owned(),
            created_by: Some("creator-1".to_owned()),
        }
    }

    fn asset_receipt(status: &str, version: i64) -> AssetReceipt {
        AssetReceipt {
            id: "asset-1".to_owned(),
            status: status.to_owned(),
            version,
            name: None,
        }
    }

    #[test]
    fn asset_gates_need_write_loaded_and_ready_status() {
        assert!(asset_create_allowed(true, true));
        assert!(!asset_create_allowed(false, true));
        assert!(!asset_create_allowed(true, false));
        assert!(asset_decision_allowed(true, &asset_row("draft", 1), AssetAction::Activate, Some("reviewer-1")));
        assert!(asset_decision_allowed(true, &asset_row("draft", 1), AssetAction::Reject, Some("reviewer-1")));
        assert!(asset_decision_allowed(true, &asset_row("active", 2), AssetAction::Retire, Some("creator-1")));
        assert!(asset_decision_allowed(true, &asset_row("active", 2), AssetAction::Retire, None));
        assert!(!asset_decision_allowed(false, &asset_row("draft", 1), AssetAction::Activate, Some("reviewer-1")));
        assert!(!asset_decision_allowed(true, &asset_row("draft", 1), AssetAction::Activate, Some("creator-1")));
        assert!(!asset_decision_allowed(true, &asset_row("draft", 1), AssetAction::Reject, Some("creator-1")));
        assert!(!asset_decision_allowed(true, &asset_row("draft", 1), AssetAction::Activate, None));
        let unknown_creator = AssetRow { created_by: None, ..asset_row("draft", 1) };
        assert!(!asset_decision_allowed(true, &unknown_creator, AssetAction::Activate, Some("reviewer-1")));
        assert!(!asset_decision_allowed(true, &asset_row("active", 2), AssetAction::Activate, Some("reviewer-1")));
        assert!(!asset_decision_allowed(true, &asset_row("draft", 1), AssetAction::Retire, Some("reviewer-1")));
        assert!(!asset_decision_allowed(true, &asset_row("retired", 3), AssetAction::Retire, Some("reviewer-1")));
    }

    #[test]
    fn persisted_asset_readback_needs_matching_receipt_and_row() {
        let created = asset_receipt("draft", 1);
        assert!(persisted_created(&[asset_row("draft", 1)], &created));
        assert!(!persisted_created(&[asset_row("draft", 2)], &created));
        assert!(!persisted_created(&[], &created));
        assert!(!persisted_created(&[asset_row("draft", 1)], &asset_receipt("active", 1)));
        let reviewed = asset_receipt("active", 2);
        assert!(persisted_reviewed(&[asset_row("active", 2)], &reviewed, AssetAction::Activate, 1));
        assert!(!persisted_reviewed(&[asset_row("draft", 1)], &reviewed, AssetAction::Activate, 1));
        assert!(!persisted_reviewed(&[asset_row("active", 2)], &reviewed, AssetAction::Reject, 1));
        assert!(!persisted_reviewed(&[asset_row("active", 2)], &reviewed, AssetAction::Activate, 2));
        assert!(!persisted_reviewed(&[], &reviewed, AssetAction::Activate, 1));
    }

    #[test]
    fn asset_completion_is_stale_on_scope_or_generation_change() {
        assert!(!asset_completion_stale("scope-a", "scope-a", 3, 3));
        assert!(asset_completion_stale("scope-b", "scope-a", 3, 3));
        assert!(asset_completion_stale("scope-a", "scope-a", 4, 3));
        assert!(asset_completion_stale("scope-b", "scope-a", 4, 3));
    }

    #[test]
    fn asset_json_input_must_be_an_object() {
        assert!(parse_asset_json("{}", "Preview").is_ok());
        assert!(parse_asset_json("{\"a\":1}", "Preview").is_ok());
        assert!(parse_asset_json("[]", "Preview").is_err());
        assert!(parse_asset_json("not json", "Preview").is_err());
        assert!(parse_asset_json("", "Preview").is_err());
    }

    #[test]
    fn decision_selection_needs_explicit_matching_asset_kind_and_status() {
        let rows = vec![
            AssetRow { id: "form-1".to_owned(), kind: "form".to_owned(), ..asset_row("draft", 1) },
            asset_row("draft", 1),
            AssetRow { id: "asset-2".to_owned(), ..asset_row("active", 2) },
            AssetRow { id: "domain-1".to_owned(), kind: "domain".to_owned(), ..asset_row("active", 2) },
            AssetRow { id: "provider-1".to_owned(), kind: "provider".to_owned(), ..asset_row("draft", 1) },
            AssetRow { id: "unknown-1".to_owned(), kind: "unknown".to_owned(), ..asset_row("draft", 1) },
        ];
        assert_eq!(
            decision_asset(&rows, "form-1", Some("asset-1"), AssetAction::Activate).map(|row| row.id),
            Some("asset-1".to_owned())
        );
        assert_eq!(
            decision_asset(&rows, "asset-1", Some("form-1"), AssetAction::Activate).map(|row| row.id),
            Some("form-1".to_owned())
        );
        assert_eq!(
            decision_asset(&rows, "asset-1", Some("provider-1"), AssetAction::Activate).map(|row| row.id),
            Some("provider-1".to_owned())
        );
        assert_eq!(
            decision_asset(&rows, "asset-1", Some("domain-1"), AssetAction::Retire).map(|row| row.id),
            Some("domain-1".to_owned())
        );
        assert!(decision_asset(&rows, "asset-1", Some("domain-1"), AssetAction::Activate).is_none());
        assert!(decision_asset(&rows, "asset-1", Some("form-1"), AssetAction::Retire).is_none());
        assert!(decision_asset(&rows, "asset-1", Some("unknown-1"), AssetAction::Activate).is_none());
        assert!(decision_asset(&rows, "unknown-1", None, AssetAction::Activate).is_none());
        assert!(decision_asset(&rows, "asset-1", Some("missing-1"), AssetAction::Activate).is_none());
        assert!(decision_asset(&rows, "asset-1", Some(""), AssetAction::Activate).is_none());
        assert!(decision_asset(&rows, "asset-1", Some(" asset-1"), AssetAction::Activate).is_none());
        assert!(decision_asset(&rows, "asset-1", Some("asset-1"), AssetAction::Retire).is_none());
        assert_eq!(
            decision_asset(&rows, "asset-1", Some("asset-2"), AssetAction::Retire).map(|row| row.id),
            Some("asset-2".to_owned())
        );
        assert!(decision_asset(&rows, "asset-2", Some("asset-2"), AssetAction::Activate).is_none());
        assert_eq!(
            decision_asset(&rows, "form-1", None, AssetAction::Activate).map(|row| row.id),
            Some("form-1".to_owned())
        );
        assert_eq!(
            decision_asset(&rows, "asset-2", None, AssetAction::Retire).map(|row| row.id),
            Some("asset-2".to_owned())
        );
        assert!(decision_asset(&rows, "asset-2", None, AssetAction::Activate).is_none());
        assert!(decision_asset(&rows, "asset-1", None, AssetAction::Retire).is_none());
        assert!(decision_asset(&rows, "", None, AssetAction::Activate).is_none());
        assert!(decision_asset(&rows, " asset-1", None, AssetAction::Activate).is_none());
        assert!(decision_asset(&rows, "missing-1", None, AssetAction::Activate).is_none());
        assert!(decision_asset(&[], "", None, AssetAction::Activate).is_none());
        assert!(decision_asset(&[], "", Some("asset-1"), AssetAction::Activate).is_none());
    }
}
