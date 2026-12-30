use std::sync::Arc;

use dioxus::prelude::*;

use erpx_client::{DATE_INPUT_PLACEHOLDER, DATE_INPUT_TYPE};

use crate::port::{
    Activity, ActivityChange, ActivityChangeContext, ActivityContext, ActivityCreate,
    ActivityReassign, ActivityReassignContext,
    ActivityPage, ActivityRecipient, AttachmentAccountPolicy, AttachmentAccountQuery,
    AttachmentOpportunityPolicy, AttachmentOpportunityQuery, CalendarLeadFact,
    CalendarLeadFactsQuery, CaptureCampaign,
    CaptureBranch, CaptureContext, CaseEvent, CrmError, CrmPort,
    GuestHistory, GuestStay, Identities, IdentityAccount, IdentityAccountCreate,
    IdentityContact,
    IdentityContactCreate, IdentityGuestLink, IdentityGuestSharing, IdentityLinkFinance,
    IdentityLinkGuest, Lead, LeadCreate, LeadGuestCandidate, LeadGuestContext, LeadPage,
    CandidateEngagement, CandidateHandoff, LeadQualify, LeadQualifyReceipt, LeadReassign,
    MarketingCandidateReceipt, candidate_handoff_readback_matches,
    candidate_handoff_receipt_matches,
    LeadStateChange, LinkedQuote, LinkedSales, MarketingAssetCreate, MarketingAssetReceipt,
    MarketingCandidateDetail, MarketingReportView, MarketingTouch, ProviderReadiness,
    ProviderReadinessView,
    OpenOpportunitiesQuery, OpenOpportunity, OpportunityCount, OpportunityCountsQuery,
    Opportunity, OpportunityChange, OpportunityReceipt, PurchaseContext, PurchaseControls,
    QualifyCustomer,
    ReferencePurchases, ReportAccess, ReportBreak, ReportFilters,
    ReportMetric, ReportOutcome, ReportValue, ReportView, WorkEntry,
    activity_change_key, activity_change_receipt_matches, activity_key, activity_reassign_key,
    activity_reassign_receipt_matches, activity_create_receipt_matches, command_key,
    guest_sharing_key, identity_account_key, identity_contact_key, identity_link_finance_key,
    identity_link_guest_key, identity_link_guest_receipt_matches,
    lead_create_key, lead_create_receipt_matches, lead_state_key, opportunity_receipt_matches,
    qualify_key, qualify_readback_matches, qualify_receipt_matches, reassign_key,
    valid_activity_date, valid_case_event_id, valid_expected_value, valid_guest_contact_id,
    valid_lead_stage_filter, LEAD_SEARCH_LIMIT,
};

#[cfg(feature = "blitz")]
const CSS: &str = concat!(
    include_str!("crm.css"),
    ".crm-root a:focus,.crm-root button:focus,.crm-root input:focus,.crm-root select:focus,.crm-root textarea:focus,.crm-root summary:focus{outline:2px solid var(--ui-brand,#2f69f5);outline-offset:2px}.crm-root .crm-scrim:focus{outline-offset:-2px}"
);
#[cfg(not(feature = "blitz"))]
const CSS: &str = include_str!("crm.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";
const NONCE_BLOCKED_ACTIVITY: &str =
    "A secure reference could not be created, so no activity was created. Try again.";
const NONCE_BLOCKED_OPPORTUNITY: &str =
    "A secure reference could not be created, so no change was recorded. Try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a CrmError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, CrmError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn lead_record_ready(value: Option<&Result<Option<Lead>, CrmError>>) -> bool {
    matches!(value, Some(Ok(Some(_))))
}

pub fn home_overview_error(value: Option<&Result<LeadPage, CrmError>>) -> Option<CrmError> {
    match value {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    }
}

pub fn activity_record_current<'a>(
    value: Option<&'a (String, Result<Option<Activity>, CrmError>)>,
    picked: Option<&str>,
    stamp_now: &str,
) -> Option<&'a Result<Option<Activity>, CrmError>> {
    let key = source_fingerprint(&[stamp_now.to_owned(), picked.unwrap_or_default().to_owned()]);
    match tenant_record_current(value, &key) {
        Some(Ok(Some(activity))) if picked.is_none() || activity.id != picked.unwrap() => None,
        found => found,
    }
}

pub fn pick_for_stamp(picked: &Option<String>, held_stamp: &str, stamp_now: &str) -> Option<String> {
    if held_stamp == stamp_now {
        picked.clone()
    } else {
        None
    }
}

pub fn tenant_key(
    holding_slug: &str,
    company_id: Option<&str>,
    assignment_id: Option<&str>,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> String {
    source_fingerprint(&[
        holding_slug.trim().to_owned(),
        company_id.unwrap_or_default().trim().to_owned(),
        assignment_id.unwrap_or_default().trim().to_owned(),
        branch_id.unwrap_or_default().trim().to_owned(),
        department_id.unwrap_or_default().trim().to_owned(),
    ])
}

pub fn tenant_record_current<'a, T>(
    value: Option<&'a (String, T)>,
    current: &str,
) -> Option<&'a T> {
    match value {
        Some((key, result)) if key == current => Some(result),
        _ => None,
    }
}

fn report_filters_key(filters: &ReportFilters) -> String {
    source_fingerprint(&[
        filters.from.as_deref().unwrap_or_default().to_owned(),
        filters.to.as_deref().unwrap_or_default().to_owned(),
        filters.branch_id.as_deref().unwrap_or_default().to_owned(),
        filters.property_id.as_deref().unwrap_or_default().to_owned(),
        filters.campaign_id.as_deref().unwrap_or_default().to_owned(),
        filters.owner_id.as_deref().unwrap_or_default().to_owned(),
    ])
}

fn calendar_query_key(query: &CalendarLeadFactsQuery) -> String {
    source_fingerprint(&[
        query.company_id.clone(),
        query.branch_id.as_deref().unwrap_or_default().to_owned(),
        query.department_id.as_deref().unwrap_or_default().to_owned(),
        query.scope_ids.join("\u{1f}"),
        query.from.clone(),
        query.to.clone(),
        query.mode.clone(),
        query.user_id.clone(),
        query.person_id.as_deref().unwrap_or_default().to_owned(),
        query.search.clone(),
        query.limit.to_string(),
    ])
}

fn opportunity_counts_key(query: &OpportunityCountsQuery) -> String {
    source_fingerprint(&[
        query.company_id.clone(),
        query.branch_id.as_deref().unwrap_or_default().to_owned(),
        query.department_id.as_deref().unwrap_or_default().to_owned(),
        query.customer_ids.join("\u{1f}"),
    ])
}

fn open_opportunities_key(query: &OpenOpportunitiesQuery) -> String {
    source_fingerprint(&[
        query.company_id.clone(),
        query.branch_id.as_deref().unwrap_or_default().to_owned(),
        query.department_id.as_deref().unwrap_or_default().to_owned(),
        query.customer_id.clone(),
    ])
}

fn attachment_account_key(query: &AttachmentAccountQuery) -> String {
    source_fingerprint(&[
        query.target_id.clone(),
        query.company_id.clone(),
        query.branch_id.as_deref().unwrap_or_default().to_owned(),
        query.user_id.clone(),
        query.department_id.as_deref().unwrap_or_default().to_owned(),
    ])
}

fn attachment_opportunity_key(query: &AttachmentOpportunityQuery) -> String {
    source_fingerprint(&[
        query.target_id.clone(),
        query.company_id.clone(),
        query.branch_id.as_deref().unwrap_or_default().to_owned(),
        query.department_id.as_deref().unwrap_or_default().to_owned(),
    ])
}

pub fn build_home_tab(value: &str) -> Result<String, String> {
    let value = value.trim();
    if matches!(
        value,
        "overview"
            | "leads"
            | "opportunities"
            | "work"
            | "activity-work"
            | "identities"
            | "reports"
            | "marketing"
            | "projection"
            | "calendar"
            | "attachments"
    ) {
        Ok(value.to_owned())
    } else {
        Err(
            "Choose Overview, Leads, Opportunities, Work, Activity work, Identities, Reports, Marketing, Projection, Calendar or File access for CRM home."
                .to_owned(),
        )
    }
}

pub fn home_tab_label(tab: &str) -> String {
    match tab {
        "overview" => "Overview".to_owned(),
        "leads" => "Leads".to_owned(),
        "opportunities" => "Opportunities".to_owned(),
        "work" => "Work".to_owned(),
        "activity-work" => "Activity work".to_owned(),
        "identities" => "Identities".to_owned(),
        "reports" => "Reports".to_owned(),
        "marketing" => "Marketing".to_owned(),
        "projection" => "Projection".to_owned(),
        "calendar" => "Calendar".to_owned(),
        "attachments" => "File access".to_owned(),
        other => other.to_owned(),
    }
}

pub fn money(minor: i64, currency: &str) -> String {
    money_wide(i128::from(minor), currency)
}

fn money_wide(minor: i128, currency: &str) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    let whole = grouped(abs / 100);
    let text = format!("{sign}{whole}.{:02}", abs % 100);
    if currency.trim().is_empty() {
        text
    } else {
        format!("{text} {currency}")
    }
}

fn grouped(value: u128) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn error_line(error: &CrmError) -> String {
    match error {
        CrmError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        CrmError::NotFound => "That record was not found.".to_owned(),
        CrmError::Unavailable(message) => message.clone(),
        CrmError::Invalid(message) => message.clone(),
        CrmError::Denied(message) => message.clone(),
        CrmError::Conflict(message) => message.clone(),
    }
}

pub fn retryable(error: &CrmError) -> bool {
    matches!(
        error,
        CrmError::Unauthorized | CrmError::Unavailable(_) | CrmError::Conflict(_)
    )
}

pub fn definitive_error(error: Option<&CrmError>) -> bool {
    matches!(
        error,
        Some(CrmError::Denied(_)) | Some(CrmError::Conflict(_))
    )
}

pub fn restore_intent(error: Option<&CrmError>) -> bool {
    !definitive_error(error)
}

pub fn intent_bound(stored_for: Option<&str>, target: &str) -> bool {
    stored_for == Some(target)
}

pub fn held_locked(submitting: bool, error: Option<&CrmError>) -> bool {
    submitting || matches!(error, Some(CrmError::Unavailable(_)))
}

pub const PURCHASE_BLOCKED_TEXT: &str =
    "This action is unavailable under current access. Your draft is retained.";
pub const SOURCE_CHANGED_TEXT: &str = "The source revision changed. Keep this draft for reference and reopen with the current record before submitting.";

pub fn draft_stale(captured: Option<&str>, current: &str) -> bool {
    captured.is_some_and(|held| held != current)
}

pub fn draft_block(stale: bool, allowed: bool) -> Option<String> {
    if stale {
        Some(SOURCE_CHANGED_TEXT.to_owned())
    } else if !allowed {
        Some(PURCHASE_BLOCKED_TEXT.to_owned())
    } else {
        None
    }
}

pub fn source_fingerprint(parts: &[String]) -> String {
    parts.join("\u{1f}")
}

pub fn draft_dirty(current: &str, saved: &str) -> bool {
    current != saved
}

fn purchase_note(denied: bool) -> Option<String> {
    if denied {
        Some(PURCHASE_BLOCKED_TEXT.to_owned())
    } else {
        None
    }
}

pub fn capture_purchase_block(
    ctx: Option<&PurchaseContext>,
    has_campaign: bool,
) -> Option<String> {
    let denied = ctx.is_some_and(|purchase| {
        !purchase.new_work_allowed()
            || (has_campaign && !purchase.marketing_new_work_allowed())
    });
    purchase_note(denied)
}

pub fn lead_purchase_block(ctx: Option<&PurchaseContext>, action: &str) -> Option<String> {
    let denied = match action {
        "qualify" | "reopen" => ctx.is_some_and(|purchase| !purchase.new_work_allowed()),
        "disqualify" | "reassign" => ctx.is_some_and(|purchase| !purchase.settle_allowed()),
        _ => return Some(PURCHASE_BLOCKED_TEXT.to_owned()),
    };
    purchase_note(denied)
}

pub fn opportunity_purchase_block(
    ctx: Option<&PurchaseContext>,
    action: &str,
) -> Option<String> {
    let denied = match action {
        "link-quote" | "negotiate" | "win" | "lose" => {
            ctx.is_some_and(|purchase| !purchase.settle_allowed())
        }
        "win-pms" => ctx.is_some_and(|purchase| {
            !purchase.settle_allowed() || !purchase.hotel_settle_allowed()
        }),
        "reopen" => ctx.is_some_and(|purchase| !purchase.new_work_allowed()),
        _ => return Some(PURCHASE_BLOCKED_TEXT.to_owned()),
    };
    purchase_note(denied)
}

pub fn activity_purchase_block(ctx: Option<&PurchaseContext>, action: &str) -> Option<String> {
    let denied = match action {
        "create" => ctx.is_some_and(|purchase| !purchase.new_work_allowed()),
        "complete" | "cancel" | "reassign" => {
            ctx.is_some_and(|purchase| !purchase.settle_allowed())
        }
        _ => return Some(PURCHASE_BLOCKED_TEXT.to_owned()),
    };
    purchase_note(denied)
}

pub fn identity_purchase_block(ctx: Option<&PurchaseContext>, action: &str) -> Option<String> {
    let denied = match action {
        "create-account" | "create-contact" => {
            ctx.is_some_and(|purchase| !purchase.new_work_allowed())
        }
        "link-finance" => ctx.is_some_and(|purchase| !purchase.settle_allowed()),
        "link-guest" => ctx.is_some_and(|purchase| {
            !purchase.new_work_allowed() || !purchase.hotel_new_work_allowed()
        }),
        _ => return Some(PURCHASE_BLOCKED_TEXT.to_owned()),
    };
    purchase_note(denied)
}

pub fn guest_sharing_purchase_block(ctx: Option<&PurchaseContext>, granted: bool) -> Option<String> {
    let denied = if granted {
        ctx.is_some_and(|purchase| {
            !purchase.new_work_allowed() || !purchase.hotel_new_work_allowed()
        })
    } else {
        ctx.is_some_and(|purchase| {
            !purchase.settle_allowed() || !purchase.hotel_settle_allowed()
        })
    };
    purchase_note(denied)
}

pub fn denied_purchase_context() -> PurchaseContext {
    let denied = || PurchaseControls {
        new_work: false,
        settle_existing: false,
        history: false,
        revision: String::new(),
    };
    PurchaseContext {
        controls: Some(denied()),
        references: Some(ReferencePurchases {
            marketing: denied(),
            hotel: denied(),
        }),
    }
}

pub fn guest_link_purchase_block(ctx: Option<&PurchaseContext>) -> Option<String> {
    let denied = ctx.is_some_and(|purchase| {
        !purchase.new_work_allowed() || !purchase.hotel_new_work_allowed()
    });
    purchase_note(denied)
}

pub fn opportunity_source(opp: &Opportunity) -> String {
    let mut parts = vec![
        opp.lead_id.clone(),
        opp.opportunity_id.clone().unwrap_or_default(),
        opp.owner_id.clone().unwrap_or_default(),
        format!("{:?}:{:?}", opp.can_act, opp.can_manage),
        opp.status.clone(),
        opp.stage.clone(),
        opp.lead_version.map(|value| value.to_string()).unwrap_or_default(),
        opp.opportunity_version
            .map(|value| value.to_string())
            .unwrap_or_default(),
        opp.quote_id.clone().unwrap_or_default(),
        opp.quote_version
            .map(|value| value.to_string())
            .unwrap_or_default(),
        opp.sales_id.clone().unwrap_or_default(),
        opp.sales_version
            .map(|value| value.to_string())
            .unwrap_or_default(),
        opp.reservation_id.clone().unwrap_or_default(),
        opp.property_id.clone().unwrap_or_default(),
        opp.account_customer_id.clone().unwrap_or_default(),
    ];
    let mut sales: Vec<String> = opp
        .linked_sales
        .iter()
        .map(|sale| format!("{}:{}", sale.id, sale.version))
        .collect();
    sales.sort();
    parts.extend(sales);
    let mut quotes: Vec<String> = opp
        .quotes
        .iter()
        .map(|quote| format!("{}:{}", quote.id, quote.version))
        .collect();
    quotes.sort();
    parts.extend(quotes);
    source_fingerprint(&parts)
}

pub fn capture_source(ctx: &CaptureContext) -> String {
    let mut parts = vec![ctx.can_create.map(|value| value.to_string()).unwrap_or_default()];
    parts.extend(ctx.branches.iter().map(|item| item.id.clone()));
    parts.extend(ctx.campaigns.iter().map(|item| item.id.clone()));
    source_fingerprint(&parts)
}

pub fn activity_source(ctx: &ActivityContext) -> String {
    let mut parts = vec![
        ctx.lead_id.clone(),
        ctx.lead_version.map(|value| value.to_string()).unwrap_or_default(),
        ctx.status.clone(),
        ctx.stage.clone(),
        ctx.can_create.to_string(),
    ];
    parts.extend(ctx.recipients.iter().map(|item| item.id.clone()));
    source_fingerprint(&parts)
}

pub fn activity_change_source(ctx: &ActivityChangeContext) -> String {
    source_fingerprint(&[
        ctx.activity_id.clone(),
        ctx.version.map(|value| value.to_string()).unwrap_or_default(),
        ctx.status.clone(),
    ])
}

pub fn activity_reassign_source(ctx: &ActivityReassignContext) -> String {
    let mut parts = vec![
        ctx.activity_id.clone(),
        ctx.version.map(|value| value.to_string()).unwrap_or_default(),
        ctx.status.clone(),
        ctx.owner_id.clone().unwrap_or_default(),
        ctx.due_date.clone().unwrap_or_default(),
    ];
    parts.extend(ctx.recipients.iter().map(|item| item.id.clone()));
    source_fingerprint(&parts)
}

pub fn identities_source(ids: &Identities) -> String {
    let mut parts: Vec<String> = ids
        .accounts
        .iter()
        .map(|item| {
            format!(
                "{}:{}",
                item.id,
                item.version.map(|value| value.to_string()).unwrap_or_default()
            )
        })
        .collect();
    parts.extend(ids.contacts.iter().map(|item| {
        format!(
            "{}:{}",
            item.id,
            item.version.map(|value| value.to_string()).unwrap_or_default()
        )
    }));
    parts.push(
        ids.can_create
            .map(|value| value.to_string())
            .unwrap_or_default(),
    );
    parts.push(
        ids.can_review
            .map(|value| value.to_string())
            .unwrap_or_default(),
    );
    parts.push(
        ids.can_guest_review
            .map(|value| value.to_string())
            .unwrap_or_default(),
    );
    source_fingerprint(&parts)
}

pub fn lead_guest_source(ctx: &LeadGuestContext) -> String {
    let mut parts = vec![
        ctx.lead_id.clone(),
        ctx.contact_id.clone().unwrap_or_default(),
        ctx.can_manage
            .map(|value| value.to_string())
            .unwrap_or_default(),
    ];
    parts.extend(ctx.candidates.iter().map(|item| item.id.clone()));
    source_fingerprint(&parts)
}

pub fn capture_link_source(ctx: &CaptureContext, ids: Option<&Identities>) -> String {
    match ids {
        Some(found) => source_fingerprint(&[capture_source(ctx), identities_source(found)]),
        None => capture_source(ctx),
    }
}

pub fn opp_matches_held(built: &OpportunityChange, prev: &OpportunityChange) -> bool {
    let mut held = built.clone();
    held.intent = prev.intent.clone();
    held.expected_version = prev.expected_version;
    held.lead_version = prev.lead_version;
    held == *prev
}

pub fn opp_receipt_matches_held(
    done: &OpportunityReceipt,
    lead_id: &str,
    change: &OpportunityChange,
) -> bool {
    opportunity_receipt_matches(done, lead_id, change)
}

pub fn qualify_receipt_matches_held(
    done: &LeadQualifyReceipt,
    lead_id: &str,
    qualify: &LeadQualify,
) -> bool {
    qualify_receipt_matches(done, lead_id, qualify)
}

thread_local! {
    static INTENT_STORE: std::cell::RefCell<
        std::collections::BTreeMap<String, (String, String)>,
    > = std::cell::RefCell::new(std::collections::BTreeMap::new());
}

fn stored_intent(scope: &str, fingerprint: &str) -> Option<String> {
    INTENT_STORE.with(|store| {
        store
            .borrow()
            .get(scope)
            .filter(|(seen, _)| seen == fingerprint)
            .map(|(_, intent)| intent.clone())
    })
}

fn remember_intent(scope: &str, fingerprint: &str, intent: &str) {
    INTENT_STORE.with(|store| {
        store.borrow_mut().insert(
            scope.to_owned(),
            (fingerprint.to_owned(), intent.to_owned()),
        );
    });
}

fn forget_intent(scope: &str) {
    INTENT_STORE.with(|store| {
        store.borrow_mut().remove(scope);
    });
}

fn opp_fingerprint(lead_id: &str, change: &OpportunityChange) -> String {
    let mut plain = change.clone();
    plain.intent = String::new();
    command_key(lead_id, &plain)
}

pub fn lead_row(lead: &Lead) -> Row {
    Row {
        id: lead.id.clone(),
        title: lead.title.clone(),
        sub: join_bits(&[&lead.contact_name, &lead.state]),
        amount: match lead.expected_minor {
            Some(minor) => money(minor, &lead.currency),
            None => String::new(),
        },
    }
}

pub fn activity_row(activity: &Activity) -> Row {
    Row {
        id: activity.id.clone(),
        title: activity.subject.clone(),
        sub: join_bits(&[&activity.kind, &activity.state]),
        amount: activity.due_date.clone(),
    }
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn lead_rows(page: &LeadPage) -> Vec<Row> {
    page.items.iter().map(lead_row).collect()
}

pub fn activity_rows(page: &ActivityPage) -> Vec<Row> {
    page.items.iter().map(activity_row).collect()
}

pub fn case_event_label(action: &str) -> String {
    match action {
        "create" => "Lead created".to_owned(),
        "qualify" => "Lead qualified".to_owned(),
        "reassign" => "Lead reassigned".to_owned(),
        "disqualify" => "Lead disqualified".to_owned(),
        "reopen" => "Reopened".to_owned(),
        "link-quote" => "Quote linked".to_owned(),
        "negotiate" => "Moved to negotiation".to_owned(),
        "win" => "Opportunity won".to_owned(),
        "win-pms" => "PMS win recorded".to_owned(),
        "lose" => "Opportunity lost".to_owned(),
        "link-guest" => "Guest linked".to_owned(),
        other => other.to_owned(),
    }
}

pub fn case_event_date(millis: i64) -> String {
    let days = millis.div_euclid(86_400_000) + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn case_event_row(event: &CaseEvent) -> Row {
    Row {
        id: event.id.clone(),
        title: case_event_label(&event.action),
        sub: join_bits(&[&event.reason, &format!("version {}", event.version)]),
        amount: case_event_date(event.created_at),
    }
}

pub fn case_event_rows(events: &[CaseEvent]) -> Vec<Row> {
    events.iter().map(case_event_row).collect()
}

pub fn work_queue_label(queue: &str) -> String {
    match queue {
        "todo" => "To do".to_owned(),
        "waiting" => "Waiting".to_owned(),
        "completed" => "Completed".to_owned(),
        other => other.to_owned(),
    }
}

pub fn work_kind_label(kind: &str) -> String {
    match kind {
        "crm_lead" => "Lead".to_owned(),
        "crm_activity" => "Activity".to_owned(),
        other => other.to_owned(),
    }
}

pub fn work_row(entry: &WorkEntry) -> Row {
    let kind = work_kind_label(&entry.kind);
    let queue = work_queue_label(&entry.queue);
    Row {
        id: entry.id.clone(),
        title: entry.title.clone(),
        sub: join_bits(&[
            entry.detail.as_str(),
            kind.as_str(),
            entry.status.as_str(),
            queue.as_str(),
            entry.responsible_queue.as_str(),
            entry.next_action.as_str(),
            entry.blocker.as_deref().unwrap_or(""),
        ]),
        amount: case_event_date(entry.due_at),
    }
}

pub fn work_rows(entries: &[WorkEntry]) -> Vec<Row> {
    entries.iter().map(work_row).collect()
}

pub fn activity_work_counts(entries: &[WorkEntry]) -> (usize, usize, usize) {
    let todo = entries.iter().filter(|entry| entry.queue == "todo").count();
    let waiting = entries
        .iter()
        .filter(|entry| entry.queue == "waiting")
        .count();
    let completed = entries
        .iter()
        .filter(|entry| entry.queue == "completed")
        .count();
    (todo, waiting, completed)
}

pub fn build_work_queue_filter(value: &str) -> Result<String, String> {
    let value = value.trim();
    if matches!(value, "all" | "todo" | "waiting" | "completed") {
        Ok(value.to_owned())
    } else {
        Err("Choose All queues, To do, Waiting or Completed for CRM work.".to_owned())
    }
}

pub fn work_entries_for_queue(entries: &[WorkEntry], queue: &str) -> Vec<WorkEntry> {
    if queue == "all" {
        entries.to_vec()
    } else {
        entries
            .iter()
            .filter(|entry| entry.queue == queue)
            .cloned()
            .collect()
    }
}

fn work_terminal(status: &str) -> bool {
    matches!(status, "won" | "lost" | "disqualified" | "completed" | "closed")
}

pub fn work_can_review(entry: &WorkEntry) -> bool {
    entry.queue == "todo" && entry.can_act != Some(false) && !work_terminal(&entry.status)
}

pub fn work_review_block(entry: &WorkEntry) -> Option<String> {
    if work_can_review(entry) {
        return None;
    }
    if entry.queue == "completed" || work_terminal(&entry.status) {
        return Some("This item is completed, so there is no action to take.".to_owned());
    }
    if entry.can_act == Some(false) {
        return Some(format!(
            "You cannot act on this item in your current role or purchase scope. It stays in the {} queue until eligibility changes.",
            work_queue_label(&entry.queue).to_lowercase()
        ));
    }
    if entry.queue == "waiting" {
        return Some(
            "Waiting for its responsible owner before action is available.".to_owned(),
        );
    }
    Some("Action is not available for this item in its current queue.".to_owned())
}

pub fn calendar_mode_label(mode: &str) -> String {
    match mode {
        "mine" => "Mine".to_owned(),
        "team" => "Team".to_owned(),
        other => other.to_owned(),
    }
}

pub fn calendar_row(fact: &CalendarLeadFact) -> Row {
    Row {
        id: fact.id.clone(),
        title: fact.title.clone(),
        sub: join_bits(&[
            stage_label(&fact.status).as_str(),
            fact.owner_name.as_deref().unwrap_or(""),
        ]),
        amount: fact.due_date.clone(),
    }
}

pub fn calendar_rows(facts: &[CalendarLeadFact]) -> Vec<Row> {
    facts.iter().map(calendar_row).collect()
}

pub const CALENDAR_LIMIT: i64 = 200;

fn calendar_optional_id(value: &str) -> Result<Option<String>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if !valid_case_event_id(value) {
        return Err("One of the calendar filters is not valid.".to_owned());
    }
    Ok(Some(value.to_owned()))
}

pub fn calendar_home_block(
    company_id: &str,
    user_id: &str,
    scope_ids: &[String],
) -> Option<String> {
    if !valid_case_event_id(company_id.trim()) {
        return Some(
            "Your company scope is not known yet — reload the workspace before viewing the calendar."
                .to_owned(),
        );
    }
    if !valid_case_event_id(user_id.trim()) {
        return Some(
            "Your user is not known yet — sign in again before viewing the calendar.".to_owned(),
        );
    }
    if scope_ids.is_empty()
        || !scope_ids
            .iter()
            .all(|scope| valid_case_event_id(scope.trim()))
    {
        return Some("No calendar scope is available for your role.".to_owned());
    }
    None
}

pub fn build_calendar_query(
    company_id: &str,
    user_id: &str,
    scope_ids: &[String],
    branch_id: &str,
    department_id: &str,
    person_id: &str,
    from: &str,
    to: &str,
    mode: &str,
    search: &str,
) -> Result<CalendarLeadFactsQuery, String> {
    let company_id = company_id.trim();
    if !valid_case_event_id(company_id) {
        return Err(
            "Your company scope is not known yet — reload the workspace before viewing the calendar."
                .to_owned(),
        );
    }
    let user_id = user_id.trim();
    if !valid_case_event_id(user_id) {
        return Err(
            "Your user is not known yet — sign in again before viewing the calendar.".to_owned(),
        );
    }
    let mut scopes = Vec::with_capacity(scope_ids.len());
    for scope in scope_ids {
        let scope = scope.trim();
        if !valid_case_event_id(scope) {
            return Err("No calendar scope is available for your role.".to_owned());
        }
        scopes.push(scope.to_owned());
    }
    if scopes.is_empty() {
        return Err("No calendar scope is available for your role.".to_owned());
    }
    let from = from.trim();
    let to = to.trim();
    if !valid_activity_date(from) || !valid_activity_date(to) {
        return Err("Choose a valid start and end date for the calendar window.".to_owned());
    }
    if from >= to {
        return Err("The calendar end must follow the start.".to_owned());
    }
    let mode = mode.trim();
    if !matches!(mode, "mine" | "team") {
        return Err("Choose Mine or Team for the calendar leads.".to_owned());
    }
    let search = search.trim();
    if search.encode_utf16().count() > 2_000 || search.chars().any(char::is_control) {
        return Err("Use at most 2,000 characters to search calendar leads.".to_owned());
    }
    Ok(CalendarLeadFactsQuery {
        company_id: company_id.to_owned(),
        branch_id: calendar_optional_id(branch_id)?,
        department_id: calendar_optional_id(department_id)?,
        scope_ids: scopes,
        from: from.to_owned(),
        to: to.to_owned(),
        mode: mode.to_owned(),
        user_id: user_id.to_owned(),
        person_id: calendar_optional_id(person_id)?,
        search: search.to_owned(),
        limit: CALENDAR_LIMIT,
    })
}

const PROJECTION_COMPANY_BLOCKED: &str =
    "Your company scope is not known yet — reload the workspace before viewing open opportunities.";

fn projection_optional_id(value: &str) -> Result<Option<String>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if !valid_case_event_id(value) {
        return Err("One of the opportunity filters is not valid.".to_owned());
    }
    Ok(Some(value.to_owned()))
}

fn projection_company(company_id: &str) -> Result<String, String> {
    let company_id = company_id.trim();
    if !valid_case_event_id(company_id) {
        return Err(PROJECTION_COMPANY_BLOCKED.to_owned());
    }
    Ok(company_id.to_owned())
}

pub fn build_opportunity_counts_query(
    company_id: &str,
    branch_id: &str,
    department_id: &str,
    customers: &str,
) -> Result<OpportunityCountsQuery, String> {
    let company_id = projection_company(company_id)?;
    let mut customer_ids: Vec<String> = Vec::new();
    for part in customers.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(
                "Enter at least one customer, with no empty entries between commas.".to_owned(),
            );
        }
        if !valid_case_event_id(part) {
            return Err("One of the customer ids is not valid.".to_owned());
        }
        if !customer_ids.iter().any(|seen| seen == part) {
            customer_ids.push(part.to_owned());
        }
    }
    if customer_ids.len() > 1_024 {
        return Err("Use at most 1,024 customers.".to_owned());
    }
    if customer_ids.join(",").encode_utf16().count() > 8_192 {
        return Err("The customer list is too long — use fewer or shorter customer ids.".to_owned());
    }
    Ok(OpportunityCountsQuery {
        company_id,
        branch_id: projection_optional_id(branch_id)?,
        department_id: projection_optional_id(department_id)?,
        customer_ids,
    })
}

pub fn build_open_opportunities_query(
    company_id: &str,
    branch_id: &str,
    department_id: &str,
    customer_id: &str,
) -> Result<OpenOpportunitiesQuery, String> {
    let customer_id = customer_id.trim();
    if !valid_case_event_id(customer_id) {
        return Err("Enter one valid customer to show its open opportunities.".to_owned());
    }
    Ok(OpenOpportunitiesQuery {
        company_id: projection_company(company_id)?,
        branch_id: projection_optional_id(branch_id)?,
        department_id: projection_optional_id(department_id)?,
        customer_id: customer_id.to_owned(),
    })
}

pub fn opportunity_count_row(count: &OpportunityCount) -> Row {
    Row {
        id: count.customer_id.clone(),
        title: "Open opportunities".to_owned(),
        sub: String::new(),
        amount: count.count.to_string(),
    }
}

pub fn opportunity_count_rows(
    query: &OpportunityCountsQuery,
    counts: &[OpportunityCount],
) -> Vec<Row> {
    query
        .customer_ids
        .iter()
        .enumerate()
        .map(|(index, customer_id)| {
            let found = counts
                .iter()
                .find(|count| &count.customer_id == customer_id);
            let mut row = match found {
                Some(count) => opportunity_count_row(count),
                None => Row {
                    id: customer_id.clone(),
                    title: "Open opportunities".to_owned(),
                    sub: String::new(),
                    amount: "0".to_owned(),
                },
            };
            row.sub = format!("Customer {}", index + 1);
            row
        })
        .collect()
}

pub fn open_opportunity_row(opportunity: &OpenOpportunity) -> Row {
    Row {
        id: opportunity.id.clone(),
        title: opportunity.title.clone(),
        sub: join_bits(&[
            stage_label(&opportunity.stage).as_str(),
            opportunity.due_date.as_str(),
        ]),
        amount: money(opportunity.expected_minor, &opportunity.currency),
    }
}

pub fn open_opportunity_rows(opportunities: &[OpenOpportunity]) -> Vec<Row> {
    opportunities.iter().map(open_opportunity_row).collect()
}

pub fn qualified_count(page: &LeadPage) -> usize {
    page.items
        .iter()
        .filter(|lead| lead.expected_minor.is_some())
        .count()
}

pub const OPEN_STAGES: [&str; 3] = ["discovery", "proposal", "negotiation"];
pub const LOSS_REASONS: [&str; 6] = [
    "price",
    "availability",
    "competitor",
    "timing",
    "no_response",
    "other",
];

pub fn stage_index(stage: &str) -> Option<usize> {
    OPEN_STAGES.iter().position(|known| *known == stage)
}

pub fn is_open_stage(stage: &str) -> bool {
    stage_index(stage).is_some()
}

pub fn is_closed_stage(stage: &str) -> bool {
    matches!(stage, "won" | "lost")
}

pub fn stage_label(stage: &str) -> String {
    match stage {
        "discovery" => "Discovery".to_owned(),
        "proposal" => "Proposal".to_owned(),
        "negotiation" => "Negotiation".to_owned(),
        "won" => "Won".to_owned(),
        "lost" => "Lost".to_owned(),
        "" => "No stage".to_owned(),
        other => other.to_owned(),
    }
}

pub const STAGE_FILTERS: [&str; 8] = [
    "open",
    "qualified",
    "disqualified",
    "discovery",
    "proposal",
    "negotiation",
    "won",
    "lost",
];

pub fn stage_filter_label(stage: &str) -> String {
    match stage {
        "" => "All stages".to_owned(),
        "open" => "Open".to_owned(),
        "qualified" => "Qualified".to_owned(),
        "disqualified" => "Disqualified".to_owned(),
        other => stage_label(other),
    }
}

pub fn build_lead_filter(search: &str, stage: &str) -> Result<(String, Option<String>), String> {
    let search = search.trim();
    if search.chars().count() > LEAD_SEARCH_LIMIT {
        return Err(format!(
            "Use at most {LEAD_SEARCH_LIMIT} characters to search leads."
        ));
    }
    if search.chars().any(char::is_control) {
        return Err("Search text cannot contain control characters.".to_owned());
    }
    if stage.is_empty() {
        return Ok((search.to_owned(), None));
    }
    if !valid_lead_stage_filter(stage) {
        return Err("Choose an available pipeline stage.".to_owned());
    }
    Ok((search.to_owned(), Some(stage.to_owned())))
}

fn search_key(key: &Key) -> bool {
    matches!(key, Key::Named(NamedKey::Enter))
        || matches!(key, Key::Character(text) if text.as_str() == " ")
}

pub fn append_leads(into: &mut Vec<Lead>, page: &LeadPage) {
    for lead in &page.items {
        if !into.iter().any(|seen| seen.id == lead.id) {
            into.push(lead.clone());
        }
    }
}

pub fn open_opportunity_count(page: &LeadPage) -> usize {
    page.items
        .iter()
        .filter(|lead| is_open_stage(&lead.state))
        .count()
}

pub const OPPORTUNITY_STAGES: [&str; 5] = ["discovery", "proposal", "negotiation", "won", "lost"];

pub fn forecast_totals(leads: &[Lead]) -> Vec<(String, i128)> {
    let mut totals: Vec<(String, i128)> = Vec::new();
    for lead in leads {
        let Some(minor) = lead.expected_minor else {
            continue;
        };
        let currency = lead.currency.trim().to_owned();
        match totals.iter_mut().find(|(known, _)| *known == currency) {
            Some((_, total)) => *total += i128::from(minor),
            None => totals.push((currency, i128::from(minor))),
        }
    }
    totals.sort_by(|left, right| left.0.cmp(&right.0));
    totals
}

pub fn forecast_line(leads: &[Lead]) -> String {
    let totals = forecast_totals(leads);
    if totals.is_empty() {
        return "No expected value yet".to_owned();
    }
    totals
        .iter()
        .map(|(currency, minor)| money_wide(*minor, currency))
        .collect::<Vec<String>>()
        .join(" · ")
}

pub fn opportunity_stage_leads<'a>(page: &'a LeadPage, stage: &str) -> Vec<&'a Lead> {
    page.items
        .iter()
        .filter(|lead| lead.state == stage)
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageAction {
    pub action: String,
    pub label: String,
    pub target: String,
    pub ready: bool,
    pub blocked: String,
}

fn versions_ready(opp: &Opportunity) -> bool {
    opp.lead_version.is_some_and(|version| version >= 1)
        && opp.opportunity_version.is_some_and(|version| version >= 1)
}

const VERSIONS_BLOCKED: &str =
    "Record versions are unavailable — reload the record before changing the stage.";
const OWNER_BLOCKED: &str =
    "Only the assigned opportunity owner can change the stage for this lead.";
const OWNER_UNKNOWN: &str =
    "Change availability is unknown — reload the record before changing the stage.";

fn owner_block(opp: &Opportunity) -> Option<String> {
    match opp.can_act {
        Some(true) => None,
        Some(false) => Some(OWNER_BLOCKED.to_owned()),
        None => Some(OWNER_UNKNOWN.to_owned()),
    }
}

pub fn stage_actions(opp: &Opportunity) -> Vec<StageAction> {
    if opp.opportunity_id.is_none() {
        return Vec::new();
    }
    let ready = versions_ready(opp);
    let version_note = if ready { String::new() } else { VERSIONS_BLOCKED.to_owned() };
    let owner_note = owner_block(opp);
    let owner_ok = owner_note.is_none();
    let qualified_ok = opp.status == "qualified";
    let act = |action: &str, label: &str, target: &str, can: bool, blocked: &str| StageAction {
        action: action.to_owned(),
        label: label.to_owned(),
        target: target.to_owned(),
        ready: can && ready && owner_ok && qualified_ok,
        blocked: if !can {
            blocked.to_owned()
        } else if !qualified_ok {
            CLOSE_STATUS_BLOCKED.to_owned()
        } else if !owner_ok {
            owner_note.clone().unwrap_or_default()
        } else {
            version_note.clone()
        },
    };
    if opp.stage == "lost" {
        let manage_ok = opp.can_manage == Some(true);
        return vec![StageAction {
            action: "reopen".to_owned(),
            label: "Reopen opportunity".to_owned(),
            target: "discovery".to_owned(),
            ready: manage_ok && ready && qualified_ok,
            blocked: if !manage_ok {
                "Reopening needs manager approval access.".to_owned()
            } else if !qualified_ok {
                CLOSE_STATUS_BLOCKED.to_owned()
            } else {
                version_note.clone()
            },
        }];
    }
    if opp.stage == "won" || !is_open_stage(&opp.stage) {
        return Vec::new();
    }
    let quote_ready = opp.quote_id.is_some()
        && opp.quote_version.is_some_and(|version| version >= 1);
    let quote_pickable = !linkable_quotes(opp).is_empty();
    vec![
        act(
            "link-quote",
            "Link quote — move to proposal",
            "proposal",
            is_open_stage(&opp.stage) && (quote_ready || quote_pickable),
            if !is_open_stage(&opp.stage) {
                "Only a discovery opportunity moves to proposal."
            } else if !(quote_ready || quote_pickable) {
                "Choose an approved quotation for the reviewed customer first — prepare it in Sales and approve it before linking it here."
            } else {
                ""
            },
        ),
        act(
            "negotiate",
            "Move to negotiation",
            "negotiation",
            opp.stage != "negotiation" && quote_ready,
            if opp.stage == "negotiation" {
                "This opportunity is already in negotiation."
            } else {
                "Link an approved quote first — this opportunity has no linked quote with a current version."
            },
        ),
        act(
            "win",
            "Record win — close opportunity",
            "won",
            true,
            "",
        ),
        act(
            "win-pms",
            "Record PMS win — close opportunity",
            "won",
            true,
            "",
        ),
        act(
            "lose",
            "Record loss — close opportunity",
            "lost",
            true,
            "",
        ),
    ]
}

pub fn closing_readiness(opp: &Opportunity) -> Vec<(String, bool)> {
    vec![
        (
            "Opportunity exists".to_owned(),
            opp.opportunity_id.is_some(),
        ),
        ("Record versions loaded".to_owned(), versions_ready(opp)),
        (
            "Quote attached with current version".to_owned(),
            opp.quote_id.is_some()
                && opp.quote_version.is_some_and(|version| version >= 1),
        ),
        (
            "Sales order converted from the linked quote, with its current version".to_owned(),
            opp.linked_sales.iter().any(|sale| sale.version >= 1)
                || (opp.sales_id.is_some()
                    && opp.sales_version.is_some_and(|version| version >= 1)),
        ),
        (
            "PMS reservation with its property".to_owned(),
            opp.reservation_id
                .as_deref()
                .is_some_and(valid_close_reference)
                && opp.property_id
                    .as_deref()
                    .is_some_and(valid_close_reference),
        ),
    ]
}

pub fn sale_label(sale: &LinkedSales) -> String {
    let name = if sale.number.trim().is_empty() {
        sale.id.as_str()
    } else {
        sale.number.as_str()
    };
    join_bits(&[name, &sale.state, &format!("version {}", sale.version)])
}

pub fn quote_label(quote: &LinkedQuote) -> String {
    let name = if quote.number.trim().is_empty() {
        quote.id.as_str()
    } else {
        quote.number.as_str()
    };
    join_bits(&[name, &quote.state, &format!("version {}", quote.version)])
}

pub fn linkable_quotes(opp: &Opportunity) -> Vec<LinkedQuote> {
    opp.quotes
        .iter()
        .filter(|quote| quote.version >= 1 && valid_close_reference(&quote.id))
        .cloned()
        .collect()
}

pub fn valid_close_reference(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= 200
        && !trimmed.chars().any(char::is_control)
}

const CLOSE_STATUS_BLOCKED: &str =
    "Only a qualified opportunity can change stage. Reload the record before recording a change.";

pub fn close_block(opp: &Opportunity) -> Option<String> {
    if opp.status == "qualified" {
        None
    } else {
        Some(CLOSE_STATUS_BLOCKED.to_owned())
    }
}

pub fn build_close_change(
    opp: &Opportunity,
    outcome: &str,
    sales_reference: &str,
    sales_version: Option<i64>,
    external_reference: &str,
    confirmed: bool,
    reason: &str,
    loss_reason: Option<&str>,
) -> Result<OpportunityChange, String> {
    if opp.opportunity_id.is_none() {
        return Err("This lead has no opportunity to close yet.".to_owned());
    }
    if !matches!(outcome, "win" | "lose") {
        return Err("Choose won or lost to close this opportunity.".to_owned());
    }
    if !is_open_stage(&opp.stage) {
        return Err("This opportunity is already closed.".to_owned());
    }
    if let Some(note) = close_block(opp) {
        return Err(note);
    }
    if !versions_ready(opp) {
        return Err(VERSIONS_BLOCKED.to_owned());
    }
    if let Some(note) = owner_block(opp) {
        return Err(note);
    }
    if !confirmed {
        return Err(
            "Confirm that you verified this outcome with the customer.".to_owned(),
        );
    }
    let trimmed = reason.trim();
    let mut loss = None;
    let mut sales_id = None;
    let mut version = None;
    let final_reason = if outcome == "win" {
        if opp.quote_id.is_none() {
            return Err(
                "Link a confirmed quote first — the won sales order must be converted from that quote."
                    .to_owned(),
            );
        }
        let entered = sales_reference.trim();
        let reference = if !entered.is_empty() {
            entered
        } else if let Some(attached) = opp.sales_id.as_deref() {
            attached
        } else if opp.linked_sales.len() == 1 {
            opp.linked_sales[0].id.as_str()
        } else if opp.linked_sales.len() > 1 {
            return Err(
                "Choose which linked sales order this win is recorded against.".to_owned(),
            );
        } else {
            ""
        };
        if !valid_close_reference(reference) {
            return Err("Enter the sales order reference for this win.".to_owned());
        }
        let linked = opp.linked_sales.iter().find(|sale| sale.id == reference);
        if !opp.linked_sales.is_empty() && linked.is_none() {
            return Err(
                "Choose a sales order converted from the linked quote, or reload the record."
                    .to_owned(),
            );
        }
        let value = match sales_version {
            Some(value) if value >= 1 => value,
            Some(_) => {
                return Err("Enter the current version of that sales order.".to_owned());
            }
            None => match linked {
                Some(sale) => sale.version,
                None if reference == opp.sales_id.as_deref().unwrap_or("") => {
                    opp.sales_version.unwrap_or_default()
                }
                None => 0,
            },
        };
        if value < 1 {
            return Err("Enter the current version of that sales order.".to_owned());
        }
        let known = match linked {
            Some(sale) => Some(sale.version),
            None if opp.sales_id.as_deref() == Some(reference) => opp.sales_version,
            None => None,
        };
        if let (Some(entered), Some(known)) = (sales_version, known) {
            if entered != known {
                return Err("Enter the current version of that sales order.".to_owned());
            }
        }
        sales_id = Some(reference.to_owned());
        version = Some(value);
        trimmed.to_owned()
    } else {
        let value = loss_reason.unwrap_or("").trim();
        if !LOSS_REASONS.contains(&value) {
            return Err("Choose a loss reason.".to_owned());
        }
        loss = Some(value.to_owned());
        let note = external_reference.trim();
        if note.is_empty() {
            trimmed.to_owned()
        } else if !valid_close_reference(note) {
            return Err("Use a bounded external reference.".to_owned());
        } else if trimmed.is_empty() {
            format!("Reference: {note}")
        } else {
            format!("{trimmed} Reference: {note}")
        }
    };
    let reason_len = final_reason.encode_utf16().count();
    if !(3..=2_000).contains(&reason_len) {
        return Err(
            "Add a reason of at least 3 characters before recording the change.".to_owned(),
        );
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_OPPORTUNITY.to_owned())?;
    Ok(OpportunityChange {
        action: outcome.to_owned(),
        expected_version: opp.opportunity_version.unwrap_or_default(),
        lead_version: opp.lead_version.unwrap_or_default(),
        quote_id: None,
        quote_version: None,
        loss_reason: loss,
        sales_id,
        sales_version: version,
        reservation_id: None,
        property_id: None,
        reason: final_reason,
        intent,
    })
}

pub fn build_pms_win_change(
    opp: &Opportunity,
    reservation_reference: &str,
    property_reference: &str,
    confirmed: bool,
    reason: &str,
) -> Result<OpportunityChange, String> {
    if opp.opportunity_id.is_none() {
        return Err("This lead has no opportunity to close yet.".to_owned());
    }
    if !is_open_stage(&opp.stage) {
        return Err("This opportunity is already closed.".to_owned());
    }
    if let Some(note) = close_block(opp) {
        return Err(note);
    }
    if !versions_ready(opp) {
        return Err(VERSIONS_BLOCKED.to_owned());
    }
    if let Some(note) = owner_block(opp) {
        return Err(note);
    }
    if !confirmed {
        return Err(
            "Confirm that you verified this outcome with the customer.".to_owned(),
        );
    }
    let entered_reservation = reservation_reference.trim();
    let reservation = if !entered_reservation.is_empty() {
        entered_reservation
    } else {
        opp.reservation_id.as_deref().unwrap_or("")
    };
    if !valid_close_reference(reservation) {
        return Err("Enter the reservation reference for this PMS win.".to_owned());
    }
    let entered_property = property_reference.trim();
    let property = if !entered_property.is_empty() {
        entered_property
    } else {
        opp.property_id.as_deref().unwrap_or("")
    };
    if entered_property.is_empty()
        && !entered_reservation.is_empty()
        && opp
            .reservation_id
            .as_deref()
            .is_some_and(|attached| attached != entered_reservation)
    {
        return Err("Enter the property reference for this PMS win.".to_owned());
    }
    if entered_reservation.is_empty()
        && !entered_property.is_empty()
        && opp
            .property_id
            .as_deref()
            .is_some_and(|attached| attached != entered_property)
    {
        return Err("Enter the reservation reference for this PMS win.".to_owned());
    }
    if !valid_close_reference(property) {
        return Err("Enter the property reference for this PMS win.".to_owned());
    }
    let trimmed = reason.trim();
    let reason_len = trimmed.encode_utf16().count();
    if !(3..=2_000).contains(&reason_len) {
        return Err(
            "Add a reason of at least 3 characters before recording the change.".to_owned(),
        );
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_OPPORTUNITY.to_owned())?;
    Ok(OpportunityChange {
        action: "win-pms".to_owned(),
        expected_version: opp.opportunity_version.unwrap_or_default(),
        lead_version: opp.lead_version.unwrap_or_default(),
        quote_id: None,
        quote_version: None,
        loss_reason: None,
        sales_id: None,
        sales_version: None,
        reservation_id: Some(reservation.to_owned()),
        property_id: Some(property.to_owned()),
        reason: trimmed.to_owned(),
        intent,
    })
}

pub fn build_change(
    opp: &Opportunity,
    action: &str,
    reason: &str,
    loss_reason: Option<&str>,
) -> Result<OpportunityChange, String> {
    if matches!(action, "win" | "lose" | "win-pms") {
        return Err(
            "Won or lost needs the verified close panel with its sales or reservation reference and confirmation."
                .to_owned(),
        );
    }
    if opp.opportunity_id.is_none() {
        return Err("This lead has no opportunity to change yet.".to_owned());
    }
    let picked = stage_actions(opp)
        .into_iter()
        .find(|item| item.action == action)
        .ok_or_else(|| "Choose an available opportunity action.".to_owned())?;
    if !picked.ready {
        return Err(if picked.blocked.is_empty() {
            "This action is not available for the current stage.".to_owned()
        } else {
            picked.blocked.clone()
        });
    }
    let trimmed = reason.trim();
    let reason_len = trimmed.encode_utf16().count();
    if !(3..=2_000).contains(&reason_len) {
        return Err(
            "Add a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    if action == "link-quote" && opp.quote_id.is_none() {
        return Err("Choose an approved quotation to link.".to_owned());
    }
    let loss = match action {
        "lose" => {
            let value = loss_reason.unwrap_or("").trim();
            if !LOSS_REASONS.contains(&value) {
                return Err("Choose a loss reason.".to_owned());
            }
            Some(value.to_owned())
        }
        _ => None,
    };
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_OPPORTUNITY.to_owned())?;
    Ok(OpportunityChange {
        action: action.to_owned(),
        expected_version: opp.opportunity_version.unwrap_or_default(),
        lead_version: opp.lead_version.unwrap_or_default(),
        quote_id: if action == "link-quote" { opp.quote_id.clone() } else { None },
        quote_version: if action == "link-quote" {
            opp.quote_version
        } else {
            None
        },
        loss_reason: loss,
        sales_id: if action == "win" { opp.sales_id.clone() } else { None },
        sales_version: if action == "win" { opp.sales_version } else { None },
        reservation_id: None,
        property_id: None,
        reason: trimmed.to_owned(),
        intent,
    })
}

pub fn build_quote_link_change(
    opp: &Opportunity,
    quote_reference: &str,
    reason: &str,
) -> Result<OpportunityChange, String> {
    if opp.opportunity_id.is_none() {
        return Err("This lead has no opportunity to change yet.".to_owned());
    }
    let picked = stage_actions(opp)
        .into_iter()
        .find(|item| item.action == "link-quote")
        .ok_or_else(|| "Choose an available opportunity action.".to_owned())?;
    if !picked.ready {
        return Err(if picked.blocked.is_empty() {
            "This action is not available for the current stage.".to_owned()
        } else {
            picked.blocked.clone()
        });
    }
    let trimmed = reason.trim();
    let reason_len = trimmed.encode_utf16().count();
    if !(3..=2_000).contains(&reason_len) {
        return Err(
            "Add a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    let reference = quote_reference.trim();
    let (quote_id, quote_version) = if reference.is_empty() {
        match (opp.quote_id.clone(), opp.quote_version) {
            (Some(id), Some(version)) if version >= 1 && valid_close_reference(&id) => {
                (id, version)
            }
            _ => {
                return Err("Choose an approved quotation to link.".to_owned());
            }
        }
    } else if let Some(quote) = linkable_quotes(opp)
        .into_iter()
        .find(|quote| quote.id == reference)
    {
        (quote.id, quote.version)
    } else if opp.quote_id.as_deref() == Some(reference) {
        match opp.quote_version {
            Some(version) if version >= 1 => (reference.to_owned(), version),
            _ => {
                return Err("Choose an approved quotation to link.".to_owned());
            }
        }
    } else {
        return Err(
            "Choose an approved quotation from the list, or reload the record.".to_owned(),
        );
    };
    if !valid_close_reference(&quote_id) || quote_version < 1 {
        return Err("Choose an approved quotation to link.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_OPPORTUNITY.to_owned())?;
    Ok(OpportunityChange {
        action: "link-quote".to_owned(),
        expected_version: opp.opportunity_version.unwrap_or_default(),
        lead_version: opp.lead_version.unwrap_or_default(),
        quote_id: Some(quote_id),
        quote_version: Some(quote_version),
        loss_reason: None,
        sales_id: None,
        sales_version: None,
        reservation_id: None,
        property_id: None,
        reason: trimmed.to_owned(),
        intent,
    })
}

const QUALIFY_VERSIONS_BLOCKED: &str =
    "Record version is unavailable — reload the record before qualifying this lead.";
const QUALIFY_LINK_BLOCKED: &str = "A separate reviewer must link this Account to a Finance \
    customer before this lead can be qualified.";
const QUALIFY_CUSTOMER_BLOCKED: &str =
    "The reviewed Finance customer is not available — reload the record before qualifying this lead.";
const QUALIFY_STATUS_BLOCKED: &str = "Only an open lead can be qualified.";
const NONCE_BLOCKED_QUALIFY: &str =
    "A secure reference could not be created, so no qualification was recorded. Try again.";

pub fn reviewed_customers(opp: &Opportunity) -> Vec<QualifyCustomer> {
    let Some(want) = opp.account_customer_id.as_deref() else {
        return Vec::new();
    };
    opp.customers
        .iter()
        .filter(|customer| customer.id == want)
        .cloned()
        .collect()
}

pub fn qualify_block(opp: &Opportunity) -> Option<String> {
    if opp.opportunity_id.is_some() {
        return Some("This lead already has an opportunity.".to_owned());
    }
    if opp.status != "open" {
        return Some(QUALIFY_STATUS_BLOCKED.to_owned());
    }
    if let Some(note) = owner_block(opp) {
        return Some(note);
    }
    if !opp.lead_version.is_some_and(|version| version >= 1) {
        return Some(QUALIFY_VERSIONS_BLOCKED.to_owned());
    }
    if opp.account_customer_id.is_none() {
        return Some(QUALIFY_LINK_BLOCKED.to_owned());
    }
    if reviewed_customers(opp).is_empty() {
        return Some(QUALIFY_CUSTOMER_BLOCKED.to_owned());
    }
    None
}

pub fn build_qualify(
    opp: &Opportunity,
    customer_id: &str,
    expected_value: &str,
    close_date: &str,
    reason: &str,
) -> Result<LeadQualify, String> {
    if let Some(note) = qualify_block(opp) {
        return Err(note);
    }
    let customer = customer_id.trim();
    if !reviewed_customers(opp)
        .iter()
        .any(|item| item.id == customer)
    {
        return Err("Choose the reviewed Finance customer for this lead.".to_owned());
    }
    let value = expected_value.trim();
    if !valid_expected_value(value) {
        return Err("Enter the expected net value, for example 12500.00.".to_owned());
    }
    if !valid_activity_date(close_date.trim()) {
        return Err("Use a valid expected close date.".to_owned());
    }
    let trimmed = reason.trim();
    let reason_len = trimmed.encode_utf16().count();
    if !(3..=2_000).contains(&reason_len) {
        return Err(
            "Add a reason of at least 3 characters before qualifying this lead.".to_owned(),
        );
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_QUALIFY.to_owned())?;
    Ok(LeadQualify {
        customer_id: customer.to_owned(),
        expected_value: value.to_owned(),
        close_date: close_date.trim().to_owned(),
        expected_version: opp.lead_version.unwrap_or_default(),
        reason: trimmed.to_owned(),
        intent,
    })
}

const NONCE_BLOCKED_CANDIDATE: &str =
    "A secure reference could not be created, so no candidate change was recorded. Try again.";
const CANDIDATE_NOT_PENDING: &str = "This candidate is no longer pending, so no change is offered.";
const CANDIDATE_WRITE_BLOCKED: &str =
    "Your selected role does not grant Marketing write access for this candidate.";
const CANDIDATE_HANDOFF_BLOCKED: &str =
    "Independent review is required before this candidate can enter CRM. Ask another Marketing reviewer to hand off this candidate.";

pub fn candidate_qualify_block(detail: &MarketingCandidateDetail) -> Option<String> {
    if detail.candidate.status != "pending" {
        return Some(CANDIDATE_NOT_PENDING.to_owned());
    }
    if detail.candidate.version < 1 {
        return Some("Candidate version is unavailable — reload the candidate.".to_owned());
    }
    if detail.can_write != Some(true) {
        return Some(CANDIDATE_WRITE_BLOCKED.to_owned());
    }
    None
}

pub fn candidate_handoff_block(detail: &MarketingCandidateDetail) -> Option<String> {
    if detail.candidate.status != "pending" {
        return Some(CANDIDATE_NOT_PENDING.to_owned());
    }
    if detail.candidate.version < 1 {
        return Some("Candidate version is unavailable — reload the candidate.".to_owned());
    }
    if detail.can_write != Some(true) {
        return Some(CANDIDATE_WRITE_BLOCKED.to_owned());
    }
    if detail.can_handoff != Some(true) {
        return Some(CANDIDATE_HANDOFF_BLOCKED.to_owned());
    }
    None
}

pub fn build_candidate_engagement(
    detail: &MarketingCandidateDetail,
    event_type: &str,
    channel: &str,
    reason: &str,
) -> Result<CandidateEngagement, String> {
    if let Some(note) = candidate_qualify_block(detail) {
        return Err(note);
    }
    let event = event_type.trim();
    if !(2..=80).contains(&event.chars().count()) || event.contains('\0') {
        return Err("Enter an event type of at least 2 characters.".to_owned());
    }
    let channel = channel.trim();
    if !(2..=80).contains(&channel.chars().count()) || channel.contains('\0') {
        return Err("Enter a channel of at least 2 characters.".to_owned());
    }
    let evidence = reason.trim();
    if !(3..=3000).contains(&evidence.chars().count()) || evidence.contains('\0') {
        return Err("Add qualification evidence of at least 3 characters.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_CANDIDATE.to_owned())?;
    Ok(CandidateEngagement {
        expected_version: detail.candidate.version,
        event_type: event.to_owned(),
        channel: channel.to_owned(),
        reason: evidence.to_owned(),
        intent,
    })
}

pub fn build_candidate_handoff(
    detail: &MarketingCandidateDetail,
    reason: &str,
    due_date: &str,
) -> Result<CandidateHandoff, String> {
    if let Some(note) = candidate_handoff_block(detail) {
        return Err(note);
    }
    let evidence = reason.trim();
    if !(3..=3000).contains(&evidence.chars().count()) || evidence.contains('\0') {
        return Err("Add review evidence of at least 3 characters.".to_owned());
    }
    let due = due_date.trim();
    if !due.is_empty() && !valid_activity_date(due) {
        return Err("Use a valid follow-up date.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_CANDIDATE.to_owned())?;
    Ok(CandidateHandoff {
        expected_version: detail.candidate.version,
        reason: evidence.to_owned(),
        due_date: if due.is_empty() {
            None
        } else {
            Some(due.to_owned())
        },
        intent,
    })
}

pub fn candidate_handoff_receipt_matches_held(
    receipt: &MarketingCandidateReceipt,
    candidate_id: &str,
    held: &CandidateHandoff,
) -> bool {
    candidate_handoff_receipt_matches(receipt, candidate_id, held)
}

pub fn candidate_handoff_engaged_block(
    detail: &MarketingCandidateDetail,
    engaged_version: Option<i64>,
) -> Option<String> {
    match engaged_version {
        Some(version) if detail.candidate.version < version => Some(
            "Engagement recorded for a newer candidate version - reload the candidate before handing off."
                .to_owned(),
        ),
        _ => None,
    }
}

pub fn candidate_handoff_persisted(
    receipt: Option<&MarketingCandidateReceipt>,
    held: Option<&CandidateHandoff>,
    candidate_id: &str,
    detail: Option<&MarketingCandidateDetail>,
) -> bool {
    match (receipt, held, detail) {
        (Some(receipt), Some(held), Some(detail)) => {
            candidate_handoff_receipt_matches_held(receipt, candidate_id, held)
                && candidate_handoff_readback_matches(receipt, detail)
        }
        _ => false,
    }
}

pub fn candidate_handoff_persisted_lead(
    detail: &MarketingCandidateDetail,
) -> Option<String> {
    match &detail.candidate.crm_lead_id {
        Some(value)
            if detail.candidate.status == "handed_off"
                && !value.is_empty()
                && value.chars().count() <= 200 =>
        {
            Some(value.clone())
        }
        _ => None,
    }
}

pub fn candidate_handoff_result_lead(
    receipt: Option<&MarketingCandidateReceipt>,
    held: Option<&CandidateHandoff>,
    candidate_id: &str,
    detail: Option<&MarketingCandidateDetail>,
) -> Option<String> {
    let lead = candidate_handoff_persisted_lead(detail?)?;
    if receipt.is_none() && held.is_none() {
        return Some(lead);
    }
    candidate_handoff_persisted(receipt, held, candidate_id, detail).then_some(lead)
}

pub fn candidate_handoff_tracked_result_lead(
    receipt: Option<&MarketingCandidateReceipt>,
    held: Option<&CandidateHandoff>,
    candidate_id: &str,
    detail: Option<&MarketingCandidateDetail>,
    error: Option<&CrmError>,
) -> Option<String> {
    if candidate_engagement_revoked(error) {
        return None;
    }
    candidate_handoff_result_lead(receipt, held, candidate_id, detail)
}

pub fn candidate_engagement_revoked(error: Option<&CrmError>) -> bool {
    matches!(
        error,
        Some(CrmError::Unauthorized | CrmError::Denied(_) | CrmError::NotFound)
    )
}

pub fn candidate_engagement_access(
    company_id: String,
    detail: Option<&MarketingCandidateDetail>,
    error: Option<&CrmError>,
) -> erpx_marketing_product_ui::EngagementAccess {
    let revoked = candidate_engagement_revoked(error);
    erpx_marketing_product_ui::EngagementAccess {
        can_read: detail.is_some() || revoked,
        can_write: !revoked && detail.is_some_and(|held| held.can_write == Some(true)),
        company_id,
    }
}

pub fn candidate_cost_link(
    port: Option<erpx_marketing_product_ui::CostPort>,
    campaign_id: Option<String>,
) -> (
    Option<erpx_marketing_product_ui::CostPort>,
    Option<String>,
) {
    let valid = campaign_id.as_ref().is_some_and(|held| {
        !held.trim().is_empty()
            && held.trim() == held.as_str()
            && held.chars().count() <= 200
            && !held.chars().any(char::is_control)
    });
    match (port, campaign_id) {
        (Some(port), Some(campaign_id)) if valid => (Some(port), Some(campaign_id)),
        _ => (None, None),
    }
}

const REASSIGN_MANAGER_BLOCKED: &str =
    "Only a sales manager can change ownership. Ask a sales manager to reassign this lead.";
const REASSIGN_UNKNOWN_BLOCKED: &str =
    "Reassignment availability is unknown — reload the record before changing ownership.";
const REASSIGN_VERSIONS_BLOCKED: &str =
    "Record version is unavailable — reload the record before changing ownership.";
const REASSIGN_RECIPIENTS_BLOCKED: &str =
    "No eligible salesperson is available — reload the record before changing ownership.";
const NONCE_BLOCKED_REASSIGN: &str =
    "A secure reference could not be created, so no reassignment was recorded. Try again.";

pub fn reassign_block(opp: &Opportunity) -> Option<String> {
    if opp.status == "disqualified" {
        return Some("A disqualified lead cannot be reassigned.".to_owned());
    }
    if opp.stage == "won" {
        return Some("A won opportunity cannot be reassigned.".to_owned());
    }
    match opp.can_manage {
        Some(true) => {}
        Some(false) => return Some(REASSIGN_MANAGER_BLOCKED.to_owned()),
        None => return Some(REASSIGN_UNKNOWN_BLOCKED.to_owned()),
    }
    if !opp.lead_version.is_some_and(|version| version >= 1) {
        return Some(REASSIGN_VERSIONS_BLOCKED.to_owned());
    }
    if opp.recipients.is_empty() {
        return Some(REASSIGN_RECIPIENTS_BLOCKED.to_owned());
    }
    None
}

pub fn build_reassign(
    opp: &Opportunity,
    owner_id: &str,
    due_date: &str,
    reason: &str,
) -> Result<LeadReassign, String> {
    if let Some(note) = reassign_block(opp) {
        return Err(note);
    }
    let owner = owner_id.trim();
    if !opp.recipients.iter().any(|item| item.id == owner) {
        return Err("Choose an eligible salesperson.".to_owned());
    }
    let due = due_date.trim();
    if !valid_activity_date(due) {
        return Err("Use a valid follow-up due date.".to_owned());
    }
    let trimmed = reason.trim();
    if !bounded_text(trimmed, 3, 2_000) {
        return Err("Add a reason of at least 3 characters before changing ownership.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_REASSIGN.to_owned())?;
    Ok(LeadReassign {
        owner_id: owner.to_owned(),
        due_date: due.to_owned(),
        expected_version: opp.lead_version.unwrap_or_default(),
        reason: trimmed.to_owned(),
        intent,
    })
}

const DISQUALIFY_OWNER_BLOCKED: &str =
    "Only the assigned salesperson can disqualify this lead.";
const DISQUALIFY_UNKNOWN_BLOCKED: &str =
    "Disqualify availability is unknown — reload the record before disqualifying this lead.";
const DISQUALIFY_VERSIONS_BLOCKED: &str =
    "Record version is unavailable — reload the record before disqualifying this lead.";
const NONCE_BLOCKED_DISQUALIFY: &str =
    "A secure reference could not be created, so no disqualification was recorded. Try again.";

pub fn disqualify_block(opp: &Opportunity) -> Option<String> {
    if opp.status != "open" {
        return Some("Only an open lead can be disqualified.".to_owned());
    }
    match opp.can_act {
        Some(true) => {}
        Some(false) => return Some(DISQUALIFY_OWNER_BLOCKED.to_owned()),
        None => return Some(DISQUALIFY_UNKNOWN_BLOCKED.to_owned()),
    }
    if !opp.lead_version.is_some_and(|version| version >= 1) {
        return Some(DISQUALIFY_VERSIONS_BLOCKED.to_owned());
    }
    None
}

pub fn build_disqualify(opp: &Opportunity, reason: &str) -> Result<LeadStateChange, String> {
    if let Some(note) = disqualify_block(opp) {
        return Err(note);
    }
    let trimmed = reason.trim();
    if !bounded_text(trimmed, 3, 2_000) {
        return Err("Add a reason of at least 3 characters before disqualifying this lead.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_DISQUALIFY.to_owned())?;
    Ok(LeadStateChange {
        action: "disqualify".to_owned(),
        expected_version: opp.lead_version.unwrap_or_default(),
        reason: trimmed.to_owned(),
        intent,
    })
}

const REOPEN_MANAGER_BLOCKED: &str = "Reopening a lead needs manager approval access.";
const REOPEN_UNKNOWN_BLOCKED: &str =
    "Reopen availability is unknown — reload the record before reopening this lead.";
const REOPEN_VERSIONS_BLOCKED: &str =
    "Record version is unavailable — reload the record before reopening this lead.";
const NONCE_BLOCKED_REOPEN: &str =
    "A secure reference could not be created, so no reopen was recorded. Try again.";

pub fn reopen_block(opp: &Opportunity) -> Option<String> {
    if opp.status != "disqualified" {
        return Some("Only a disqualified lead can be reopened.".to_owned());
    }
    match opp.can_manage {
        Some(true) => {}
        Some(false) => return Some(REOPEN_MANAGER_BLOCKED.to_owned()),
        None => return Some(REOPEN_UNKNOWN_BLOCKED.to_owned()),
    }
    if !opp.lead_version.is_some_and(|version| version >= 1) {
        return Some(REOPEN_VERSIONS_BLOCKED.to_owned());
    }
    None
}

pub fn build_reopen(opp: &Opportunity, reason: &str) -> Result<LeadStateChange, String> {
    if let Some(note) = reopen_block(opp) {
        return Err(note);
    }
    let trimmed = reason.trim();
    if !bounded_text(trimmed, 3, 2_000) {
        return Err("Add a reason of at least 3 characters before reopening this lead.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_REOPEN.to_owned())?;
    Ok(LeadStateChange {
        action: "reopen".to_owned(),
        expected_version: opp.lead_version.unwrap_or_default(),
        reason: trimmed.to_owned(),
        intent,
    })
}

const NONCE_BLOCKED_CAPTURE: &str =
    "A secure reference could not be created, so no lead was captured. Try again.";
const CAPTURE_ROLE_BLOCKED: &str =
    "Capturing leads is not available for your role. Ask a sales manager if you need access.";
const CAPTURE_UNKNOWN_BLOCKED: &str =
    "Capture availability is unknown — reload the leads before capturing a new lead.";

pub fn capture_block(ctx: &CaptureContext) -> Option<String> {
    match ctx.can_create {
        Some(true) => None,
        Some(false) => Some(CAPTURE_ROLE_BLOCKED.to_owned()),
        None => Some(CAPTURE_UNKNOWN_BLOCKED.to_owned()),
    }
}

pub fn campaign_label(campaign: &CaptureCampaign) -> String {
    join_bits(&[&campaign.code, &campaign.name])
}

fn bounded_text(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.trim().encode_utf16().count())
}

pub fn capture_accounts(ids: &Identities) -> Vec<IdentityAccount> {
    ids.accounts.clone()
}

pub fn capture_contacts(ids: &Identities, account_id: &str) -> Vec<IdentityContact> {
    let account = account_id.trim();
    ids.contacts
        .iter()
        .filter(|contact| contact.account_id == account)
        .cloned()
        .collect()
}

pub fn build_lead_create(
    ctx: &CaptureContext,
    branch_id: &str,
    title: &str,
    contact_name: &str,
    contact_detail: &str,
    source: &str,
    source_evidence: &str,
    campaign_id: &str,
    brief: &str,
    due_date: &str,
) -> Result<LeadCreate, String> {
    build_lead_create_linked(
        ctx,
        None,
        branch_id,
        title,
        contact_name,
        contact_detail,
        source,
        source_evidence,
        campaign_id,
        "",
        "",
        brief,
        due_date,
    )
}

pub fn build_lead_create_linked(
    ctx: &CaptureContext,
    ids: Option<&Identities>,
    branch_id: &str,
    title: &str,
    contact_name: &str,
    contact_detail: &str,
    source: &str,
    source_evidence: &str,
    campaign_id: &str,
    account_id: &str,
    contact_id: &str,
    brief: &str,
    due_date: &str,
) -> Result<LeadCreate, String> {
    if let Some(note) = capture_block(ctx) {
        return Err(note);
    }
    let branch = branch_id.trim();
    if !ctx.branches.iter().any(|item| item.id == branch) {
        return Err("Choose a branch for this lead.".to_owned());
    }
    if !bounded_text(title, 3, 160) {
        return Err("Use a title of 3 to 160 characters.".to_owned());
    }
    if !bounded_text(contact_name, 2, 160) {
        return Err("Use a contact name of 2 to 160 characters.".to_owned());
    }
    if !bounded_text(contact_detail, 3, 2_000) {
        return Err("Use contact details of 3 to 2,000 characters.".to_owned());
    }
    if !bounded_text(source, 3, 2_000) {
        return Err("Use a source of 3 to 2,000 characters.".to_owned());
    }
    let evidence = source_evidence.trim();
    let evidence = if evidence.is_empty() {
        None
    } else if bounded_text(evidence, 3, 2_000) {
        Some(evidence.to_owned())
    } else {
        return Err("Use source evidence of 3 to 2,000 characters.".to_owned());
    };
    let campaign = campaign_id.trim();
    let campaign = if campaign.is_empty() {
        None
    } else if ctx.campaigns.iter().any(|item| item.id == campaign) {
        Some(campaign.to_owned())
    } else {
        return Err("Choose a campaign from the list, or no campaign.".to_owned());
    };
    let account = account_id.trim();
    let contact = contact_id.trim();
    if !contact.is_empty() && account.is_empty() {
        return Err("Select the account for this contact.".to_owned());
    }
    if !account.is_empty() {
        let Some(found) = ids else {
            return Err(
                "Existing accounts are unavailable — reload the leads before linking this account."
                    .to_owned(),
            );
        };
        if !found.accounts.iter().any(|item| item.id == account) {
            return Err("Choose an existing account from the list, or no account.".to_owned());
        }
        if !contact.is_empty()
            && !found
                .contacts
                .iter()
                .any(|item| item.id == contact && item.account_id == account)
        {
            return Err(
                "Choose a contact in this account, or create a contact in this account."
                    .to_owned(),
            );
        }
    }
    if !bounded_text(brief, 3, 2_000) {
        return Err("Use a brief of 3 to 2,000 characters.".to_owned());
    }
    let due = due_date.trim();
    if !valid_activity_date(due) {
        return Err("Use a valid follow-up due date.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_CAPTURE.to_owned())?;
    Ok(LeadCreate {
        branch_id: branch.to_owned(),
        title: title.trim().to_owned(),
        contact_name: contact_name.trim().to_owned(),
        contact_detail: contact_detail.trim().to_owned(),
        source: source.trim().to_owned(),
        source_evidence: evidence,
        campaign_id: campaign,
        account_id: if account.is_empty() {
            None
        } else {
            Some(account.to_owned())
        },
        contact_id: if contact.is_empty() {
            None
        } else {
            Some(contact.to_owned())
        },
        brief: brief.trim().to_owned(),
        due_date: due.to_owned(),
        intent,
    })
}

pub const ACTIVITY_TYPES: [&str; 4] = ["call", "email", "meeting", "task"];

pub fn activity_type_label(kind: &str) -> String {
    match kind {
        "call" => "Call".to_owned(),
        "email" => "Email".to_owned(),
        "meeting" => "Meeting".to_owned(),
        "task" => "Task".to_owned(),
        other => other.to_owned(),
    }
}

fn mint() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(nonce)
    } else {
        None
    }
}

pub fn build_activity_create(
    context: &ActivityContext,
    activity_type: &str,
    subject: &str,
    details: &str,
    owner_id: &str,
    due_date: &str,
) -> Result<ActivityCreate, String> {
    if !context.can_create {
        return Err(
            "Creating activities is not available for your role or this lead's state."
                .to_owned(),
        );
    }
    let expected_version = context.lead_version.unwrap_or_default();
    if expected_version < 1 {
        return Err(
            "Record versions are unavailable — reload the record before creating an activity."
                .to_owned(),
        );
    }
    if !ACTIVITY_TYPES.contains(&activity_type) {
        return Err("Choose a call, email, meeting or task activity.".to_owned());
    }
    let owner = owner_id.trim();
    if owner.is_empty() || !context.recipients.iter().any(|item| item.id == owner) {
        return Err("Choose an eligible owner.".to_owned());
    }
    let subject_len = subject.trim().chars().count();
    if !(3..=200).contains(&subject_len) {
        return Err("Use a subject of 3 to 200 characters.".to_owned());
    }
    let details_len = details.trim().chars().count();
    if !(3..=2_000).contains(&details_len) {
        return Err("Use details of 3 to 2,000 characters.".to_owned());
    }
    if !valid_activity_date(due_date) {
        return Err("Use a valid due date.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_ACTIVITY.to_owned())?;
    Ok(ActivityCreate {
        lead_id: context.lead_id.clone(),
        expected_version,
        activity_type: activity_type.to_owned(),
        subject: subject.trim().to_owned(),
        details: details.trim().to_owned(),
        owner_id: owner.to_owned(),
        due_date: due_date.to_owned(),
        intent,
    })
}

const NONCE_BLOCKED_ACTIVITY_CHANGE: &str =
    "A secure reference could not be created, so no change was recorded. Try again.";
const ACTIVITY_VERSIONS_BLOCKED: &str =
    "Record version is unavailable — reload the activity before changing it.";
const ACTIVITY_ACCESS_UNKNOWN: &str =
    "Change availability is unknown — reload the activity before changing it.";
const COMPLETE_BLOCKED: &str = "Only the assigned salesperson can complete this activity.";
const CANCEL_BLOCKED: &str =
    "Only the activity owner or a sales manager can cancel this activity.";
const REASSIGN_BLOCKED: &str =
    "Only a sales manager can reassign this activity to another salesperson.";
const REASSIGN_NO_RECIPIENT: &str =
    "No other eligible salesperson is available for this lead right now.";

pub fn activity_change_actions(ctx: &ActivityChangeContext) -> Vec<StageAction> {
    if ctx.status != "open" {
        return Vec::new();
    }
    let version_ok = ctx.version.is_some_and(|version| version >= 1);
    let version_note = if version_ok {
        String::new()
    } else {
        ACTIVITY_VERSIONS_BLOCKED.to_owned()
    };
    let act = |action: &str, label: &str, target: &str, flag: Option<bool>, denied: &str| {
        StageAction {
            action: action.to_owned(),
            label: label.to_owned(),
            target: target.to_owned(),
            ready: flag == Some(true) && version_ok,
            blocked: if flag == Some(false) {
                denied.to_owned()
            } else if flag.is_none() {
                ACTIVITY_ACCESS_UNKNOWN.to_owned()
            } else {
                version_note.clone()
            },
        }
    };
    let can_cancel = match (ctx.can_manage, ctx.can_complete) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    };
    vec![
        act(
            "complete",
            "Complete activity",
            "completed",
            ctx.can_complete,
            COMPLETE_BLOCKED,
        ),
        act(
            "cancel",
            "Cancel activity",
            "cancelled",
            can_cancel,
            CANCEL_BLOCKED,
        ),
    ]
}

pub fn activity_reassign_action(ctx: &ActivityReassignContext) -> StageAction {
    if ctx.status != "open" {
        return StageAction {
            action: "reassign".to_owned(),
            label: "Reassign activity".to_owned(),
            target: "open".to_owned(),
            ready: false,
            blocked: "This activity can no longer be changed.".to_owned(),
        };
    }
    let version_ok = ctx.version.is_some_and(|version| version >= 1);
    let ready = ctx.can_manage == Some(true) && version_ok && !ctx.recipients.is_empty();
    let blocked = if ready {
        String::new()
    } else if ctx.can_manage == Some(false) {
        REASSIGN_BLOCKED.to_owned()
    } else if ctx.can_manage.is_none() {
        ACTIVITY_ACCESS_UNKNOWN.to_owned()
    } else if !version_ok {
        ACTIVITY_VERSIONS_BLOCKED.to_owned()
    } else {
        REASSIGN_NO_RECIPIENT.to_owned()
    };
    StageAction {
        action: "reassign".to_owned(),
        label: "Reassign activity".to_owned(),
        target: "open".to_owned(),
        ready,
        blocked,
    }
}

pub fn build_activity_change(
    ctx: &ActivityChangeContext,
    action: &str,
    reason: &str,
) -> Result<ActivityChange, String> {
    let found = activity_change_actions(ctx)
        .into_iter()
        .find(|item| item.action == action)
        .ok_or_else(|| "This activity can no longer be changed.".to_owned())?;
    if !found.ready {
        return Err(found.blocked);
    }
    let reason_len = reason.trim().chars().count();
    if !(3..=2_000).contains(&reason_len) {
        return Err("Use a reason of 3 to 2,000 characters.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_ACTIVITY_CHANGE.to_owned())?;
    Ok(ActivityChange {
        action: action.to_owned(),
        expected_version: ctx.version.unwrap_or_default(),
        reason: reason.trim().to_owned(),
        intent,
    })
}

pub fn build_activity_reassign(
    ctx: &ActivityReassignContext,
    owner_id: &str,
    due_date: &str,
    reason: &str,
) -> Result<ActivityReassign, String> {
    let found = activity_reassign_action(ctx);
    if !found.ready {
        return Err(found.blocked);
    }
    let owner = owner_id.trim();
    if owner.is_empty() || !ctx.recipients.iter().any(|row| row.id == owner) {
        return Err("Choose an eligible salesperson for this activity.".to_owned());
    }
    let due = due_date.trim();
    if !valid_activity_date(due) {
        return Err("Choose a valid due date for this activity.".to_owned());
    }
    let reason_len = reason.trim().chars().count();
    if !(3..=2_000).contains(&reason_len) {
        return Err("Use a reason of 3 to 2,000 characters.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_ACTIVITY_CHANGE.to_owned())?;
    Ok(ActivityReassign {
        expected_version: ctx.version.unwrap_or_default(),
        owner_id: owner.to_owned(),
        due_date: due.to_owned(),
        reason: reason.trim().to_owned(),
        intent,
    })
}

const IDENTITY_CREATE_ROLE_BLOCKED: &str =
    "Creating prospect identities is not available for your role. Ask a sales manager if you need access.";
const IDENTITY_CREATE_UNKNOWN_BLOCKED: &str =
    "Create availability is unknown — reload the identities before creating a record.";
const IDENTITY_REVIEW_ROLE_BLOCKED: &str =
    "Only a reviewer can link a Finance customer. Ask a reviewer to confirm this link.";
const IDENTITY_REVIEW_UNKNOWN_BLOCKED: &str =
    "Review availability is unknown — reload the identities before confirming a link.";
const IDENTITY_GUEST_ROLE_BLOCKED: &str =
    "Reviewing hotel guest links is not available for your role. Ask a reviewer with hotel history access.";
const IDENTITY_GUEST_UNKNOWN_BLOCKED: &str =
    "Guest review availability is unknown — reload the identities before reviewing a guest link.";
const IDENTITY_VERSIONS_BLOCKED: &str =
    "Record version is unavailable — reload the identities before confirming this change.";
const NONCE_BLOCKED_IDENTITY: &str =
    "A secure reference could not be created, so no identity change was recorded. Try again.";

pub fn identity_create_block(ids: &Identities) -> Option<String> {
    match ids.can_create {
        Some(true) => None,
        Some(false) => Some(IDENTITY_CREATE_ROLE_BLOCKED.to_owned()),
        None => Some(IDENTITY_CREATE_UNKNOWN_BLOCKED.to_owned()),
    }
}

pub fn identity_review_block(ids: &Identities) -> Option<String> {
    match ids.can_review {
        Some(true) => None,
        Some(false) => Some(IDENTITY_REVIEW_ROLE_BLOCKED.to_owned()),
        None => Some(IDENTITY_REVIEW_UNKNOWN_BLOCKED.to_owned()),
    }
}

pub fn identity_guest_block(ids: &Identities) -> Option<String> {
    match ids.can_guest_review {
        Some(true) => None,
        Some(false) => Some(IDENTITY_GUEST_ROLE_BLOCKED.to_owned()),
        None => Some(IDENTITY_GUEST_UNKNOWN_BLOCKED.to_owned()),
    }
}

pub fn unlinked_accounts(ids: &Identities) -> Vec<IdentityAccount> {
    ids.accounts
        .iter()
        .filter(|account| account.finance_party_id.is_none())
        .cloned()
        .collect()
}

pub fn identity_account_name(ids: &Identities, account_id: &str) -> String {
    ids.accounts
        .iter()
        .find(|account| account.id == account_id)
        .map(|account| account.name.clone())
        .unwrap_or_else(|| "Account unavailable".to_owned())
}

pub fn guest_link_label(ids: &Identities, link: &IdentityGuestLink) -> String {
    let contact = ids
        .contacts
        .iter()
        .find(|contact| contact.id == link.contact_id)
        .map(|contact| contact.name.as_str())
        .unwrap_or("Contact");
    join_bits(&[
        contact,
        link.property_name.as_deref().unwrap_or(""),
        &link.sharing_state,
    ])
}

pub fn account_row(account: &IdentityAccount) -> Row {
    let kind = match account.kind.as_str() {
        "business" => "Business",
        "individual" => "Individual",
        other => other,
    };
    let link = account
        .finance_customer_name
        .as_deref()
        .unwrap_or("Prospect");
    Row {
        id: account.id.clone(),
        title: account.name.clone(),
        sub: join_bits(&[kind, link]),
        amount: String::new(),
    }
}

pub fn contact_row(ids: &Identities, contact: &IdentityContact) -> Row {
    Row {
        id: contact.id.clone(),
        title: contact.name.clone(),
        sub: join_bits(&[
            &identity_account_name(ids, &contact.account_id),
            contact.detail.as_deref().unwrap_or(""),
        ]),
        amount: String::new(),
    }
}

pub fn build_identity_account(
    ids: &Identities,
    kind: &str,
    name: &str,
) -> Result<IdentityAccountCreate, String> {
    if let Some(note) = identity_create_block(ids) {
        return Err(note);
    }
    let kind = kind.trim();
    if !matches!(kind, "business" | "individual") {
        return Err("Choose a business or individual account kind.".to_owned());
    }
    if !bounded_text(name, 2, 160) {
        return Err("Use an account name of 2 to 160 characters.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_IDENTITY.to_owned())?;
    Ok(IdentityAccountCreate {
        kind: kind.to_owned(),
        name: name.trim().to_owned(),
        intent,
    })
}

pub fn build_identity_contact(
    ids: &Identities,
    account_id: &str,
    name: &str,
    detail: &str,
) -> Result<IdentityContactCreate, String> {
    if let Some(note) = identity_create_block(ids) {
        return Err(note);
    }
    let account = account_id.trim();
    if !ids.accounts.iter().any(|item| item.id == account) {
        return Err("Choose a prospect account.".to_owned());
    }
    if !bounded_text(name, 2, 160) {
        return Err("Use a contact name of 2 to 160 characters.".to_owned());
    }
    if !bounded_text(detail, 3, 2_000) {
        return Err("Use contact details of 3 to 2,000 characters.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_IDENTITY.to_owned())?;
    Ok(IdentityContactCreate {
        account_id: account.to_owned(),
        name: name.trim().to_owned(),
        detail: detail.trim().to_owned(),
        intent,
    })
}

pub fn build_identity_link_finance(
    ids: &Identities,
    account_id: &str,
    customer_id: &str,
    evidence: &str,
) -> Result<IdentityLinkFinance, String> {
    if let Some(note) = identity_review_block(ids) {
        return Err(note);
    }
    let account = ids
        .accounts
        .iter()
        .find(|item| item.id == account_id.trim())
        .ok_or_else(|| "Choose a prospect account.".to_owned())?;
    if account.finance_party_id.is_some() {
        return Err("This prospect is already linked to a Finance customer.".to_owned());
    }
    let version = account.version.unwrap_or_default();
    if version < 1 {
        return Err(IDENTITY_VERSIONS_BLOCKED.to_owned());
    }
    let customer = customer_id.trim();
    if !ids.customers.iter().any(|item| item.id == customer) {
        return Err("Choose a verified Finance customer.".to_owned());
    }
    if !(3..=2_000).contains(&evidence.trim().chars().count()) {
        return Err("Add review evidence of at least 3 characters before confirming the link.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_IDENTITY.to_owned())?;
    Ok(IdentityLinkFinance {
        account_id: account.id.clone(),
        customer_id: customer.to_owned(),
        expected_version: version,
        evidence: evidence.trim().to_owned(),
        intent,
    })
}

pub fn build_identity_guest_link(
    ids: &Identities,
    contact_id: &str,
    guest_id: &str,
    property_id: &str,
    evidence: &str,
    sharing_evidence: &str,
) -> Result<IdentityLinkGuest, String> {
    if let Some(note) = identity_guest_block(ids) {
        return Err(note);
    }
    let contact = contact_id.trim();
    if !ids.contacts.iter().any(|item| item.id == contact) {
        return Err("Choose a contact.".to_owned());
    }
    if !valid_close_reference(guest_id) || !valid_close_reference(property_id) {
        return Err("Enter the hotel guest and property references.".to_owned());
    }
    if !bounded_text(evidence, 3, 2_000) {
        return Err("Add identity review evidence of at least 3 characters.".to_owned());
    }
    let sharing = sharing_evidence.trim();
    let sharing_evidence = if sharing.is_empty() {
        None
    } else if bounded_text(sharing, 3, 2_000) {
        Some(sharing.to_owned())
    } else {
        return Err("Use guest authorization evidence of 3 to 2,000 characters.".to_owned());
    };
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_IDENTITY.to_owned())?;
    Ok(IdentityLinkGuest {
        contact_id: contact.to_owned(),
        guest_id: guest_id.trim().to_owned(),
        property_id: property_id.trim().to_owned(),
        evidence: evidence.trim().to_owned(),
        sharing_evidence,
        intent,
    })
}

pub fn build_identity_guest_sharing(
    ids: &Identities,
    link_id: &str,
    state: &str,
    evidence: &str,
) -> Result<IdentityGuestSharing, String> {
    if let Some(note) = identity_guest_block(ids) {
        return Err(note);
    }
    let link = ids
        .guest_links
        .iter()
        .find(|item| item.id == link_id.trim())
        .ok_or_else(|| "Choose a guest link.".to_owned())?;
    let version = link.version.unwrap_or_default();
    if version < 1 {
        return Err(IDENTITY_VERSIONS_BLOCKED.to_owned());
    }
    let state = state.trim();
    if !matches!(state, "granted" | "revoked") {
        return Err("Choose granted or revoked sharing.".to_owned());
    }
    if !bounded_text(evidence, 3, 2_000) {
        return Err("Add sharing evidence of at least 3 characters.".to_owned());
    }
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_IDENTITY.to_owned())?;
    Ok(IdentityGuestSharing {
        link_id: link.id.clone(),
        expected_version: version,
        state: state.to_owned(),
        evidence: evidence.trim().to_owned(),
        intent,
    })
}

const HISTORY_SHARING_BLOCKED: &str =
    "Hotel service history needs granted guest sharing for this link. Authorize sharing before requesting history.";
const HISTORY_CONTACT_BLOCKED: &str =
    "This guest link has no usable contact reference — reload the identities before requesting history.";

pub fn guest_history_block(link: &IdentityGuestLink) -> Option<String> {
    if link.sharing_state.trim() != "granted" {
        return Some(HISTORY_SHARING_BLOCKED.to_owned());
    }
    if !valid_guest_contact_id(&link.contact_id) {
        return Some(HISTORY_CONTACT_BLOCKED.to_owned());
    }
    None
}

const LEAD_GUEST_MANAGER_BLOCKED: &str =
    "Reviewing PMS guest links is not available for your role. Ask a sales manager to confirm this link.";
const LEAD_GUEST_UNKNOWN_BLOCKED: &str =
    "Guest review availability is unknown — reload the lead before reviewing a guest link.";
const LEAD_GUEST_CONTACT_BLOCKED: &str =
    "This lead has no usable contact reference — reload the lead before reviewing a guest link.";
const LEAD_GUEST_CANDIDATES_BLOCKED: &str =
    "No PMS guest is available to link to this lead's contact.";

pub fn lead_guest_link_block(ctx: &LeadGuestContext) -> Option<String> {
    match ctx.can_manage {
        Some(true) => {}
        Some(false) => return Some(LEAD_GUEST_MANAGER_BLOCKED.to_owned()),
        None => return Some(LEAD_GUEST_UNKNOWN_BLOCKED.to_owned()),
    }
    if !ctx
        .contact_id
        .as_deref()
        .is_some_and(valid_guest_contact_id)
    {
        return Some(LEAD_GUEST_CONTACT_BLOCKED.to_owned());
    }
    if ctx.candidates.is_empty() {
        return Some(LEAD_GUEST_CANDIDATES_BLOCKED.to_owned());
    }
    None
}

pub fn guest_candidate_label(candidate: &LeadGuestCandidate) -> String {
    let name = if candidate.name.trim().is_empty() {
        candidate.id.as_str()
    } else {
        candidate.name.as_str()
    };
    join_bits(&[name, &candidate.property_name])
}

pub fn build_lead_guest_link(
    ctx: &LeadGuestContext,
    guest_id: &str,
    evidence: &str,
    sharing_evidence: &str,
) -> Result<IdentityLinkGuest, String> {
    if let Some(note) = lead_guest_link_block(ctx) {
        return Err(note);
    }
    let candidate = ctx
        .candidates
        .iter()
        .find(|item| item.id == guest_id.trim())
        .ok_or_else(|| "Choose a PMS guest from the list.".to_owned())?;
    if !bounded_text(evidence, 3, 2_000) {
        return Err("Add identity review evidence of at least 3 characters.".to_owned());
    }
    let sharing = sharing_evidence.trim();
    let sharing_evidence = if sharing.is_empty() {
        None
    } else if bounded_text(sharing, 3, 2_000) {
        Some(sharing.to_owned())
    } else {
        return Err("Use guest authorization evidence of 3 to 2,000 characters.".to_owned());
    };
    let intent = mint().ok_or_else(|| NONCE_BLOCKED_IDENTITY.to_owned())?;
    Ok(IdentityLinkGuest {
        contact_id: ctx.contact_id.as_deref().unwrap_or_default().trim().to_owned(),
        guest_id: candidate.id.clone(),
        property_id: candidate.property_id.clone(),
        evidence: evidence.trim().to_owned(),
        sharing_evidence,
        intent,
    })
}

fn stay_property_name(ids: &Identities, property_id: &str) -> String {
    ids.guest_links
        .iter()
        .find(|link| link.property_id == property_id)
        .and_then(|link| link.property_name.as_deref())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| "Hotel property".to_owned())
}

pub fn stay_row(ids: &Identities, stay: &GuestStay) -> Row {
    let state = stay
        .stay_state
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .or_else(|| stay.reservation_state.as_deref().filter(|text| !text.trim().is_empty()))
        .unwrap_or("");
    let arrival = stay.arrival.as_deref().unwrap_or("");
    let departure = stay
        .departure
        .as_deref()
        .map(|date| format!("Departure {date}"))
        .unwrap_or_default();
    Row {
        id: format!(
            "{}:{}:{}",
            stay.property_id,
            stay.reservation_id,
            stay.stay_id.as_deref().unwrap_or("")
        ),
        title: stay_property_name(ids, &stay.property_id),
        sub: join_bits(&[state, &departure]),
        amount: arrival.to_owned(),
    }
}

pub fn guest_stay_rows(ids: &Identities, history: &GuestHistory) -> Vec<Row> {
    history.stays.iter().map(|stay| stay_row(ids, stay)).collect()
}

fn guest_history_state(
    result: Option<&Result<Option<GuestHistory>, CrmError>>,
    contact_id: &str,
) -> (Option<GuestHistory>, Option<CrmError>) {
    match result {
        None => (None, None),
        Some(Ok(Some(found))) if found.contact_id == contact_id => (Some(found.clone()), None),
        Some(Ok(Some(_))) => (
            None,
            Some(CrmError::Unavailable(
                "The guest history response did not match this contact. Reload the identities."
                    .to_owned(),
            )),
        ),
        Some(Ok(None)) => (None, None),
        Some(Err(error)) => (None, Some(error.clone())),
    }
}

const ATTACHMENT_COMPANY_BLOCKED: &str =
    "Your company scope is not known yet — reload the workspace before checking file access.";
const ATTACHMENT_USER_BLOCKED: &str =
    "Your user is not known yet — sign in again before checking file access.";

fn attachment_optional_id(value: &str) -> Result<Option<String>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if !valid_case_event_id(value) {
        return Err("One of the file-access filters is not valid.".to_owned());
    }
    Ok(Some(value.to_owned()))
}

pub fn attachment_home_block(company_id: &str, user_id: &str) -> Option<String> {
    if !valid_case_event_id(company_id.trim()) {
        return Some(ATTACHMENT_COMPANY_BLOCKED.to_owned());
    }
    if !valid_case_event_id(user_id.trim()) {
        return Some(ATTACHMENT_USER_BLOCKED.to_owned());
    }
    None
}

fn attachment_company(company_id: &str) -> Result<String, String> {
    let company_id = company_id.trim();
    if !valid_case_event_id(company_id) {
        return Err(ATTACHMENT_COMPANY_BLOCKED.to_owned());
    }
    Ok(company_id.to_owned())
}

pub fn build_attachment_account_query(
    company_id: &str,
    user_id: &str,
    target_id: &str,
    branch_id: &str,
    department_id: &str,
) -> Result<AttachmentAccountQuery, String> {
    let user_id = user_id.trim();
    if !valid_case_event_id(user_id) {
        return Err(ATTACHMENT_USER_BLOCKED.to_owned());
    }
    let target_id = target_id.trim();
    if !valid_case_event_id(target_id) {
        return Err("Enter one valid CRM account to check its file access.".to_owned());
    }
    Ok(AttachmentAccountQuery {
        target_id: target_id.to_owned(),
        company_id: attachment_company(company_id)?,
        branch_id: attachment_optional_id(branch_id)?,
        user_id: user_id.to_owned(),
        department_id: attachment_optional_id(department_id)?,
    })
}

pub fn build_attachment_opportunity_query(
    company_id: &str,
    target_id: &str,
    branch_id: &str,
    department_id: &str,
) -> Result<AttachmentOpportunityQuery, String> {
    let target_id = target_id.trim();
    if !valid_case_event_id(target_id) {
        return Err("Enter one valid opportunity to check its file access.".to_owned());
    }
    Ok(AttachmentOpportunityQuery {
        target_id: target_id.to_owned(),
        company_id: attachment_company(company_id)?,
        branch_id: attachment_optional_id(branch_id)?,
        department_id: attachment_optional_id(department_id)?,
    })
}

pub fn attachment_account_block(policy: Option<&AttachmentAccountPolicy>) -> Option<String> {
    match policy {
        Some(_) => None,
        None => Some(
            "CRM account not found in this Sales scope — files cannot be attached to it here."
                .to_owned(),
        ),
    }
}

pub fn attachment_opportunity_block(
    policy: Option<&AttachmentOpportunityPolicy>,
    user_id: &str,
) -> Option<String> {
    match policy {
        None => Some(
            "Opportunity not found in this Sales scope — files cannot be attached to it here."
                .to_owned(),
        ),
        Some(_) if !valid_case_event_id(user_id.trim()) => {
            Some(ATTACHMENT_USER_BLOCKED.to_owned())
        }
        Some(found) if found.owner_eligible && found.owner_id == user_id.trim() => None,
        Some(_) => Some(
            "Only the current eligible salesperson can manage opportunity files — files for this opportunity are read-only here."
                .to_owned(),
        ),
    }
}

pub fn attachment_account_row(
    query: &AttachmentAccountQuery,
    policy: &AttachmentAccountPolicy,
) -> Row {
    Row {
        id: query.target_id.clone(),
        title: "Account file access".to_owned(),
        sub: format!(
            "In your Sales scope · version {}",
            policy.version
        ),
        amount: String::new(),
    }
}

pub fn attachment_opportunity_row(
    query: &AttachmentOpportunityQuery,
    policy: &AttachmentOpportunityPolicy,
) -> Row {
    Row {
        id: query.target_id.clone(),
        title: "Opportunity file access".to_owned(),
        sub: join_bits(&[
            &policy.branch_id,
            policy.department_id.as_deref().unwrap_or(""),
            if policy.owner_eligible {
                "Owner eligible"
            } else {
                "Owner not eligible"
            },
            &format!("version {}", policy.version),
        ]),
        amount: String::new(),
    }
}

pub fn report_count_text(value: i64) -> String {
    if value < 0 {
        format!("-{}", grouped(u128::from(value.unsigned_abs())))
    } else {
        grouped(u128::from(value as u64))
    }
}

pub fn report_value_text(metric: &ReportMetric) -> String {
    match metric.value {
        ReportValue::None => "—".to_owned(),
        ReportValue::Int(value) => {
            if metric.unit == "minor THB" {
                money(value, "THB")
            } else {
                report_count_text(value)
            }
        }
        ReportValue::Float(value) => format!("{:.1}%", value * 100.0),
    }
}

pub const REPORT_DRILLDOWN_LIMIT: usize = 100;

pub fn report_drilldown_ids(metric: &ReportMetric) -> Vec<String> {
    metric
        .drilldown
        .iter()
        .take(REPORT_DRILLDOWN_LIMIT)
        .cloned()
        .collect()
}

pub fn break_drilldown_ids(item: &ReportBreak) -> Vec<String> {
    item.lead_ids
        .iter()
        .take(REPORT_DRILLDOWN_LIMIT)
        .cloned()
        .collect()
}

pub fn report_row(metric: &ReportMetric) -> Row {
    let ids = report_drilldown_ids(metric).join(" · ");
    Row {
        id: metric.id.clone(),
        title: metric.label.clone(),
        sub: join_bits(&[
            &metric.formula,
            &format!("{} records", metric.drilldown.len()),
            &ids,
        ]),
        amount: report_value_text(metric),
    }
}

pub fn report_rows(view: &ReportView) -> Vec<Row> {
    view.metrics.iter().map(report_row).collect()
}

pub fn marketing_report_rows(view: &MarketingReportView) -> Vec<Row> {
    view.metrics.iter().map(report_row).collect()
}

pub fn provider_readiness_row(item: &ProviderReadiness) -> Row {
    Row {
        id: item.id.clone(),
        title: item.name.clone(),
        sub: join_bits(&[
            &format!("Status {}", item.status),
            &format!("Version {}", item.version),
            &item.blockers.join(", "),
        ]),
        amount: if item.ready {
            "Ready".to_owned()
        } else {
            "Not ready".to_owned()
        },
    }
}

pub fn provider_readiness_rows(view: &ProviderReadinessView) -> Vec<Row> {
    view.items.iter().map(provider_readiness_row).collect()
}

pub fn provider_readiness_ready_count(view: &ProviderReadinessView) -> usize {
    view.items.iter().filter(|item| item.ready).count()
}

pub fn report_break_row(item: &ReportBreak) -> Row {
    let ids = break_drilldown_ids(item).join(" · ");
    Row {
        id: item.name.clone(),
        title: item.name.clone(),
        sub: join_bits(&[&format!("{} leads", item.lead_ids.len()), &ids]),
        amount: report_count_text(item.count),
    }
}

pub fn report_outcome_row(outcome: &ReportOutcome) -> Row {
    let source = if outcome.available {
        join_bits(&[&outcome.source, &outcome.source_id, &outcome.state])
    } else {
        join_bits(&[&outcome.source, &outcome.state])
    };
    Row {
        id: outcome.lead_id.clone(),
        title: outcome.lead_id.clone(),
        sub: source,
        amount: if outcome.available {
            "Available".to_owned()
        } else {
            "Restricted".to_owned()
        },
    }
}

pub fn marketing_touch_title(touch: &MarketingTouch) -> String {
    touch
        .campaign_id
        .clone()
        .unwrap_or_else(|| "No campaign touch".to_owned())
}

pub fn marketing_touch_row(touch: &MarketingTouch) -> Row {
    let counts = format!("{} leads · {} won", touch.leads, touch.wins);
    let cost = touch
        .cost_minor
        .map(|minor| format!("Cost {}", money(minor, "THB")));
    let roi = match touch.roi {
        Some(value) => format!("ROI {:.1}%", value * 100.0),
        None => touch.roi_reason.clone().unwrap_or_default(),
    };
    Row {
        id: touch.campaign_id.clone().unwrap_or_default(),
        title: marketing_touch_title(touch),
        sub: join_bits(&[
            &touch.source,
            &counts,
            cost.as_deref().unwrap_or(""),
            &roi,
        ]),
        amount: money(touch.recognized_minor, "THB"),
    }
}

pub fn marketing_touch_rows(touches: &[MarketingTouch]) -> Vec<Row> {
    touches.iter().map(marketing_touch_row).collect()
}

pub fn marketing_unattributed_text(view: &MarketingReportView) -> String {
    match view.unattributed {
        Some(count) => format!("{count} unattributed leads"),
        None => "Unattributed leads unavailable".to_owned(),
    }
}

pub fn marketing_touch_lead_ids(touch: &MarketingTouch) -> Vec<String> {
    touch
        .lead_ids
        .iter()
        .take(REPORT_DRILLDOWN_LIMIT)
        .cloned()
        .collect()
}

pub fn marketing_touch_candidate_ids(touch: &MarketingTouch) -> Vec<String> {
    touch
        .candidate_ids
        .iter()
        .take(REPORT_DRILLDOWN_LIMIT)
        .cloned()
        .collect()
}

pub fn marketing_unattributed_ids(view: &MarketingReportView) -> Vec<String> {
    view.unattributed_candidate_ids
        .iter()
        .take(REPORT_DRILLDOWN_LIMIT)
        .cloned()
        .collect()
}

fn path_segment_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn marketing_candidate_href(holding_slug: &str, candidate_id: &str) -> String {
    format!(
        "/holdings/{}/customers-sales/sales/pipeline/{}",
        path_segment_encode(holding_slug),
        path_segment_encode(candidate_id)
    )
}

pub fn marketing_report_candidate_href(holding_slug: &str, candidate_id: &str) -> Option<String> {
    if candidate_id.trim() != candidate_id
        || candidate_id.is_empty()
        || candidate_id == "."
        || candidate_id == ".."
        || candidate_id.chars().count() > 100
        || candidate_id.contains('\\')
        || candidate_id.contains('%')
        || candidate_id.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    let href = erpx_marketing_product_ui::engagement_report_href(holding_slug, candidate_id)?;
    if href.rsplit('/').next() != Some(candidate_id) {
        return None;
    }
    Some(href)
}

pub fn report_access_text(access: &ReportAccess) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if access.crm {
        parts.push("CRM");
    }
    if access.marketing {
        parts.push("Marketing");
    }
    if access.hotel {
        parts.push("Hotel");
    }
    if access.sales_revenue {
        parts.push("Sales revenue");
    }
    if access.hotel_revenue {
        parts.push("Hotel revenue");
    }
    if access.costs {
        parts.push("Costs");
    }
    if parts.is_empty() {
        "No report sources are available in this workspace.".to_owned()
    } else {
        format!("Available sources: {}", parts.join(" · "))
    }
}

pub fn report_block(view: &ReportView) -> Option<String> {
    if view.access.crm {
        None
    } else {
        Some(
            "The original current report authority and purchased history are required."
                .to_owned(),
        )
    }
}

fn report_form_date(value: &str) -> Result<Option<String>, String> {
    let held = value.trim();
    if held.is_empty() {
        Ok(None)
    } else if valid_activity_date(held) {
        Ok(Some(held.to_owned()))
    } else {
        Err("Review the report filters and use valid ISO dates.".to_owned())
    }
}

fn report_form_id(value: &str) -> Result<Option<String>, String> {
    let held = value.trim();
    if held.is_empty() {
        Ok(None)
    } else if held.chars().count() > 200 || held.chars().any(char::is_control) {
        Err("Review the report filters and use valid ISO dates.".to_owned())
    } else {
        Ok(Some(held.to_owned()))
    }
}

pub fn build_report_filters(
    from: &str,
    to: &str,
    branch: &str,
    property: &str,
    campaign: &str,
    owner: &str,
) -> Result<ReportFilters, String> {
    let filters = ReportFilters {
        from: report_form_date(from)?,
        to: report_form_date(to)?,
        branch_id: report_form_id(branch)?,
        property_id: report_form_id(property)?,
        campaign_id: report_form_id(campaign)?,
        owner_id: report_form_id(owner)?,
    };
    if let (Some(start), Some(end)) = (&filters.from, &filters.to) {
        if start > end {
            return Err("The start date must not follow the end date.".to_owned());
        }
    }
    Ok(filters)
}

const MARKETING_ENTRY_INVALID: &str = "Review the report filters and use valid ISO dates.";

fn marketing_query_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => out.push(b' '),
            b'%' => {
                let high = (*bytes.get(index + 1)? as char).to_digit(16)?;
                let low = (*bytes.get(index + 2)? as char).to_digit(16)?;
                out.push((high * 16 + low) as u8);
                index += 2;
            }
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8(out).ok()
}

pub fn marketing_report_filters_from_search(search: &str) -> Result<ReportFilters, String> {
    let raw = search.split('#').next().unwrap_or_default();
    if raw.len() > 2048 || raw.chars().any(char::is_control) || raw.contains("://") {
        return Err(MARKETING_ENTRY_INVALID.to_owned());
    }
    let body = raw.strip_prefix('?').unwrap_or(raw);
    let invalid = || MARKETING_ENTRY_INVALID.to_owned();
    let mut seen: Vec<String> = Vec::new();
    let mut from = None;
    let mut to = None;
    let mut branch = None;
    let mut property = None;
    let mut campaign = None;
    let mut owner = None;
    for pair in body.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = marketing_query_decode(name).ok_or_else(invalid)?;
        let value = marketing_query_decode(value).ok_or_else(invalid)?;
        if seen.contains(&key) {
            return Err(invalid());
        }
        seen.push(key.clone());
        match key.as_str() {
            "kind" => {
                if value != "marketing" {
                    return Err(invalid());
                }
            }
            "from" => from = Some(value),
            "to" => to = Some(value),
            "branchId" => branch = Some(value),
            "propertyId" => property = Some(value),
            "campaignId" => campaign = Some(value),
            "ownerId" => owner = Some(value),
            "assetId" => {
                if report_form_id(&value).map_err(|_| invalid())?.is_none() {
                    return Err(invalid());
                }
            }
            _ => return Err(invalid()),
        }
    }
    build_report_filters(
        from.as_deref().unwrap_or_default(),
        to.as_deref().unwrap_or_default(),
        branch.as_deref().unwrap_or_default(),
        property.as_deref().unwrap_or_default(),
        campaign.as_deref().unwrap_or_default(),
        owner.as_deref().unwrap_or_default(),
    )
    .map_err(|_| invalid())
}

pub fn activities_lead(picked: &Option<String>) -> Option<String> {
    picked.clone()
}

pub const CRM_PIPELINE_VIEW: &str = "pipeline";
pub const CRM_REPORTS_VIEW: &str = "reports";

pub fn crm_redirect_view(from: &str, to: &str) -> &'static str {
    if !from.trim().is_empty() || !to.trim().is_empty() {
        CRM_REPORTS_VIEW
    } else {
        CRM_PIPELINE_VIEW
    }
}

pub fn crm_redirect_label(view: &str) -> String {
    match view {
        CRM_REPORTS_VIEW => "Reports".to_owned(),
        _ => "Pipeline".to_owned(),
    }
}

fn query_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn crm_redirect_href(base: &str, query: &[(String, String)]) -> String {
    let from = query
        .iter()
        .find(|(key, _)| key == "from")
        .map(|(_, value)| value.as_str())
        .unwrap_or("");
    let to = query
        .iter()
        .find(|(key, _)| key == "to")
        .map(|(_, value)| value.as_str())
        .unwrap_or("");
    let view = crm_redirect_view(from, to);
    let root = base.trim_end_matches('/');
    let mut params: Vec<(String, String)> = Vec::new();
    let mut view_seen = false;
    for (key, value) in query {
        if key == "view" {
            if !view_seen {
                params.push((key.clone(), view.to_owned()));
                view_seen = true;
            }
        } else {
            params.push((key.clone(), value.clone()));
        }
    }
    if !view_seen {
        params.push(("view".to_owned(), view.to_owned()));
    }
    let joined = params
        .iter()
        .map(|(key, value)| format!("{}={}", query_encode(key), query_encode(value)))
        .collect::<Vec<String>>()
        .join("&");
    format!("{root}/sales?{joined}")
}

#[allow(non_snake_case)]
pub fn CrmRedirect(holding_slug: String, base: String, query: Vec<(String, String)>) -> Element {
    let from = query
        .iter()
        .find(|(key, _)| key == "from")
        .map(|(_, value)| value.clone())
        .unwrap_or_default();
    let to = query
        .iter()
        .find(|(key, _)| key == "to")
        .map(|(_, value)| value.clone())
        .unwrap_or_default();
    let view = crm_redirect_view(&from, &to);
    let label = crm_redirect_label(view);
    let href = crm_redirect_href(&base, &query);
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("CRM", &holding_slug)}
            section { class: "crm-card", aria_label: "CRM sales redirect",
                h2 { class: "crm-h2", "CRM" }
                p { class: "crm-muted", "Customer sales now opens in {label}." }
                div { class: "crm-actions",
                    a { class: "crm-btn", href: "{href}", "Continue to {label}" }
                }
            }
        }
    }
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, more) = of(page);
            let caption = if more {
                "First page · more available"
            } else {
                "First page"
            };
            (count.to_string(), caption.to_owned())
        }
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "crm-head",
            p { class: "crm-eyebrow", "CRM · {slug}" }
            h1 { class: "crm-title", "{title}" }
        }
    }
}

fn fail_block(error: &CrmError, retry: Callback<()>) -> Element {
    if matches!(error, CrmError::Conflict(_)) {
        rsx! {
            div { class: "crm-load-error",
                p { class: "crm-error", role: "alert", "{error_line(error)}" }
                button {
                    class: "crm-btn crm-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Reload record"
                }
            }
        }
    } else if *error == CrmError::Unauthorized {
        rsx! {
            div { class: "crm-signin", role: "alert",
                p { class: "crm-signin-title", "Sign-in required" }
                p { class: "crm-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "crm-btn crm-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "crm-load-error",
                p { class: "crm-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "crm-btn crm-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn lead_detail(lead: &Lead) -> Element {
    let expected = match lead.expected_minor {
        Some(minor) => money(minor, &lead.currency),
        None => "—".to_owned(),
    };
    rsx! {
        dl { class: "crm-fields",
            div { class: "crm-field", dt { "Title" } dd { "{lead.title}" } }
            div { class: "crm-field", dt { "Contact" } dd { "{lead.contact_name}" } }
            div { class: "crm-field", dt { "State" } dd { "{lead.state}" } }
            div { class: "crm-field", dt { "Owner" } dd { "{lead.owner_name}" } }
            div { class: "crm-field", dt { "Customer" } dd { "{lead.customer_name}" } }
            div { class: "crm-field", dt { "Expected" } dd { "{expected}" } }
            div { class: "crm-field", dt { "Due" } dd { "{lead.due_date}" } }
            div { class: "crm-field", dt { "Close" } dd { "{lead.close_date}" } }
        }
    }
}

fn activity_detail(activity: &Activity) -> Element {
    rsx! {
        dl { class: "crm-fields",
            div { class: "crm-field", dt { "Subject" } dd { "{activity.subject}" } }
            div { class: "crm-field", dt { "Kind" } dd { "{activity.kind}" } }
            div { class: "crm-field", dt { "Lead" } dd { "{activity.lead_title}" } }
            div { class: "crm-field", dt { "Owner" } dd { "{activity.owner_name}" } }
            div { class: "crm-field", dt { "Due" } dd { "{activity.due_date}" } }
            div { class: "crm-field", dt { "State" } dd { "{activity.state}" } }
            div { class: "crm-field", dt { "Outcome" } dd { "{activity.outcome}" } }
        }
    }
}

fn opp_steps(opp: &Opportunity) -> Element {
    let current = stage_index(&opp.stage);
    rsx! {
        ol { class: "crm-steps", aria_label: "Pipeline stages",
            for (index, stage) in OPEN_STAGES.iter().enumerate() {
                li {
                    key: "{stage}",
                    class: if current == Some(index) {
                        "crm-step crm-step-now"
                    } else if current.is_some_and(|now| index < now) {
                        "crm-step crm-step-done"
                    } else {
                        "crm-step"
                    },
                    aria_current: if current == Some(index) { "step" } else { "false" },
                    "{stage_label(stage)}"
                }
            }
            if opp.stage == "won" {
                li { class: "crm-step crm-step-now", aria_current: "step", "Won" }
            }
            if opp.stage == "lost" {
                li { class: "crm-step crm-step-now", aria_current: "step", "Lost" }
            }
        }
    }
}

#[derive(Clone)]
struct OppPort(Arc<dyn CrmPort>);

impl PartialEq for OppPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn LeadOpportunity(port: OppPort, holding_slug: String, lead_id: String) -> Element {
    let scope = source_fingerprint(&[lead_scope_key(&port.0, &holding_slug), lead_id.clone()]);
    rsx! {
        for identity in [scope] {
            OpportunityWorkspace {
                key: "{identity}",
                port: port.clone(),
                holding_slug: holding_slug.clone(),
                lead_id: lead_id.clone(),
                stamp_now: identity.clone(),
            }
        }
    }
}

fn qualified_target(receipt: &LeadQualifyReceipt, lead: &str, row: &Opportunity) -> bool {
    receipt.id == lead
        && qualify_readback_matches(receipt, lead, row)
        && row.status == "qualified"
        && (is_open_stage(&row.stage) || is_closed_stage(&row.stage))
        && versions_ready(row)
        && row.owner_id.as_deref().is_some_and(|owner| !owner.trim().is_empty())
        && row.can_act.is_some()
        && row.can_manage.is_some()
}

#[allow(non_snake_case)]
pub fn OpportunityPanel(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    lead_id: String,
) -> Element {
    let scope = source_fingerprint(&[lead_scope_key(&port, &holding_slug), lead_id.clone()]);
    rsx! {
        div {
            for identity in [scope.clone()] {
                OpportunityWorkspace {
                    key: "{identity}",
                    port: OppPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    lead_id: lead_id.clone(),
                    stamp_now: identity.clone(),
                }
            }
            LeadActivities {
                key: "opp-activities-{scope}",
                port: ActivitiesPort(port.clone()),
                holding_slug: holding_slug.clone(),
                lead_id: lead_id.clone(),
            }
        }
    }
}

#[component]
fn OpportunityWorkspace(port: OppPort, holding_slug: String, lead_id: String, stamp_now: String) -> Element {
    let port = port.0;
    let mut opening = use_signal(|| None::<LeadQualifyReceipt>);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want_lead = lead_id.clone();
    let opp_res = use_resource(move || {
        let p = first.clone();
        let want_lead = want_lead.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let expected = opening.peek().clone();
            let result = p.opportunity_workspace(&want_lead).await.and_then(|value| {
                if let Some(receipt) = &expected {
                    if !value.as_ref().is_some_and(|(row, _)| qualified_target(receipt, &want_lead, row)) {
                        return Err(CrmError::Unavailable(
                            "The new opportunity could not be verified. Reload the record.".into(),
                        ));
                    }
                }
                Ok(value)
            });
            (stamp, (expected, result))
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut reason = use_signal(String::new);
    let mut loss = use_signal(String::new);
    let mut close_ref = use_signal(String::new);
    let mut close_version = use_signal(String::new);
    let mut close_note = use_signal(String::new);
    let mut close_ok = use_signal(|| false);
    let mut pms_ref = use_signal(String::new);
    let mut pms_prop = use_signal(String::new);
    let mut quote_ref = use_signal(String::new);
    let mut intent = use_signal(|| None::<OpportunityChange>);
    let mut intent_for = use_signal(|| None::<String>);
    let mut validation = use_signal(|| None::<String>);
    let second = port.clone();
    let submit_lead = lead_id.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        let submit_lead = submit_lead.clone();
        async move {
            let held_change = intent.read().clone();
            match held_change {
                Some(change) => p
                    .change_opportunity(&submit_lead, &change)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let mut q_customer = use_signal(String::new);
    let mut q_value = use_signal(String::new);
    let mut q_close = use_signal(String::new);
    let mut q_reason = use_signal(String::new);
    let mut q_intent = use_signal(|| None::<LeadQualify>);
    let mut q_intent_for = use_signal(|| None::<String>);
    let mut q_validation = use_signal(|| None::<String>);
    let third = port.clone();
    let qualify_lead_id = lead_id.clone();
    let qualify_submit = use_resource(move || {
        let p = third.clone();
        let qualify_lead_id = qualify_lead_id.clone();
        async move {
            let held_qualify = q_intent.read().clone();
            match held_qualify {
                Some(qualify) => p.qualify_lead(&qualify_lead_id, &qualify).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut ra_owner = use_signal(String::new);
    let mut ra_due = use_signal(String::new);
    let mut ra_reason = use_signal(String::new);
    let mut ra_intent = use_signal(|| None::<LeadReassign>);
    let mut ra_intent_for = use_signal(|| None::<String>);
    let mut ra_validation = use_signal(|| None::<String>);
    let fourth = port.clone();
    let ra_lead_id = lead_id.clone();
    let ra_submit = use_resource(move || {
        let p = fourth.clone();
        let ra_lead_id = ra_lead_id.clone();
        async move {
            let held_change = ra_intent.read().clone();
            match held_change {
                Some(change) => p.reassign_lead(&ra_lead_id, &change).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut dq_reason = use_signal(String::new);
    let mut ro_reason = use_signal(String::new);
    let mut ls_intent = use_signal(|| None::<LeadStateChange>);
    let mut ls_validation = use_signal(|| None::<String>);
    let fifth = port.clone();
    let ls_lead_id = lead_id.clone();
    let ls_submit = use_resource(move || {
        let p = fifth.clone();
        let ls_lead_id = ls_lead_id.clone();
        async move {
            let held_change = ls_intent.read().clone();
            match held_change {
                Some(change) => p.change_lead_state(&ls_lead_id, &change).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut source_at = use_signal(|| None::<String>);
    let got_opp_raw = opp_res.read();
    let pending = *opp_res.state().read() == UseResourceState::Pending;
    let target = opening.read().clone();
    let got_opp = tenant_record_current((*got_opp_raw).as_ref(), &stamp_now)
        .filter(|(expected, _)| !pending && (target.is_none() || expected == &target))
        .map(|(_, result)| result);
    let opp_waiting = got_opp.is_none();
    let (opportunity, purchase_ctx, opp_error, opp_missing) = match got_opp {
        None => (None, None, None, false),
        Some(Ok(Some((opp, controls)))) => (Some(opp.clone()), controls.clone(), None, false),
        Some(Ok(None)) => (None, None, None, true),
        Some(Err(error)) => (None, None, Some(error.clone()), false),
    };
    let captured_source = source_at.read().clone();
    let stale = opportunity
        .as_ref()
        .is_some_and(|opp| draft_stale(captured_source.as_deref(), &opportunity_source(opp)));
    use_effect(move || {
        let got_raw = opp_res.read();
        let stamp = live_stamp.read().clone();
        let got = tenant_record_current((*got_raw).as_ref(), &stamp);
        if let Some((expected, Ok(Some((found, _))))) = got {
            if *opp_res.state().read() == UseResourceState::Pending || *opening.peek() != *expected {
                return;
            }
            if expected.is_some() {
                opening.set(None);
            }
            let fingerprint = opportunity_source(found);
            let mut held = source_at;
            if held.read().is_none() {
                held.set(Some(fingerprint));
            }
        }
    });
    let q_purchase_note = lead_purchase_block(purchase_ctx.as_ref(), "qualify");
    let dq_purchase_note = lead_purchase_block(purchase_ctx.as_ref(), "disqualify");
    let ra_purchase_note = lead_purchase_block(purchase_ctx.as_ref(), "reassign");
    let ro_purchase_note = lead_purchase_block(purchase_ctx.as_ref(), "reopen");
    let q_allowed = q_purchase_note.is_none();
    let dq_allowed = dq_purchase_note.is_none();
    let ra_allowed = ra_purchase_note.is_none();
    let ro_allowed = ro_purchase_note.is_none();
    let stage_settle_denied = purchase_ctx
        .as_ref()
        .is_some_and(|purchase| !purchase.settle_allowed());
    let stage_new_denied = purchase_ctx
        .as_ref()
        .is_some_and(|purchase| !purchase.new_work_allowed());
    let stage_hotel_denied = purchase_ctx
        .as_ref()
        .is_some_and(|purchase| !purchase.hotel_settle_allowed());
    let reload_opp = Callback::new(move |_: ()| {
        source_at.set(None);
        let mut o = opp_res;
        o.restart();
    });
    let got_submit = submit.read();
    let held_change = intent.read().clone();
    let held_for = intent_for.read().clone();
    let held_bound =
        held_change.is_some() && intent_bound(held_for.as_deref(), &lead_id);
    let (receipt, submit_error) = match ((*got_submit).as_ref(), &held_change) {
        (Some(Ok(Some(done))), Some(change))
            if held_bound && opp_receipt_matches_held(done, &lead_id, change) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) if held_bound => (
            None,
            Some(CrmError::Unavailable(
                "The recorded response did not match this change. Retry this change or reload the record."
                    .to_owned(),
            )),
        ),
        (Some(Err(error)), Some(_)) if held_bound => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting =
        held_bound && matches!(*submit.state().read(), UseResourceState::Pending);
    let held_uncertain = matches!(&submit_error, Some(CrmError::Unavailable(_)));
    let opp_locked = held_locked(submitting, submit_error.as_ref()) || stale;
    let got_qualify = qualify_submit.read();
    let q_held_change = q_intent.read().clone();
    let q_held_for = q_intent_for.read().clone();
    let q_held_bound =
        q_held_change.is_some() && intent_bound(q_held_for.as_deref(), &lead_id);
    let (qualify_receipt, qualify_error) =
        match ((*got_qualify).as_ref(), &q_held_change) {
            (Some(Ok(Some(done))), Some(qualify))
                if q_held_bound && qualify_receipt_matches_held(done, &lead_id, qualify) =>
            {
                (Some(done.clone()), None)
            }
            (Some(Ok(Some(_))), Some(_)) if q_held_bound => (
                None,
                Some(CrmError::Unavailable(
                    "The recorded response did not match this qualification. Retry this qualification or reload the record."
                        .to_owned(),
                )),
            ),
            (Some(Err(error)), Some(_)) if q_held_bound => (None, Some(error.clone())),
            _ => (None, None),
        };
    let qualify_submitting =
        q_held_bound && matches!(*qualify_submit.state().read(), UseResourceState::Pending);
    let qualify_held = matches!(&qualify_error, Some(CrmError::Unavailable(_)));
    let qualify_locked =
        held_locked(qualify_submitting, qualify_error.as_ref()) || stale || q_purchase_note.is_some();
    let got_ra = ra_submit.read();
    let ra_held_change = ra_intent.read().clone();
    let ra_held_for = ra_intent_for.read().clone();
    let ra_held_bound =
        ra_held_change.is_some() && intent_bound(ra_held_for.as_deref(), &lead_id);
    let (ra_receipt, ra_error) = match ((*got_ra).as_ref(), &ra_held_change) {
        (Some(Ok(Some(done))), Some(_)) if ra_held_bound && done.id == lead_id => {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) if ra_held_bound => (
            None,
            Some(CrmError::Unavailable(
                "The recorded response did not match this reassignment. Retry this reassignment or reload the record."
                    .to_owned(),
            )),
        ),
        (Some(Err(error)), Some(_)) if ra_held_bound => (None, Some(error.clone())),
        _ => (None, None),
    };
    let ra_submitting =
        ra_held_bound && matches!(*ra_submit.state().read(), UseResourceState::Pending);
    let ra_held = matches!(&ra_error, Some(CrmError::Unavailable(_)));
    let ra_locked =
        held_locked(ra_submitting, ra_error.as_ref()) || stale || ra_purchase_note.is_some();
    let got_ls = ls_submit.read();
    let (ls_receipt, ls_error) = match ((*got_ls).as_ref(), ls_intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) if done.id == lead_id => (Some(done.clone()), None),
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(CrmError::Unavailable(
                "The recorded response did not match this lead change. Retry this lead change or reload the record."
                    .to_owned(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let ls_submitting =
        ls_intent.read().is_some() && matches!(*ls_submit.state().read(), UseResourceState::Pending);
    let ls_held = matches!(&ls_error, Some(CrmError::Unavailable(_)));
    let ls_locked = ls_submitting || ls_held || stale;
    let ls_action_now = ls_intent.read().clone().map(|change| change.action);
    let dq_done = ls_receipt.is_some() && ls_action_now.as_deref() == Some("disqualify");
    let ro_done = ls_receipt.is_some() && ls_action_now.as_deref() == Some("reopen");
    let dq_submitting = ls_submitting && ls_action_now.as_deref() == Some("disqualify");
    let ro_submitting = ls_submitting && ls_action_now.as_deref() == Some("reopen");
    let dq_note = opportunity.as_ref().and_then(disqualify_block);
    let ro_note = opportunity.as_ref().and_then(reopen_block);
    let dq_open = opportunity.as_ref().is_some_and(|opp| opp.status == "open");
    let ro_disqualified = opportunity.as_ref().is_some_and(|opp| opp.status == "disqualified");
    let opp_for_dq = opportunity.clone();
    let opp_for_ro = opportunity.clone();
    let dq_reason_now = dq_reason.read().clone();
    let ro_reason_now = ro_reason.read().clone();
    let ls_validation_now = ls_validation.read().clone();
    let ra_note = opportunity.as_ref().and_then(reassign_block);
    let opp_for_ra = opportunity.clone();
    let ra_recipients_now: Vec<ActivityRecipient> = opportunity
        .as_ref()
        .map(|opp| opp.recipients.clone())
        .unwrap_or_default();
    let ra_owner_now = ra_owner.read().clone();
    let ra_due_now = ra_due.read().clone();
    let ra_reason_now = ra_reason.read().clone();
    let ra_validation_now = ra_validation.read().clone();
    let actions = opportunity
        .as_ref()
        .map(stage_actions)
        .unwrap_or_default();
    let picked_now = picked.read().clone();
    let loss_now = loss.read().clone();
    let close_ref_now = close_ref.read().clone();
    let close_version_now = close_version.read().clone();
    let close_note_now = close_note.read().clone();
    let close_ok_now = *close_ok.read();
    let pms_ref_now = pms_ref.read().clone();
    let pms_prop_now = pms_prop.read().clone();
    let quote_ref_now = quote_ref.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let retry_opp = Callback::new(move |_: ()| {
        let mut r = opp_res;
        r.restart();
    });
    let opp_scope = format!("crm-opp:{lead_id}");
    let opp_reload_scope = opp_scope.clone();
    let q_scope = format!("crm-qualify:{lead_id}");
    let q_reload_scope = q_scope.clone();
    let ra_scope = format!("crm-reassign:{lead_id}");
    let ra_reload_scope = ra_scope.clone();
    let ls_dq_scope = format!("crm-lead-state:{lead_id}:disqualify");
    let ls_dq_reload_scope = ls_dq_scope.clone();
    let ls_ro_scope = format!("crm-lead-state:{lead_id}:reopen");
    let ls_ro_reload_scope = ls_ro_scope.clone();
    let opp_definitive = definitive_error(submit_error.as_ref());
    let opp_conflict = matches!(submit_error, Some(CrmError::Conflict(_)));
    let q_definitive = definitive_error(qualify_error.as_ref());
    let ra_definitive = definitive_error(ra_error.as_ref());
    let ls_definitive = definitive_error(ls_error.as_ref());
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if opp_definitive {
            intent.set(None);
            intent_for.set(None);
            forget_intent(&opp_scope);
        }
        let mut r = submit;
        r.restart();
        if opp_conflict {
            let mut o = opp_res;
            o.restart();
        }
    });
    let retry_qualify = Callback::new(move |_: ()| {
        q_validation.set(None);
        if q_definitive {
            q_intent.set(None);
            q_intent_for.set(None);
            forget_intent(&q_scope);
        }
        let mut s = qualify_submit;
        s.restart();
        let mut o = opp_res;
        o.restart();
    });
    let retry_ra = Callback::new(move |_: ()| {
        ra_validation.set(None);
        if ra_definitive {
            ra_intent.set(None);
            ra_intent_for.set(None);
            forget_intent(&ra_scope);
        }
        let mut s = ra_submit;
        s.restart();
        let mut o = opp_res;
        o.restart();
    });
    let retry_ls = Callback::new(move |_: ()| {
        ls_validation.set(None);
        if ls_definitive {
            ls_intent.set(None);
            forget_intent(&ls_dq_scope);
            forget_intent(&ls_ro_scope);
        }
        let mut s = ls_submit;
        s.restart();
        let mut o = opp_res;
        o.restart();
    });
    let opp_for_submit = opportunity.clone();
    let opp_purchase_ctx = purchase_ctx.clone();
    let opp_lead_scope = lead_id.clone();
    let q_lead_scope = lead_id.clone();
    let ra_lead_scope = lead_id.clone();
    let dq_lead_scope = lead_id.clone();
    let ro_lead_scope = lead_id.clone();
    let opp_restore = restore_intent(submit_error.as_ref());
    let q_restore = restore_intent(qualify_error.as_ref());
    let ra_restore = restore_intent(ra_error.as_ref());
    let ls_restore = restore_intent(ls_error.as_ref());
    let opp_for_qualify = opportunity.clone();
    let reviewed_now: Vec<QualifyCustomer> = opportunity
        .as_ref()
        .map(reviewed_customers)
        .unwrap_or_default();
    let qualify_note = opportunity.as_ref().and_then(qualify_block);
    let value_label = opportunity
        .as_ref()
        .map(|opp| {
            if opp.company_currency.is_empty() {
                "Expected net value".to_owned()
            } else {
                format!("Expected net value ({})", opp.company_currency)
            }
        })
        .unwrap_or_else(|| "Expected net value".to_owned());
    let q_customer_now = q_customer.read().clone();
    let q_value_now = q_value.read().clone();
    let q_close_now = q_close.read().clone();
    let q_reason_now = q_reason.read().clone();
    let q_validation_now = q_validation.read().clone();
    let expected_text = match opportunity.as_ref() {
        Some(opp) => match opp.expected_minor {
            Some(minor) => money(minor, &opp.currency),
            None => "—".to_owned(),
        },
        None => "—".to_owned(),
    };
    let readiness: Vec<(String, bool)> = opportunity
        .as_ref()
        .map(|opp| {
            closing_readiness(opp)
                .into_iter()
                .map(|(label, done)| {
                    let mark = if done { "Ready" } else { "Missing" };
                    (format!("{mark} — {label}"), done)
                })
                .collect()
        })
        .unwrap_or_default();
    let linked_now: Vec<LinkedSales> = opportunity
        .as_ref()
        .map(|opp| opp.linked_sales.clone())
        .unwrap_or_default();
    let quotes_now: Vec<LinkedQuote> = opportunity
        .as_ref()
        .map(linkable_quotes)
        .unwrap_or_default();
    let quote_pick_label = if quotes_now.is_empty()
        && opportunity
            .as_ref()
            .is_some_and(|opp| opp.quote_id.is_some())
    {
        "Attached quotation"
    } else {
        "Choose approved quotation"
    };
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Opportunity", &holding_slug)}
            section { class: "crm-card", aria_label: "Opportunity stage",
                h2 { class: "crm-h2", "Opportunity stage" }
                if opp_waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(error) = &opp_error {
                    {fail_block(error, retry_opp)}
                }
                if opp_missing {
                    {not_found("Opportunity not found")}
                }
                if let Some(opp) = &opportunity {
                    {opp_steps(opp)}
                    if stale {
                        p { class: "crm-error", role: "alert", "{SOURCE_CHANGED_TEXT}" }
                        div { class: "crm-actions",
                            button {
                                class: "crm-btn crm-btn-ghost",
                                type: "button",
                                onclick: move |_| reload_opp.call(()),
                                "Reload record"
                            }
                        }
                    }
                    dl { class: "crm-fields",
                        if let Some(id) = &opp.opportunity_id {
                            div { class: "crm-field", dt { "Opportunity" } dd { "{id}" } }
                            div { class: "crm-field", dt { "Stage access" } dd {
                                if opp.can_act == Some(true) {
                                    "Assigned owner"
                                } else {
                                    "View only"
                                }
                            } }
                        }
                        div { class: "crm-field", dt { "Stage" } dd { "{stage_label(&opp.stage)}" } }
                        div { class: "crm-field", dt { "Lead status" } dd { "{opp.status}" } }
                        div { class: "crm-field", dt { "Expected" } dd { "{expected_text}" } }
                        div { class: "crm-field", dt { "Close date" } dd {
                            if opp.close_date.is_empty() { "—" } else { "{opp.close_date}" }
                        } }
                    }
                    if opp.opportunity_id.is_none() {
                        div { class: "crm-empty",
                            p { class: "crm-empty-title", "No opportunity yet" }
                            p { class: "crm-muted",
                                "Qualifying this lead creates its opportunity at the discovery stage."
                            }
                        }
                        if opp.account_customer_id.is_some() {
                            p { class: "crm-muted", "Finance customer link has been reviewed." }
                        }
                        if opp.account_customer_id.is_none() {
                            p { class: "crm-muted",
                                "A separate reviewer must link this Account to a Finance customer first."
                            }
                        }
                        if let Some(note) = &qualify_note {
                            p { class: "crm-muted", role: "status", "{note}" }
                        } else if let Some(done) = &qualify_receipt {
                            div { class: "crm-done", role: "status",
                                p { class: "crm-empty-title", "Lead qualified" }
                                p { class: "crm-muted",
                                    "Opportunity {done.opportunity_id} created at discovery (lead version {done.version})."
                                }
                                button {
                                    class: "crm-btn crm-btn-ghost",
                                    type: "button",
                                    onclick: {
                                        let open_target = done.clone();
                                        move |_| {
                                            opening.set(Some(open_target.clone()));
                                            source_at.set(None);
                                            q_intent.set(None);
                                            q_intent_for.set(None);
                                            forget_intent(&q_reload_scope);
                                            q_customer.set(String::new());
                                            q_value.set(String::new());
                                            q_close.set(String::new());
                                            q_reason.set(String::new());
                                            let mut o = opp_res;
                                            o.restart();
                                        }
                                    },
                                    "Open opportunity"
                                }
                            }
                        } else {
                            label { class: "crm-form-label", r#for: "crm-qualify-customer",
                                "Reviewed customer identity"
                                select {
                                    id: "crm-qualify-customer",
                                    class: "crm-input",
                                    value: "{q_customer_now}",
                                    disabled: qualify_locked,
                                    onchange: move |event| q_customer.set(event.value()),
                                    option { value: "", "Select the reviewed customer" }
                                    for customer in reviewed_now.clone() {
                                        option { key: "{customer.id}", value: "{customer.id}",
                                            if customer.name.is_empty() { "{customer.id}" } else { "{customer.name}" }
                                        }
                                    }
                                }
                            }
                            label { class: "crm-form-label", r#for: "crm-qualify-value",
                                "{value_label}"
                                input {
                                    id: "crm-qualify-value",
                                    class: "crm-input",
                                    inputmode: "decimal",
                                    value: "{q_value_now}",
                                    disabled: qualify_locked,
                                    oninput: move |event| q_value.set(event.value()),
                                }
                            }
                            label { class: "crm-form-label", r#for: "crm-qualify-close",
                                "Expected close date"
                                input {
                                    id: "crm-qualify-close",
                                    class: "crm-input",
                                    type: "date",
                                    value: "{q_close_now}",
                                    disabled: qualify_locked,
                                    oninput: move |event| q_close.set(event.value()),
                                }
                            }
                            label { class: "crm-form-label", r#for: "crm-qualify-reason",
                                "Reason"
                                input {
                                    id: "crm-qualify-reason",
                                    class: "crm-input",
                                    value: "{q_reason_now}",
                                    disabled: qualify_locked,
                                    oninput: move |event| q_reason.set(event.value()),
                                }
                            }
                            if let Some(note) = &q_purchase_note {
                                p { class: "crm-muted", role: "status", "{note}" }
                            }
                            if let Some(message) = &q_validation_now {
                                p { class: "crm-error", role: "alert", "{message}" }
                            }
                            if let Some(error) = &qualify_error {
                                {fail_block(error, retry_qualify)}
                            }
                            button {
                                class: "crm-btn",
                                type: "button",
                                disabled: qualify_locked,
                                onclick: move |_| {
                                    let Some(found) = opp_for_qualify.clone() else {
                                        return;
                                    };
                                    if let Some(message) = draft_block(stale, q_allowed) {
                                        q_validation.set(Some(message));
                                        return;
                                    }
                                    if let Some(stale) = q_intent_for.read().clone() {
                                        if !intent_bound(Some(&stale), &q_lead_scope) {
                                            q_validation.set(Some(
                                                "Reload the lead before qualifying this lead."
                                                    .to_owned(),
                                            ));
                                            return;
                                        }
                                    }
                                    if qualify_held {
                                        let Some(prev) = q_intent.read().clone() else {
                                            return;
                                        };
                                        let same = q_customer.read().trim()
                                                == prev.customer_id.as_str()
                                            && q_value.read().trim()
                                                == prev.expected_value.as_str()
                                            && q_close.read().trim()
                                                == prev.close_date.as_str()
                                            && q_reason.read().trim() == prev.reason.as_str();
                                        if same {
                                            q_validation.set(None);
                                            let mut s = qualify_submit;
                                            s.restart();
                                        } else {
                                            q_validation.set(Some(
                                                "This lead is already being qualified. Retry the recorded qualification or reload the record."
                                                    .to_owned(),
                                            ));
                                        }
                                        return;
                                    }
                                    match build_qualify(
                                        &found,
                                        &q_customer.read(),
                                        &q_value.read(),
                                        &q_close.read(),
                                        &q_reason.read(),
                                    ) {
                                        Ok(mut qualify) => {
                                            q_validation.set(None);
                                            if let Some(prev) = q_intent.read().clone() {
                                                let mut held = qualify.clone();
                                                held.intent = prev.intent.clone();
                                                if held == prev && q_restore {
                                                    qualify.intent = prev.intent;
                                                }
                                            }
                                            let scope =
                                                format!("crm-qualify:{q_lead_scope}");
                                            let mut plain = qualify.clone();
                                            plain.intent = String::new();
                                            let fingerprint =
                                                qualify_key(&q_lead_scope, &plain);
                                            if q_restore {
                                                if let Some(saved) =
                                                    stored_intent(&scope, &fingerprint)
                                                {
                                                    qualify.intent = saved;
                                                }
                                            }
                                            remember_intent(
                                                &scope,
                                                &fingerprint,
                                                &qualify.intent,
                                            );
                                            q_intent_for
                                                .set(Some(q_lead_scope.clone()));
                                            q_intent.set(Some(qualify));
                                            let mut s = qualify_submit;
                                            s.restart();
                                        }
                                        Err(message) => q_validation.set(Some(message)),
                                    }
                                },
                                if qualify_submitting { "Qualifying…" } else { "Qualify and create opportunity" }
                            }
                        }
                    } else if !is_open_stage(&opp.stage) && !is_closed_stage(&opp.stage) {
                        p { class: "crm-muted", role: "alert",
                            "Stage “{opp.stage}” is not a recognised pipeline stage, so no stage change is offered."
                        }
                    } else if opp.stage == "won" {
                        p { class: "crm-muted", role: "status",
                            "This opportunity was won and is closed."
                        }
                    } else {
                        ul { class: "crm-readiness", aria_label: "Closing readiness",
                            for (text, done) in &readiness {
                                li { class: if *done { "crm-ok" } else { "crm-no" },
                                    "{text}"
                                }
                            }
                        }
                        div { class: "crm-actions", role: "group", aria_label: "Opportunity actions",
                            for act in actions.clone() {
                                button {
                                    key: "{act.action}",
                                    type: "button",
                                    class: if picked_now.as_ref() == Some(&act.action) {
                                        "crm-action crm-action-active"
                                    } else {
                                        "crm-action"
                                    },
                                    aria_pressed: if picked_now.as_ref() == Some(&act.action) {
                                        "true"
                                    } else {
                                        "false"
                                    },
                                    disabled: !act.ready || opp_locked || if act.action == "reopen" { stage_new_denied } else if act.action == "win-pms" { stage_settle_denied || stage_hotel_denied } else { stage_settle_denied },
                                    onclick: move |_| {
                                        picked.set(Some(act.action.clone()));
                                        validation.set(None);
                                        close_ok.set(false);
                                        quote_ref.set(String::new());
                                    },
                                    span { class: "crm-row-title", "{act.label}" }
                                    span { class: "crm-row-sub",
                                        "Moves to {stage_label(&act.target)}"
                                    }
                                    if !act.ready && !act.blocked.is_empty() {
                                        span { class: "crm-action-note", "{act.blocked}" }
                                    }
                                }
                            }
                        }
                        if picked_now.as_deref() == Some("lose") {
                            label { class: "crm-form-label", r#for: "crm-loss",
                                "Loss reason"
                                select {
                                    id: "crm-loss",
                                    class: "crm-input",
                                    value: "{loss_now}",
                                    disabled: opp_locked,
                                    onchange: move |event| loss.set(event.value()),
                                    option { value: "", "Choose a loss reason" }
                                    for item in LOSS_REASONS {
                                        option { key: "{item}", value: "{item}", "{item}" }
                                    }
                                }
                            }
                        }
                        if picked_now.as_deref() == Some("link-quote") {
                            label { class: "crm-form-label", r#for: "crm-link-quote",
                                "Approved quotation"
                                select {
                                    id: "crm-link-quote",
                                    class: "crm-input",
                                    value: "{quote_ref_now}",
                                    disabled: opp_locked,
                                    onchange: move |event| quote_ref.set(event.value()),
                                    option { value: "", "{quote_pick_label}" }
                                    for quote in quotes_now.clone() {
                                        option { key: "{quote.id}", value: "{quote.id}",
                                            "{quote_label(&quote)}"
                                        }
                                    }
                                }
                            }
                            p { class: "crm-muted",
                                "Prepare the quotation in Sales for this customer and branch. Another manager must approve it before linking it here."
                            }
                        }
                        if picked_now.as_deref() == Some("win") && !linked_now.is_empty() {
                            label { class: "crm-form-label", r#for: "crm-close-link",
                                "Linked sales order converted from the quote"
                                select {
                                    id: "crm-close-link",
                                    class: "crm-input",
                                    value: "{close_ref_now}",
                                    disabled: opp_locked,
                                    onchange: move |event| {
                                        close_ref.set(event.value());
                                        close_version.set(String::new());
                                    },
                                    option { value: "", "Choose the linked sales order" }
                                    for sale in linked_now.clone() {
                                        option { key: "{sale.id}", value: "{sale.id}",
                                            "{sale_label(&sale)}"
                                        }
                                    }
                                }
                            }
                        }
                        if picked_now.as_deref() == Some("win") {
                            label { class: "crm-form-label", r#for: "crm-close-ref",
                                "Sales order reference"
                                input {
                                    id: "crm-close-ref",
                                    class: "crm-input",
                                    value: "{close_ref_now}",
                                    disabled: opp_locked,
                                    placeholder: if opp.sales_id.is_some() {
                                        "Attached sales order, or enter another reference"
                                    } else {
                                        "Enter the sales order reference"
                                    },
                                    oninput: move |event| close_ref.set(event.value()),
                                }
                            }
                            label { class: "crm-form-label", r#for: "crm-close-ver",
                                "Sales order version"
                                input {
                                    id: "crm-close-ver",
                                    class: "crm-input",
                                    inputmode: "numeric",
                                    value: "{close_version_now}",
                                    disabled: opp_locked,
                                    placeholder: "Current version of that sales order",
                                    oninput: move |event| close_version.set(event.value()),
                                }
                            }
                            p { class: "crm-muted",
                                "The win is verified against this sales order before the opportunity closes as won."
                            }
                        }
                        if picked_now.as_deref() == Some("lose") {
                            label { class: "crm-form-label", r#for: "crm-close-note",
                                "External reference (optional)"
                                input {
                                    id: "crm-close-note",
                                    class: "crm-input",
                                    value: "{close_note_now}",
                                    disabled: opp_locked,
                                    placeholder: "For example a message or letter reference",
                                    oninput: move |event| close_note.set(event.value()),
                                }
                            }
                        }
                        if picked_now.as_deref() == Some("win-pms") {
                            label { class: "crm-form-label", r#for: "crm-pms-ref",
                                "Reservation reference"
                                input {
                                    id: "crm-pms-ref",
                                    class: "crm-input",
                                    value: "{pms_ref_now}",
                                    disabled: opp_locked,
                                    placeholder: if opp.reservation_id.is_some() {
                                        "Attached reservation, or enter another reference"
                                    } else {
                                        "Enter the reservation reference"
                                    },
                                    oninput: move |event| pms_ref.set(event.value()),
                                }
                            }
                            label { class: "crm-form-label", r#for: "crm-pms-prop",
                                "Property reference"
                                input {
                                    id: "crm-pms-prop",
                                    class: "crm-input",
                                    value: "{pms_prop_now}",
                                    disabled: opp_locked,
                                    placeholder: if opp.property_id.is_some() {
                                        "Attached property, or enter another reference"
                                    } else {
                                        "Enter the property reference"
                                    },
                                    oninput: move |event| pms_prop.set(event.value()),
                                }
                            }
                            p { class: "crm-muted",
                                "The win is verified against this confirmed reservation before the opportunity closes as won."
                            }
                        }
                        if picked_now.as_deref() == Some("win")
                            || picked_now.as_deref() == Some("lose")
                            || picked_now.as_deref() == Some("win-pms")
                        {
                            label { class: "crm-form-label", r#for: "crm-close-ok",
                                input {
                                    id: "crm-close-ok",
                                    r#type: "checkbox",
                                    checked: close_ok_now,
                                    disabled: opp_locked,
                                    onclick: move |_| { let now = *close_ok.read(); close_ok.set(!now); },
                                }
                                " I verified this outcome with the customer"
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-reason",
                            "Reason"
                            input {
                                id: "crm-reason",
                                class: "crm-input",
                                value: "{reason_now}",
                                disabled: opp_locked,
                                oninput: move |event| reason.set(event.value()),
                            }
                        }
                        if let Some(action) = &picked_now {
                            if let Some(note) = opportunity_purchase_block(purchase_ctx.as_ref(), action) {
                                p { class: "crm-muted", role: "status", "{note}" }
                            }
                        }
                        if let Some(message) = &validation_now {
                            p { class: "crm-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &submit_error {
                            {fail_block(error, retry_submit)}
                        }
                        if let Some(done) = &receipt {
                            div { class: "crm-done", role: "status",
                                p { class: "crm-empty-title", "Change recorded" }
                                p { class: "crm-muted",
                                    "New stage: {stage_label(&done.stage)} (opportunity version {done.version})."
                                }
                                button {
                                    class: "crm-btn crm-btn-ghost",
                                    type: "button",
                                    onclick: move |_| {
                                        source_at.set(None);
                                        intent.set(None);
                                        intent_for.set(None);
                                        forget_intent(&opp_reload_scope);
                                        picked.set(None);
                                        reason.set(String::new());
                                        loss.set(String::new());
                                        close_ref.set(String::new());
                                        close_version.set(String::new());
                                        close_note.set(String::new());
                                        close_ok.set(false);
                                        pms_ref.set(String::new());
                                        pms_prop.set(String::new());
                                        let mut s = submit;
                                        s.restart();
                                        let mut o = opp_res;
                                        o.restart();
                                    },
                                    "Reload record"
                                }
                            }
                        } else {
                            button {
                                class: "crm-btn",
                                type: "button",
                                disabled: opp_locked,
                                onclick: move |_| {
                                    let Some(opp) = opp_for_submit.clone() else {
                                        return;
                                    };
                                    if let Some(stale) = intent_for.read().clone() {
                                        if !intent_bound(Some(&stale), &opp_lead_scope) {
                                            validation.set(Some(
                                                "Reload the lead before recording a change."
                                                    .to_owned(),
                                            ));
                                            return;
                                        }
                                    }
                                    let Some(action) = picked.read().clone() else {
                                        validation.set(Some(
                                            "Choose an action first.".to_owned(),
                                        ));
                                        return;
                                    };
                                    if let Some(message) = draft_block(
                                        stale,
                                        opportunity_purchase_block(
                                            opp_purchase_ctx.as_ref(),
                                            &action,
                                        )
                                        .is_none(),
                                    ) {
                                        validation.set(Some(message));
                                        return;
                                    }
                                    let built = if action == "link-quote" {
                                        build_quote_link_change(
                                            &opp,
                                            &quote_ref.read(),
                                            &reason.read(),
                                        )
                                    } else if action == "win-pms" {
                                        build_pms_win_change(
                                            &opp,
                                            &pms_ref.read(),
                                            &pms_prop.read(),
                                            *close_ok.read(),
                                            &reason.read(),
                                        )
                                    } else if matches!(action.as_str(), "win" | "lose") {
                                            let version = close_version
                                                .read()
                                                .trim()
                                                .parse::<i64>()
                                                .ok();
                                            build_close_change(
                                                &opp,
                                                &action,
                                                &close_ref.read(),
                                                version,
                                                &close_note.read(),
                                                *close_ok.read(),
                                                &reason.read(),
                                                Some(&loss.read()),
                                            )
                                        } else {
                                            build_change(
                                                &opp,
                                                &action,
                                                &reason.read(),
                                                Some(&loss.read()),
                                            )
                                        };
                                    match built {
                                        Ok(mut change) => {
                                            if held_uncertain {
                                                let Some(prev) = intent.read().clone() else {
                                                    return;
                                                };
                                                if opp_matches_held(&change, &prev) {
                                                    validation.set(None);
                                                    change = prev;
                                                } else {
                                                    validation.set(Some(
                                                        "This change is already being recorded. Retry the recorded change or reload the record."
                                                            .to_owned(),
                                                    ));
                                                    return;
                                                }
                                            } else {
                                                validation.set(None);
                                                if let Some(prev) = intent.read().clone() {
                                                    let mut held = change.clone();
                                                    held.intent = prev.intent.clone();
                                                    if held == prev && opp_restore {
                                                        change.intent = prev.intent;
                                                    }
                                                }
                                                let scope =
                                                    format!("crm-opp:{opp_lead_scope}");
                                                let fingerprint =
                                                    opp_fingerprint(&opp_lead_scope, &change);
                                                if opp_restore {
                                                    if let Some(saved) =
                                                        stored_intent(&scope, &fingerprint)
                                                    {
                                                        change.intent = saved;
                                                    }
                                                }
                                                remember_intent(
                                                    &scope,
                                                    &fingerprint,
                                                    &change.intent,
                                                );
                                            }
                                            intent_for.set(Some(opp_lead_scope.clone()));
                                            intent.set(Some(change));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        Err(message) => validation.set(Some(message)),
                                    }
                                },
                                if submitting { "Recording…" } else { "Record change" }
                            }
                        }
                        if picked_now.is_none() && receipt.is_none() {
                            p { class: "crm-muted",
                                "Choose an action, add a reason, then record the change."
                            }
                        }
                    }
                }
            }
            if opportunity.is_some() {
                section { class: "crm-card", aria_label: "Change responsibility",
                    h2 { class: "crm-h2", "Change responsibility" }
                    if let Some(note) = &ra_note {
                        p { class: "crm-muted", role: "status", "{note}" }
                    } else if let Some(done) = &ra_receipt {
                        div { class: "crm-done", role: "status",
                            p { class: "crm-empty-title", "Reassignment recorded" }
                            p { class: "crm-muted",
                                "Lead responsibility changed (lead version {done.version})."
                            }
                            button {
                                class: "crm-btn crm-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    source_at.set(None);
                                    ra_intent.set(None);
                                    ra_intent_for.set(None);
                                    forget_intent(&ra_reload_scope);
                                    ra_owner.set(String::new());
                                    ra_due.set(String::new());
                                    ra_reason.set(String::new());
                                    let mut s = ra_submit;
                                    s.restart();
                                    let mut o = opp_res;
                                    o.restart();
                                },
                                "Reload record"
                            }
                        }
                    } else {
                        label { class: "crm-form-label", r#for: "crm-reassign-owner",
                            "Eligible salesperson"
                            select {
                                id: "crm-reassign-owner",
                                class: "crm-input",
                                value: "{ra_owner_now}",
                                disabled: ra_locked,
                                onchange: move |event| ra_owner.set(event.value()),
                                option { value: "", "Choose colleague" }
                                for recipient in ra_recipients_now.clone() {
                                    option { key: "{recipient.id}", value: "{recipient.id}",
                                        if recipient.name.is_empty() { "{recipient.id}" } else { "{recipient.name}" }
                                    }
                                }
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-reassign-due",
                            "Follow-up due date"
                            input {
                                id: "crm-reassign-due",
                                class: "crm-input",
                                type: "date",
                                value: "{ra_due_now}",
                                disabled: ra_locked,
                                oninput: move |event| ra_due.set(event.value()),
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-reassign-reason",
                            "Reason"
                            input {
                                id: "crm-reassign-reason",
                                class: "crm-input",
                                value: "{ra_reason_now}",
                                disabled: ra_locked,
                                oninput: move |event| ra_reason.set(event.value()),
                            }
                        }
                        if let Some(note) = &ra_purchase_note {
                            p { class: "crm-muted", role: "status", "{note}" }
                        }
                        if let Some(message) = &ra_validation_now {
                            p { class: "crm-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &ra_error {
                            {fail_block(error, retry_ra)}
                        }
                        button {
                            class: "crm-btn",
                            type: "button",
                            disabled: ra_locked,
                            onclick: move |_| {
                                let Some(found) = opp_for_ra.clone() else {
                                    return;
                                };
                                if let Some(message) = draft_block(stale, ra_allowed) {
                                    ra_validation.set(Some(message));
                                    return;
                                }
                                if let Some(stale) = ra_intent_for.read().clone() {
                                    if !intent_bound(Some(&stale), &ra_lead_scope) {
                                        ra_validation.set(Some(
                                            "Reload the lead before recording a reassignment."
                                                .to_owned(),
                                        ));
                                        return;
                                    }
                                }
                                if ra_held {
                                    let Some(prev) = ra_intent.read().clone() else {
                                        return;
                                    };
                                    let same = ra_owner.read().trim() == prev.owner_id.as_str()
                                        && ra_due.read().trim() == prev.due_date.as_str()
                                        && ra_reason.read().trim() == prev.reason.as_str();
                                    if same {
                                        ra_validation.set(None);
                                        let mut s = ra_submit;
                                        s.restart();
                                    } else {
                                        ra_validation.set(Some(
                                            "This lead is already being reassigned. Retry the recorded reassignment or reload the record."
                                                .to_owned(),
                                        ));
                                    }
                                    return;
                                }
                                match build_reassign(
                                    &found,
                                    &ra_owner.read(),
                                    &ra_due.read(),
                                    &ra_reason.read(),
                                ) {
                                    Ok(mut change) => {
                                        ra_validation.set(None);
                                        if let Some(prev) = ra_intent.read().clone() {
                                            let mut held = change.clone();
                                            held.intent = prev.intent.clone();
                                            if held == prev && ra_restore {
                                                change.intent = prev.intent;
                                            }
                                        }
                                        let scope =
                                            format!("crm-reassign:{ra_lead_scope}");
                                        let mut plain = change.clone();
                                        plain.intent = String::new();
                                        let fingerprint =
                                            reassign_key(&ra_lead_scope, &plain);
                                        if ra_restore {
                                            if let Some(saved) =
                                                stored_intent(&scope, &fingerprint)
                                            {
                                                change.intent = saved;
                                            }
                                        }
                                        remember_intent(
                                            &scope,
                                            &fingerprint,
                                            &change.intent,
                                        );
                                        ra_intent_for.set(Some(ra_lead_scope.clone()));
                                        ra_intent.set(Some(change));
                                        let mut s = ra_submit;
                                        s.restart();
                                    }
                                    Err(message) => ra_validation.set(Some(message)),
                                }
                            },
                            if ra_submitting { "Reassigning…" } else { "Record reassignment" }
                        }
                    }
                }
            }
            if dq_open || ro_disqualified {
                section { class: "crm-card", aria_label: "Lead outcome",
                    h2 { class: "crm-h2", "Lead outcome" }
                    if dq_open {
                        if let Some(note) = &dq_note {
                            p { class: "crm-muted", role: "status", "{note}" }
                        } else if dq_done {
                            div { class: "crm-done", role: "status",
                                p { class: "crm-empty-title", "Lead disqualified" }
                                p { class: "crm-muted",
                                    "The lead is disqualified (lead version {ls_receipt.as_ref().map(|done| done.version).unwrap_or_default()})."
                                }
                                button {
                                    class: "crm-btn crm-btn-ghost",
                                    type: "button",
                                    onclick: move |_| {
                                        source_at.set(None);
                                        ls_intent.set(None);
                                        forget_intent(&ls_dq_reload_scope);
                                        dq_reason.set(String::new());
                                        let mut s = ls_submit;
                                        s.restart();
                                        let mut o = opp_res;
                                        o.restart();
                                    },
                                    "Reload record"
                                }
                            }
                        } else {
                            if let Some(note) = &dq_purchase_note {
                                p { class: "crm-muted", role: "status", "{note}" }
                            }
                            label { class: "crm-form-label", r#for: "crm-disqualify-reason",
                                "Reason"
                                input {
                                    id: "crm-disqualify-reason",
                                    class: "crm-input",
                                    value: "{dq_reason_now}",
                                    disabled: ls_locked,
                                    oninput: move |event| dq_reason.set(event.value()),
                                }
                            }
                            if ls_action_now.as_deref() == Some("disqualify") {
                                if let Some(message) = &ls_validation_now {
                                    p { class: "crm-error", role: "alert", "{message}" }
                                }
                                if let Some(error) = &ls_error {
                                    {fail_block(error, retry_ls)}
                                }
                            }
                            button {
                                class: "crm-btn",
                                type: "button",
                                disabled: ls_locked,
                                onclick: move |_| {
                                    let Some(found) = opp_for_dq.clone() else {
                                        return;
                                    };
                                    if let Some(message) = draft_block(stale, dq_allowed) {
                                        ls_validation.set(Some(message));
                                        return;
                                    }
                                    if ls_held {
                                        let Some(prev) = ls_intent.read().clone() else {
                                            return;
                                        };
                                        let same = prev.action == "disqualify"
                                            && dq_reason.read().trim() == prev.reason.as_str();
                                        if same {
                                            ls_validation.set(None);
                                            let mut s = ls_submit;
                                            s.restart();
                                        } else {
                                            ls_validation.set(Some(
                                                "This lead is already being changed. Retry the recorded lead change or reload the record."
                                                    .to_owned(),
                                            ));
                                        }
                                        return;
                                    }
                                    match build_disqualify(&found, &dq_reason.read()) {
                                        Ok(mut change) => {
                                            ls_validation.set(None);
                                            if let Some(prev) = ls_intent.read().clone() {
                                                let mut held = change.clone();
                                                held.intent = prev.intent.clone();
                                                if held == prev && ls_restore {
                                                    change.intent = prev.intent;
                                                }
                                            }
                                            let scope = format!(
                                                "crm-lead-state:{dq_lead_scope}:disqualify"
                                            );
                                            let mut plain = change.clone();
                                            plain.intent = String::new();
                                            let fingerprint =
                                                lead_state_key(&dq_lead_scope, &plain);
                                            if ls_restore {
                                                if let Some(saved) =
                                                    stored_intent(&scope, &fingerprint)
                                                {
                                                    change.intent = saved;
                                                }
                                            }
                                            remember_intent(
                                                &scope,
                                                &fingerprint,
                                                &change.intent,
                                            );
                                            ls_intent.set(Some(change));
                                            let mut s = ls_submit;
                                            s.restart();
                                        }
                                        Err(message) => ls_validation.set(Some(message)),
                                    }
                                },
                                if dq_submitting { "Disqualifying…" } else { "Disqualify lead" }

                            }
                        }
                    }
                    if ro_disqualified {
                        if let Some(note) = &ro_note {
                            p { class: "crm-muted", role: "status", "{note}" }
                        } else if ro_done {
                            div { class: "crm-done", role: "status",
                                p { class: "crm-empty-title", "Lead reopened" }
                                p { class: "crm-muted",
                                    "The lead is open again (lead version {ls_receipt.as_ref().map(|done| done.version).unwrap_or_default()})."
                                }
                                button {
                                    class: "crm-btn crm-btn-ghost",
                                    type: "button",
                                    onclick: move |_| {
                                        source_at.set(None);
                                        ls_intent.set(None);
                                        forget_intent(&ls_ro_reload_scope);
                                        ro_reason.set(String::new());
                                        let mut s = ls_submit;
                                        s.restart();
                                        let mut o = opp_res;
                                        o.restart();
                                    },
                                    "Reload record"
                                }
                            }
                        } else {
                            if let Some(note) = &ro_purchase_note {
                                p { class: "crm-muted", role: "status", "{note}" }
                            }
                            label { class: "crm-form-label", r#for: "crm-reopen-reason",
                                "Reason"
                                input {
                                    id: "crm-reopen-reason",
                                    class: "crm-input",
                                    value: "{ro_reason_now}",
                                    disabled: ls_locked,
                                    oninput: move |event| ro_reason.set(event.value()),
                                }
                            }
                            if ls_action_now.as_deref() == Some("reopen") {
                                if let Some(message) = &ls_validation_now {
                                    p { class: "crm-error", role: "alert", "{message}" }
                                }
                                if let Some(error) = &ls_error {
                                    {fail_block(error, retry_ls)}
                                }
                            }
                            button {
                                class: "crm-btn",
                                type: "button",
                                disabled: ls_locked,
                                onclick: move |_| {
                                    let Some(found) = opp_for_ro.clone() else {
                                        return;
                                    };
                                    if let Some(message) = draft_block(stale, ro_allowed) {
                                        ls_validation.set(Some(message));
                                        return;
                                    }
                                    if ls_held {
                                        let Some(prev) = ls_intent.read().clone() else {
                                            return;
                                        };
                                        let same = prev.action == "reopen"
                                            && ro_reason.read().trim() == prev.reason.as_str();
                                        if same {
                                            ls_validation.set(None);
                                            let mut s = ls_submit;
                                            s.restart();
                                        } else {
                                            ls_validation.set(Some(
                                                "This lead is already being changed. Retry the recorded lead change or reload the record."
                                                    .to_owned(),
                                            ));
                                        }
                                        return;
                                    }
                                    match build_reopen(&found, &ro_reason.read()) {
                                        Ok(mut change) => {
                                            ls_validation.set(None);
                                            if let Some(prev) = ls_intent.read().clone() {
                                                let mut held = change.clone();
                                                held.intent = prev.intent.clone();
                                                if held == prev && ls_restore {
                                                    change.intent = prev.intent;
                                                }
                                            }
                                            let scope = format!(
                                                "crm-lead-state:{ro_lead_scope}:reopen"
                                            );
                                            let mut plain = change.clone();
                                            plain.intent = String::new();
                                            let fingerprint =
                                                lead_state_key(&ro_lead_scope, &plain);
                                            if ls_restore {
                                                if let Some(saved) =
                                                    stored_intent(&scope, &fingerprint)
                                                {
                                                    change.intent = saved;
                                                }
                                            }
                                            remember_intent(
                                                &scope,
                                                &fingerprint,
                                                &change.intent,
                                            );
                                            ls_intent.set(Some(change));
                                            let mut s = ls_submit;
                                            s.restart();
                                        }
                                        Err(message) => ls_validation.set(Some(message)),
                                    }
                                },
                                if ro_submitting { "Reopening…" } else { "Reopen lead" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
struct ActPort(Arc<dyn CrmPort>);

impl PartialEq for ActPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn LeadActivityChange(port: ActPort, holding_slug: String, activity_id: String) -> Element {
    ActivityChangePanel(port.0, holding_slug, activity_id)
}

fn change_context_state(
    result: Option<&Result<Option<ActivityChangeContext>, CrmError>>,
    activity_id: &str,
) -> (Option<ActivityChangeContext>, Option<CrmError>, bool) {
    match result {
        None => (None, None, false),
        Some(Ok(Some(found))) if found.activity_id == activity_id => {
            (Some(found.clone()), None, false)
        }
        Some(Ok(Some(_))) => (
            None,
            Some(CrmError::Unavailable(
                "The activity response did not match this activity. Reload the activity."
                    .to_owned(),
            )),
            false,
        ),
        Some(Ok(None)) => (None, None, true),
        Some(Err(error)) => (None, Some(error.clone()), false),
    }
}

#[allow(non_snake_case)]
pub fn ActivityChangePanel(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    activity_id: String,
) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
        activity_id.clone(),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want_id = activity_id.clone();
    let ctx_res = use_resource(move || {
        let p = first.clone();
        let want_id = want_id.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_activity_change_context(&want_id).await)
        }
    });
    let ra_first = port.clone();
    let ra_want_id = activity_id.clone();
    let ra_ctx_res = use_resource(move || {
        let p = ra_first.clone();
        let want_id = ra_want_id.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_activity_reassign_context(&want_id).await)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut reason = use_signal(String::new);
    let mut owner_pick = use_signal(String::new);
    let mut due_pick = use_signal(String::new);
    let mut intent = use_signal(|| None::<ActivityChange>);
    let mut intent_for = use_signal(|| None::<String>);
    let mut held_ra = use_signal(|| None::<ActivityReassign>);
    let mut held_ra_for = use_signal(|| None::<String>);
    let mut validation = use_signal(|| None::<String>);
    let second = port.clone();
    let submit_id = activity_id.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        let submit_id = submit_id.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let held_reassign = held_ra.read().clone();
            let held_change = intent.read().clone();
            let result = if let Some(reassign) = held_reassign {
                p.reassign_activity(&submit_id, &reassign).await.map(Some)
            } else {
                match held_change {
                    Some(change) => p.change_activity(&submit_id, &change).await.map(Some),
                    None => Ok(None),
                }
            };
            (stamp, result)
        }
    });
    let mut source_at = use_signal(|| None::<String>);
    let mut ra_source_at = use_signal(|| None::<String>);
    let purchase_first = port.clone();
    let purchase_act = activity_id.clone();
    let purchase_res = use_resource(move || {
        let p = purchase_first.clone();
        let purchase_act = purchase_act.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_activity_change_purchase(&purchase_act).await)
        }
    });
    let got_ctx_raw = ctx_res.read();
    let got_ctx = tenant_record_current((*got_ctx_raw).as_ref(), &stamp_now);
    let ctx_waiting = got_ctx.is_none();
    let (context, ctx_error, ctx_missing) = change_context_state(got_ctx, &activity_id);
    let got_ra_ctx_raw = ra_ctx_res.read();
    let got_ra_ctx = tenant_record_current((*got_ra_ctx_raw).as_ref(), &stamp_now);
    let ra_context = match got_ra_ctx {
        Some(Ok(Some(found))) if found.activity_id == activity_id => Some(found.clone()),
        _ => None,
    };
    let got_purchase_raw = purchase_res.read();
    let got_purchase = tenant_record_current((*got_purchase_raw).as_ref(), &stamp_now);
    let purchase_ctx: Option<PurchaseContext> = match got_purchase {
        Some(Ok(Some(found))) => Some(found.clone()),
        Some(Ok(None)) => None,
        Some(Err(_)) => Some(denied_purchase_context()),
        None => None,
    };
    let captured_source = source_at.read().clone();
    let stale_change = context
        .as_ref()
        .is_some_and(|found| draft_stale(captured_source.as_deref(), &activity_change_source(found)));
    let captured_ra = ra_source_at.read().clone();
    let stale_ra = ra_context
        .as_ref()
        .is_some_and(|found| draft_stale(captured_ra.as_deref(), &activity_reassign_source(found)));
    use_effect(move || {
        let got_raw = ctx_res.read();
        let stamp = live_stamp.read().clone();
        let got = tenant_record_current((*got_raw).as_ref(), &stamp);
        if let Some(Ok(Some(found))) = got {
            let fingerprint = activity_change_source(found);
            let mut held = source_at;
            if held.read().is_none() {
                held.set(Some(fingerprint));
            }
        }
    });
    use_effect(move || {
        let got_raw = ra_ctx_res.read();
        let stamp = live_stamp.read().clone();
        let got = tenant_record_current((*got_raw).as_ref(), &stamp);
        if let Some(Ok(Some(found))) = got {
            let fingerprint = activity_reassign_source(found);
            let mut held = ra_source_at;
            if held.read().is_none() {
                held.set(Some(fingerprint));
            }
        }
    });
    let reload_activity = Callback::new(move |_: ()| {
        source_at.set(None);
        ra_source_at.set(None);
        let mut c = ctx_res;
        c.restart();
        let mut ra = ra_ctx_res;
        ra.restart();
        let mut p = purchase_res;
        p.restart();
    });
    let act_purchase_ctx = purchase_ctx.clone();
    let submit_key = source_fingerprint(&[stamp_now.clone(), activity_id.clone()]);
    let got_submit_raw = submit.read();
    let got_submit = tenant_record_current((*got_submit_raw).as_ref(), &stamp_now);
    let held_change = intent.read().clone();
    let held_for = intent_for.read().clone();
    let held_bound = held_change.is_some() && held_for.as_deref() == Some(submit_key.as_str());
    let (receipt, submit_error) = match (got_submit, &held_change) {
        (Some(Ok(Some(done))), Some(change))
            if held_bound && activity_change_receipt_matches(done, &activity_id, change) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) if held_bound => (
            None,
            Some(CrmError::Unavailable(
                "The recorded response did not match this change. Retry this change or reload the activity."
                    .to_owned(),
            )),
        ),
        (Some(Err(error)), Some(_)) if held_bound => (None, Some(error.clone())),
        _ => (None, None),
    };
    let held_reassign = held_ra.read().clone();
    let held_ra_for_now = held_ra_for.read().clone();
    let ra_bound =
        held_reassign.is_some() && held_ra_for_now.as_deref() == Some(submit_key.as_str());
    let (ra_receipt, ra_submit_error) = match (got_submit, &held_reassign) {
        (Some(Ok(Some(done))), Some(reassign))
            if ra_bound && activity_reassign_receipt_matches(done, &activity_id, reassign) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) if ra_bound => (
            None,
            Some(CrmError::Unavailable(
                "The recorded response did not match this change. Retry this change or reload the activity."
                    .to_owned(),
            )),
        ),
        (Some(Err(error)), Some(_)) if ra_bound => (None, Some(error.clone())),
        _ => (None, None),
    };
    let (receipt, submit_error) = if ra_bound {
        (ra_receipt, ra_submit_error)
    } else {
        (receipt, submit_error)
    };
    let submitting =
        (held_bound || ra_bound) && matches!(*submit.state().read(), UseResourceState::Pending);
    let held_uncertain = matches!(&submit_error, Some(CrmError::Unavailable(_)));
    let locked = submitting || held_uncertain || stale_change || stale_ra;
    let mut actions = context
        .as_ref()
        .map(activity_change_actions)
        .unwrap_or_default();
    if let Some(ra_found) = &ra_context {
        actions.push(activity_reassign_action(ra_found));
    }
    let picked_now = picked.read().clone();
    let reason_now = reason.read().clone();
    let owner_now = owner_pick.read().clone();
    let due_now = due_pick.read().clone();
    let reassign_owner = if !owner_now.is_empty() {
        owner_now.clone()
    } else {
        ra_context
            .as_ref()
            .and_then(|found| found.owner_id.clone())
            .unwrap_or_default()
    };
    let reassign_due = if !due_now.is_empty() {
        due_now.clone()
    } else {
        ra_context
            .as_ref()
            .and_then(|found| found.due_date.clone())
            .unwrap_or_default()
    };
    let validation_now = validation.read().clone();
    let retry_ctx = Callback::new(move |_: ()| {
        let mut r = ctx_res;
        r.restart();
    });
    let change_definitive = definitive_error(submit_error.as_ref());
    let change_conflict = matches!(submit_error, Some(CrmError::Conflict(_)));
    let act_change_scope = format!("crm-activity-change:{activity_id}");
    let act_change_reload_scope = act_change_scope.clone();
    let act_ra_scope = format!("crm-activity-reassign:{activity_id}");
    let act_ra_reload_scope = act_ra_scope.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if change_definitive {
            intent.set(None);
            intent_for.set(None);
            held_ra.set(None);
            held_ra_for.set(None);
            forget_intent(&act_change_scope);
            forget_intent(&act_ra_scope);
        }
        let mut r = submit;
        r.restart();
        if change_conflict {
            let mut c = ctx_res;
            c.restart();
            let mut ra = ra_ctx_res;
            ra.restart();
        }
    });
    let ctx_for_submit = context.clone();
    let ra_ctx_for_submit = ra_context.clone();
    let activity_for_submit = activity_id.clone();
    let act_submit_key = submit_key.clone();
    let uncertain_for_submit = held_uncertain;
    let change_restore = restore_intent(submit_error.as_ref());
    rsx! {
        section { class: "crm-card", aria_label: "Change activity",
            h2 { class: "crm-h2", "Change activity" }
            if ctx_waiting {
                p { class: "crm-muted", "Loading…" }
            }
            if let Some(error) = &ctx_error {
                {fail_block(error, retry_ctx)}
            }
            if ctx_missing {
                {not_found("Activity not found")}
            }
            if let Some(found_ctx) = &context {
                if found_ctx.status != "open" {
                    p { class: "crm-muted", role: "status",
                        "This activity is {found_ctx.status} and can no longer be changed."
                    }
                } else if let Some(done) = &receipt {
                    div { class: "crm-done", role: "status",
                        p { class: "crm-empty-title", "Change recorded" }
                        p { class: "crm-muted",
                            "New status: {done.status} (activity version {done.version})."
                        }
                        button {
                            class: "crm-btn crm-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                intent.set(None);
                                intent_for.set(None);
                                forget_intent(&act_change_reload_scope);
                                forget_intent(&act_ra_reload_scope);
                                held_ra.set(None);
                                held_ra_for.set(None);
                                picked.set(None);
                                reason.set(String::new());
                                owner_pick.set(String::new());
                                due_pick.set(String::new());
                                let mut s = submit;
                                s.restart();
                                let mut c = ctx_res;
                                c.restart();
                                let mut ra = ra_ctx_res;
                                ra.restart();
                            },
                            "Reload activity"
                        }
                    }
                } else {
                    if stale_change || stale_ra {
                        p { class: "crm-error", role: "alert", "{SOURCE_CHANGED_TEXT}" }
                        div { class: "crm-actions",
                            button {
                                class: "crm-btn crm-btn-ghost",
                                type: "button",
                                onclick: move |_| reload_activity.call(()),
                                "Reload activity"
                            }
                        }
                    }
                    div { class: "crm-actions", role: "group", aria_label: "Activity actions",
                        for act in actions.clone() {
                            button {
                                key: "{act.action}",
                                type: "button",
                                class: if picked_now.as_ref() == Some(&act.action) {
                                    "crm-action crm-action-active"
                                } else {
                                    "crm-action"
                                },
                                aria_pressed: if picked_now.as_ref() == Some(&act.action) {
                                    "true"
                                } else {
                                    "false"
                                },
                                disabled: !act.ready || locked,
                                onclick: move |_| {
                                    picked.set(Some(act.action.clone()));
                                    validation.set(None);
                                },
                                span { class: "crm-row-title", "{act.label}" }
                                span { class: "crm-row-sub",
                                    "Moves to {stage_label(&act.target)}"
                                }
                                if !act.ready && !act.blocked.is_empty() {
                                    span { class: "crm-action-note", "{act.blocked}" }
                                }
                            }
                        }
                    }
                    label { class: "crm-form-label", r#for: "crm-act-change-reason",
                        "Reason"
                        input {
                            id: "crm-act-change-reason",
                            class: "crm-input",
                            value: "{reason_now}",
                            disabled: locked,
                            oninput: move |event| reason.set(event.value()),
                        }
                    }
                    if picked_now.as_deref() == Some("reassign") {
                        label { class: "crm-form-label", r#for: "crm-act-reassign-owner",
                            "Responsible salesperson"
                            select {
                                id: "crm-act-reassign-owner",
                                class: "crm-input",
                                value: "{reassign_owner}",
                                disabled: locked,
                                onchange: move |event| owner_pick.set(event.value()),
                                option { value: "", "Choose salesperson" }
                                for person in ra_context.as_ref().map(|found| found.recipients.clone()).unwrap_or_default() {
                                    option { key: "{person.id}", value: "{person.id}",
                                        if person.name.is_empty() { "{person.id}" } else { "{person.name}" }
                                    }
                                }
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-act-reassign-due",
                            "Due date"
                            input {
                                id: "crm-act-reassign-due",
                                class: "crm-input",
                                r#type: "date",
                                value: "{reassign_due}",
                                disabled: locked,
                                oninput: move |event| due_pick.set(event.value()),
                            }
                        }
                    }
                    if let Some(action) = &picked_now {
                        if let Some(note) = activity_purchase_block(purchase_ctx.as_ref(), action) {
                            p { class: "crm-muted", role: "status", "{note}" }
                        }
                    }
                    if let Some(message) = &validation_now {
                        p { class: "crm-error", role: "alert", "{message}" }
                    }
                    if let Some(error) = &submit_error {
                        {fail_block(error, retry_submit)}
                    }
                    button {
                        class: "crm-btn",
                        type: "button",
                        disabled: locked,
                        onclick: move |_| {
                            let Some(found) = ctx_for_submit.clone() else {
                                return;
                            };
                            let stale_bound = intent_for
                                .read()
                                .clone()
                                .is_some_and(|held| held != act_submit_key)
                                || held_ra_for
                                    .read()
                                    .clone()
                                    .is_some_and(|held| held != act_submit_key);
                            if stale_bound {
                                intent.set(None);
                                intent_for.set(None);
                                held_ra.set(None);
                                held_ra_for.set(None);
                            }
                            if let Some(action) = picked.read().clone() {
                                if let Some(message) = draft_block(
                                    stale_change || stale_ra,
                                    activity_purchase_block(act_purchase_ctx.as_ref(), &action)
                                        .is_none(),
                                ) {
                                    validation.set(Some(message));
                                    return;
                                }
                            }
                            let owner_value = {
                                let now = owner_pick.read().clone();
                                if !now.is_empty() {
                                    now
                                } else {
                                    ra_ctx_for_submit
                                        .as_ref()
                                        .and_then(|ra| ra.owner_id.clone())
                                        .unwrap_or_default()
                                }
                            };
                            let due_value = {
                                let now = due_pick.read().clone();
                                if !now.is_empty() {
                                    now
                                } else {
                                    ra_ctx_for_submit
                                        .as_ref()
                                        .and_then(|ra| ra.due_date.clone())
                                        .unwrap_or_default()
                                }
                            };
                            if uncertain_for_submit {
                                let Some(action) = picked.read().clone() else {
                                    validation.set(Some(
                                        "Choose an action first.".to_owned(),
                                    ));
                                    return;
                                };
                                let same = if action == "reassign" {
                                    match held_ra.read().clone() {
                                        Some(prev) => {
                                            owner_value.trim() == prev.owner_id.as_str()
                                                && due_value.trim() == prev.due_date.as_str()
                                                && reason.read().trim() == prev.reason.as_str()
                                        }
                                        None => false,
                                    }
                                } else {
                                    match intent.read().clone() {
                                        Some(prev) => {
                                            action == prev.action
                                                && reason.read().trim() == prev.reason.as_str()
                                        }
                                        None => false,
                                    }
                                };
                                if same {
                                    validation.set(None);
                                    let mut s = submit;
                                    s.restart();
                                } else {
                                    validation.set(Some(
                                        "This change is already being recorded. Retry the recorded change or reload the activity."
                                            .to_owned(),
                                    ));
                                }
                                return;
                            }
                            let Some(action) = picked.read().clone() else {
                                validation.set(Some(
                                    "Choose an action first.".to_owned(),
                                ));
                                return;
                            };
                            if action == "reassign" {
                                let Some(ra_found) = ra_ctx_for_submit.clone() else {
                                    validation.set(Some(
                                        "Reload the activity before recording a change."
                                            .to_owned(),
                                    ));
                                    return;
                                };
                                match build_activity_reassign(
                                    &ra_found,
                                    &owner_value,
                                    &due_value,
                                    &reason.read(),
                                ) {
                                    Ok(mut change) => {
                                        validation.set(None);
                                        if let Some(prev) = held_ra.read().clone() {
                                            let mut held = change.clone();
                                            held.intent = prev.intent.clone();
                                            if held == prev && change_restore {
                                                change.intent = prev.intent;
                                            }
                                        }
                                        let mut plain = change.clone();
                                        plain.intent = String::new();
                                        let fingerprint =
                                            activity_reassign_key(&activity_for_submit, &plain);
                                        let scope =
                                            format!("crm-activity-reassign:{activity_for_submit}");
                                        if change_restore {
                                            if let Some(saved) =
                                                stored_intent(&scope, &fingerprint)
                                            {
                                                change.intent = saved;
                                            }
                                        }
                                        remember_intent(&scope, &fingerprint, &change.intent);
                                        held_ra_for.set(Some(act_submit_key.clone()));
                                        held_ra.set(Some(change));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => validation.set(Some(message)),
                                }
                                return;
                            }
                            match build_activity_change(&found, &action, &reason.read()) {
                                Ok(mut change) => {
                                    validation.set(None);
                                    if let Some(prev) = intent.read().clone() {
                                        let mut held = change.clone();
                                        held.intent = prev.intent.clone();
                                        if held == prev && change_restore {
                                            change.intent = prev.intent;
                                        }
                                    }
                                    let mut plain = change.clone();
                                    plain.intent = String::new();
                                    let fingerprint =
                                        activity_change_key(&activity_for_submit, &plain);
                                    let scope =
                                        format!("crm-activity-change:{activity_for_submit}");
                                    if change_restore {
                                        if let Some(saved) = stored_intent(&scope, &fingerprint) {
                                            change.intent = saved;
                                        }
                                    }
                                    remember_intent(&scope, &fingerprint, &change.intent);
                                    intent_for.set(Some(act_submit_key.clone()));
                                    intent.set(Some(change));
                                    let mut s = submit;
                                    s.restart();
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        },
                        if submitting { "Recording…" } else { "Record change" }
                    }
                    if picked_now.is_none() {
                        p { class: "crm-muted",
                            "Choose an action, add a reason, then record the change."
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn LeadGuestLink(port: ActPort, holding_slug: String, lead_id: String) -> Element {
    LeadGuestLinkPanel(port.0, holding_slug, lead_id)
}

#[allow(non_snake_case)]
pub fn LeadGuestLinkPanel(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    lead_id: String,
) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
        lead_id.clone(),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want_lead = lead_id.clone();
    let ctx_res = use_resource(move || {
        let p = first.clone();
        let want_lead = want_lead.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_lead_guest_context(&want_lead).await)
        }
    });
    let mut guest = use_signal(String::new);
    let mut evidence = use_signal(String::new);
    let mut sharing = use_signal(String::new);
    let mut intent = use_signal(|| None::<IdentityLinkGuest>);
    let mut intent_for = use_signal(|| None::<String>);
    let mut validation = use_signal(|| None::<String>);
    let second = port.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        async move {
            let held_link = intent.read().clone();
            match held_link {
                Some(link) => p.link_identity_guest(&link).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut source_at = use_signal(|| None::<String>);
    let purchase_first = port.clone();
    let purchase_lead = lead_id.clone();
    let purchase_res = use_resource(move || {
        let p = purchase_first.clone();
        let purchase_lead = purchase_lead.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_opportunity_purchase(&purchase_lead).await)
        }
    });
    let got_ctx_raw = ctx_res.read();
    let got_ctx = tenant_record_current((*got_ctx_raw).as_ref(), &stamp_now);
    let ctx_waiting = got_ctx.is_none();
    let (context, ctx_error, ctx_missing) = match got_ctx {
        None => (None, None, false),
        Some(Ok(Some(found))) if found.lead_id == lead_id => {
            (Some(found.clone()), None, false)
        }
        Some(Ok(Some(_))) => (
            None,
            Some(CrmError::Unavailable(
                "The lead response did not match this lead. Reload the lead.".to_owned(),
            )),
            false,
        ),
        Some(Ok(None)) => (None, None, true),
        Some(Err(error)) => (None, Some(error.clone()), false),
    };
    let got_submit = submit.read();
    let held_link = intent.read().clone();
    let held_for = intent_for.read().clone();
    let held_bound = held_link.is_some() && held_for.as_deref() == Some(lead_id.as_str());
    let (receipt, submit_error) = match ((*got_submit).as_ref(), &held_link) {
        (Some(Ok(Some(done))), Some(link))
            if held_bound && identity_link_guest_receipt_matches(done, link) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) if held_bound => (
            None,
            Some(CrmError::Unavailable(
                "The recorded response did not match this guest link. Retry this link or reload the lead."
                    .to_owned(),
            )),
        ),
        (Some(Err(error)), Some(_)) if held_bound => (None, Some(error.clone())),
        _ => (None, None),
    };
    let got_purchase_raw = purchase_res.read();
    let got_purchase = tenant_record_current((*got_purchase_raw).as_ref(), &stamp_now);
    let purchase_ctx: Option<PurchaseContext> = match got_purchase {
        Some(Ok(Some(found))) => Some(found.clone()),
        Some(Ok(None)) => None,
        Some(Err(_)) => Some(denied_purchase_context()),
        None => None,
    };
    let purchase_note = guest_link_purchase_block(purchase_ctx.as_ref());
    let guest_allowed = purchase_note.is_none();
    let captured_source = source_at.read().clone();
    let stale = context
        .as_ref()
        .is_some_and(|found| draft_stale(captured_source.as_deref(), &lead_guest_source(found)));
    use_effect(move || {
        let got_raw = ctx_res.read();
        let stamp = live_stamp.read().clone();
        let got = tenant_record_current((*got_raw).as_ref(), &stamp);
        if let Some(Ok(Some(found))) = got {
            let fingerprint = lead_guest_source(found);
            let mut held = source_at;
            if held.read().is_none() {
                held.set(Some(fingerprint));
            }
        }
    });
    let reload_lead = Callback::new(move |_: ()| {
        source_at.set(None);
        let mut c = ctx_res;
        c.restart();
        let mut p = purchase_res;
        p.restart();
    });
    let submitting =
        held_bound && matches!(*submit.state().read(), UseResourceState::Pending);
    let held_uncertain = matches!(&submit_error, Some(CrmError::Unavailable(_)));
    let locked = submitting || held_uncertain || stale || purchase_note.is_some();
    let block_note = context.as_ref().and_then(lead_guest_link_block);
    let candidates_now: Vec<LeadGuestCandidate> = context
        .as_ref()
        .map(|found| found.candidates.clone())
        .unwrap_or_default();
    let guest_now = guest.read().clone();
    let evidence_now = evidence.read().clone();
    let sharing_now = sharing.read().clone();
    let validation_now = validation.read().clone();
    let retry_ctx = Callback::new(move |_: ()| {
        let mut r = ctx_res;
        r.restart();
    });
    let link_definitive = definitive_error(submit_error.as_ref());
    let link_conflict = matches!(submit_error, Some(CrmError::Conflict(_)));
    let guest_scope = format!("crm-lead-guest-link:{lead_id}");
    let guest_reload_scope = guest_scope.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if link_definitive {
            intent.set(None);
            intent_for.set(None);
            forget_intent(&guest_scope);
        }
        let mut s = submit;
        s.restart();
        if link_conflict {
            let mut c = ctx_res;
            c.restart();
        }
    });
    let ctx_for_submit = context.clone();
    let lead_for_submit = lead_id.clone();
    let uncertain_for_submit = held_uncertain;
    let link_restore = restore_intent(submit_error.as_ref());
    rsx! {
        section { class: "crm-card", aria_label: "Review PMS guest link",
            h2 { class: "crm-h2", "Review PMS guest link" }
            if ctx_waiting {
                p { class: "crm-muted", "Loading…" }
            }
            if let Some(error) = &ctx_error {
                {fail_block(error, retry_ctx)}
            }
            if ctx_missing {
                {not_found("Lead not found")}
            }
            if let Some(_found_ctx) = &context {
                if let Some(note) = &block_note {
                    p { class: "crm-muted", role: "status", "{note}" }
                    p { class: "crm-muted", "Hotel service history stays private until sharing is granted." }
                } else if let Some(done) = &receipt {
                    div { class: "crm-done", role: "status",
                        p { class: "crm-empty-title", "Guest link recorded" }
                        p { class: "crm-muted",
                            "Linked to contact {done.id} (version {done.version})."
                        }
                        button {
                            class: "crm-btn crm-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                intent.set(None);
                                intent_for.set(None);
                                forget_intent(&guest_reload_scope);
                                guest.set(String::new());
                                evidence.set(String::new());
                                sharing.set(String::new());
                                let mut s = submit;
                                s.restart();
                                let mut c = ctx_res;
                                c.restart();
                            },
                            "Reload lead"
                        }
                    }
                } else {
                    if stale {
                        p { class: "crm-error", role: "alert", "{SOURCE_CHANGED_TEXT}" }
                        div { class: "crm-actions",
                            button {
                                class: "crm-btn crm-btn-ghost",
                                type: "button",
                                onclick: move |_| reload_lead.call(()),
                                "Reload lead"
                            }
                        }
                    }
                    if let Some(note) = &purchase_note {
                        p { class: "crm-muted", role: "status", "{note}" }
                    }
                    label { class: "crm-form-label", r#for: "crm-lead-guest",
                        "PMS guest"
                        select {
                            id: "crm-lead-guest",
                            class: "crm-input",
                            value: "{guest_now}",
                            disabled: locked,
                            onchange: move |event| guest.set(event.value()),
                            option { value: "", "Select guest" }
                            for candidate in candidates_now.clone() {
                                option {
                                    key: "{candidate.id}",
                                    value: "{candidate.id}",
                                    "{guest_candidate_label(&candidate)}"
                                }
                            }
                        }
                    }
                    label { class: "crm-form-label", r#for: "crm-lead-guest-evidence",
                        "Identity review evidence"
                        textarea {
                            id: "crm-lead-guest-evidence",
                            class: "crm-input crm-area",
                            value: "{evidence_now}",
                            disabled: locked,
                            oninput: move |event| evidence.set(event.value()),
                        }
                    }
                    label { class: "crm-form-label", r#for: "crm-lead-guest-sharing",
                        "Guest service-history authorization evidence (optional)"
                        input {
                            id: "crm-lead-guest-sharing",
                            class: "crm-input",
                            value: "{sharing_now}",
                            disabled: locked,
                            oninput: move |event| sharing.set(event.value()),
                        }
                    }
                    p { class: "crm-muted",
                        "Without authority evidence, the identity link is retained but hotel history stays private."
                    }
                    if let Some(message) = &validation_now {
                        p { class: "crm-error", role: "alert", "{message}" }
                    }
                    if let Some(error) = &submit_error {
                        {fail_block(error, retry_submit)}
                    }
                    button {
                        class: "crm-btn",
                        type: "button",
                        disabled: locked,
                        onclick: move |_| {
                            let Some(found) = ctx_for_submit.clone() else {
                                return;
                            };
                            if let Some(message) = draft_block(stale, guest_allowed) {
                                validation.set(Some(message));
                                return;
                            }
                            if let Some(stale) = intent_for.read().clone() {
                                if stale != lead_for_submit {
                                    validation.set(Some(
                                        "Reload the lead before confirming this link.".to_owned(),
                                    ));
                                    return;
                                }
                            }
                            if uncertain_for_submit {
                                let Some(prev) = intent.read().clone() else {
                                    return;
                                };
                                let same = guest.read().trim() == prev.guest_id.as_str()
                                    && evidence.read().trim() == prev.evidence.as_str()
                                    && sharing.read().trim()
                                        == prev.sharing_evidence.as_deref().unwrap_or("");
                                if same {
                                    validation.set(None);
                                    let mut s = submit;
                                    s.restart();
                                } else {
                                    validation.set(Some(
                                        "This guest link is already being recorded. Retry the recorded link or reload the lead."
                                            .to_owned(),
                                    ));
                                }
                                return;
                            }
                            match build_lead_guest_link(
                                &found,
                                &guest.read(),
                                &evidence.read(),
                                &sharing.read(),
                            ) {
                                Ok(mut link) => {
                                    validation.set(None);
                                    if let Some(prev) = intent.read().clone() {
                                        let mut held = link.clone();
                                        held.intent = prev.intent.clone();
                                        if held == prev && link_restore {
                                            link.intent = prev.intent;
                                        }
                                    }
                                    let mut plain = link.clone();
                                    plain.intent = String::new();
                                    let fingerprint = identity_link_guest_key(&plain);
                                    let scope =
                                        format!("crm-lead-guest-link:{lead_for_submit}");
                                    if link_restore {
                                        if let Some(saved) = stored_intent(&scope, &fingerprint) {
                                            link.intent = saved;
                                        }
                                    }
                                    remember_intent(&scope, &fingerprint, &link.intent);
                                    intent_for.set(Some(lead_for_submit.clone()));
                                    intent.set(Some(link));
                                    let mut s = submit;
                                    s.restart();
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        },
                        if submitting { "Recording…" } else { "Confirm guest link" }
                    }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "crm-empty",
            p { class: "crm-empty-title", "{title}" }
            p { class: "crm-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
#[allow(non_snake_case)]
pub fn IdentitiesPanel(port: Arc<dyn CrmPort>, holding_slug: String) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let ids_res = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_identities().await)
        }
    });
    let mut acc_kind = use_signal(|| "business".to_owned());
    let mut acc_name = use_signal(String::new);
    let mut acc_intent = use_signal(|| None::<IdentityAccountCreate>);
    let mut acc_validation = use_signal(|| None::<String>);
    let second = port.clone();
    let acc_submit = use_resource(move || {
        let p = second.clone();
        async move {
            let held_change = acc_intent.read().clone();
            match held_change {
                Some(change) => p.create_identity_account(&change).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut con_account = use_signal(String::new);
    let mut con_name = use_signal(String::new);
    let mut con_detail = use_signal(String::new);
    let mut con_intent = use_signal(|| None::<IdentityContactCreate>);
    let mut con_validation = use_signal(|| None::<String>);
    let third = port.clone();
    let con_submit = use_resource(move || {
        let p = third.clone();
        async move {
            let held_change = con_intent.read().clone();
            match held_change {
                Some(change) => p.create_identity_contact(&change).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut fin_account = use_signal(String::new);
    let mut fin_customer = use_signal(String::new);
    let mut fin_evidence = use_signal(String::new);
    let mut fin_intent = use_signal(|| None::<IdentityLinkFinance>);
    let mut fin_validation = use_signal(|| None::<String>);
    let fourth = port.clone();
    let fin_submit = use_resource(move || {
        let p = fourth.clone();
        async move {
            let held_change = fin_intent.read().clone();
            match held_change {
                Some(change) => p.link_identity_finance(&change).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut gst_contact = use_signal(String::new);
    let mut gst_guest = use_signal(String::new);
    let mut gst_property = use_signal(String::new);
    let mut gst_evidence = use_signal(String::new);
    let mut gst_sharing = use_signal(String::new);
    let mut gst_intent = use_signal(|| None::<IdentityLinkGuest>);
    let mut gst_validation = use_signal(|| None::<String>);
    let fifth = port.clone();
    let gst_submit = use_resource(move || {
        let p = fifth.clone();
        async move {
            let held_change = gst_intent.read().clone();
            match held_change {
                Some(change) => p.link_identity_guest(&change).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut shr_link = use_signal(String::new);
    let mut shr_state = use_signal(|| "granted".to_owned());
    let mut shr_evidence = use_signal(String::new);
    let mut shr_intent = use_signal(|| None::<IdentityGuestSharing>);
    let mut shr_validation = use_signal(|| None::<String>);
    let sixth = port.clone();
    let shr_submit = use_resource(move || {
        let p = sixth.clone();
        async move {
            let held_change = shr_intent.read().clone();
            match held_change {
                Some(change) => p.change_guest_sharing(&change).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut hist_for = use_signal(|| None::<String>);
    let seventh = port.clone();
    let hist_res = use_resource(move || {
        let p = seventh.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let want = hist_for.read().clone();
            let key = source_fingerprint(&[stamp, want.clone().unwrap_or_default()]);
            let result = match want {
                Some(contact_id) => p.get_guest_history(&contact_id).await.map(Some),
                None => Ok(None),
            };
            (key, result)
        }
    });
    let mut source_at = use_signal(|| None::<String>);
    let purchase_first = port.clone();
    let purchase_res = use_resource(move || {
        let p = purchase_first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_identities_purchase().await)
        }
    });
    let got_ids_raw = ids_res.read();
    let got_ids = tenant_record_current((*got_ids_raw).as_ref(), &stamp_now);
    let (identities, ids_error) = match got_ids {
        None => (None, None),
        Some(Ok(found)) => (Some(found.clone()), None),
        Some(Err(error)) => (None, Some(error.clone())),
    };
    let got_purchase_raw = purchase_res.read();
    let got_purchase = tenant_record_current((*got_purchase_raw).as_ref(), &stamp_now);
    let purchase_ctx: Option<PurchaseContext> = match got_purchase {
        Some(Ok(Some(found))) => Some(found.clone()),
        Some(Ok(None)) => None,
        Some(Err(_)) => Some(denied_purchase_context()),
        None => None,
    };
    let captured_source = source_at.read().clone();
    let stale = identities
        .as_ref()
        .is_some_and(|found| draft_stale(captured_source.as_deref(), &identities_source(found)));
    use_effect(move || {
        let got_raw = ids_res.read();
        let stamp = live_stamp.read().clone();
        let got = tenant_record_current((*got_raw).as_ref(), &stamp);
        if let Some(Ok(found)) = got {
            let fingerprint = identities_source(found);
            let mut held = source_at;
            if held.read().is_none() {
                held.set(Some(fingerprint));
            }
        }
    });
    let reload_ids = Callback::new(move |_: ()| {
        source_at.set(None);
        let mut r = ids_res;
        r.restart();
        let mut p = purchase_res;
        p.restart();
    });
    let acc_purchase_note = identity_purchase_block(purchase_ctx.as_ref(), "create-account");
    let con_purchase_note = identity_purchase_block(purchase_ctx.as_ref(), "create-contact");
    let fin_purchase_note = identity_purchase_block(purchase_ctx.as_ref(), "link-finance");
    let gst_purchase_note = identity_purchase_block(purchase_ctx.as_ref(), "link-guest");
    let acc_allowed = acc_purchase_note.is_none();
    let con_allowed = con_purchase_note.is_none();
    let fin_allowed = fin_purchase_note.is_none();
    let gst_allowed = gst_purchase_note.is_none();
    let ids_waiting = got_ids.is_none();
    let acc_intent_now = acc_intent.read().clone();
    let acc_want = acc_intent_now
        .as_ref()
        .map(|change| format!("account-{}", identity_account_key(change)));
    let acc_got = acc_submit.read();
    let (acc_receipt, acc_error) = match (
        (*acc_got).as_ref(),
        acc_intent_now.as_ref(),
        acc_want.as_ref(),
    ) {
        (Some(Ok(Some(done))), Some(_), Some(want)) if done.id == *want => {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_), _) => (
            None,
            Some(CrmError::Unavailable(
                "The recorded response did not match this identity change. Retry this change or reload the identities."
                    .to_owned(),
            )),
        ),
        (Some(Err(error)), Some(_), _) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let acc_submitting =
        acc_intent_now.is_some() && matches!(*acc_submit.state().read(), UseResourceState::Pending);
    let acc_held = matches!(&acc_error, Some(CrmError::Unavailable(_)));
    let acc_locked = acc_submitting || acc_held;
    let con_intent_now = con_intent.read().clone();
    let con_want = con_intent_now
        .as_ref()
        .map(|change| format!("contact-{}", identity_contact_key(change)));
    let con_got = con_submit.read();
    let (con_receipt, con_error) = match (
        (*con_got).as_ref(),
        con_intent_now.as_ref(),
        con_want.as_ref(),
    ) {
        (Some(Ok(Some(done))), Some(_), Some(want)) if done.id == *want => {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_), _) => (
            None,
            Some(CrmError::Unavailable(
                "The recorded response did not match this identity change. Retry this change or reload the identities."
                    .to_owned(),
            )),
        ),
        (Some(Err(error)), Some(_), _) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let con_submitting =
        con_intent_now.is_some() && matches!(*con_submit.state().read(), UseResourceState::Pending);
    let con_held = matches!(&con_error, Some(CrmError::Unavailable(_)));
    let con_locked = con_submitting || con_held;
    let fin_intent_now = fin_intent.read().clone();
    let fin_got = fin_submit.read();
    let (fin_receipt, fin_error) = match ((*fin_got).as_ref(), fin_intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(change)) if done.id == change.account_id => {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(CrmError::Unavailable(
                "The recorded response did not match this identity change. Retry this change or reload the identities."
                    .to_owned(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let fin_submitting =
        fin_intent_now.is_some() && matches!(*fin_submit.state().read(), UseResourceState::Pending);
    let fin_held = matches!(&fin_error, Some(CrmError::Unavailable(_)));
    let fin_locked = fin_submitting || fin_held;
    let gst_intent_now = gst_intent.read().clone();
    let gst_got = gst_submit.read();
    let (gst_receipt, gst_error) = match ((*gst_got).as_ref(), gst_intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(change)) if done.id == change.contact_id => {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(CrmError::Unavailable(
                "The recorded response did not match this identity change. Retry this change or reload the identities."
                    .to_owned(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let gst_submitting =
        gst_intent_now.is_some() && matches!(*gst_submit.state().read(), UseResourceState::Pending);
    let gst_held = matches!(&gst_error, Some(CrmError::Unavailable(_)));
    let gst_locked = gst_submitting || gst_held;
    let shr_intent_now = shr_intent.read().clone();
    let shr_got = shr_submit.read();
    let (shr_receipt, shr_error) = match ((*shr_got).as_ref(), shr_intent_now.as_ref()) {
        (Some(Ok(Some(done))), Some(change)) if done.id == change.link_id => {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(CrmError::Unavailable(
                "The recorded response did not match this identity change. Retry this change or reload the identities."
                    .to_owned(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let shr_submitting =
        shr_intent_now.is_some() && matches!(*shr_submit.state().read(), UseResourceState::Pending);
    let shr_held = matches!(&shr_error, Some(CrmError::Unavailable(_)));
    let shr_locked = shr_submitting || shr_held;
    let hist_for_now = hist_for.read().clone();
    let hist_key_now =
        source_fingerprint(&[stamp_now.clone(), hist_for_now.clone().unwrap_or_default()]);
    let hist_got_raw = hist_res.read();
    let hist_got = tenant_record_current((*hist_got_raw).as_ref(), &hist_key_now);
    let (hist, hist_error) = match hist_for_now.as_deref() {
        Some(contact_id) => guest_history_state(hist_got, contact_id),
        None => (None, None),
    };
    let hist_loading = hist_for_now.is_some() && hist_got.is_none();
    let create_note = identities.as_ref().and_then(identity_create_block);
    let review_note = identities.as_ref().and_then(identity_review_block);
    let guest_note = identities.as_ref().and_then(identity_guest_block);
    let accounts_now: Vec<IdentityAccount> = identities
        .as_ref()
        .map(|found| found.accounts.clone())
        .unwrap_or_default();
    let contacts_now: Vec<IdentityContact> = identities
        .as_ref()
        .map(|found| found.contacts.clone())
        .unwrap_or_default();
    let customers_now: Vec<QualifyCustomer> = identities
        .as_ref()
        .map(|found| found.customers.clone())
        .unwrap_or_default();
    let guest_links_now: Vec<IdentityGuestLink> = identities
        .as_ref()
        .map(|found| found.guest_links.clone())
        .unwrap_or_default();
    let unlinked_now: Vec<IdentityAccount> = identities
        .as_ref()
        .map(unlinked_accounts)
        .unwrap_or_default();
    let ids_for_acc = identities.clone();
    let ids_for_con = identities.clone();
    let ids_for_fin = identities.clone();
    let ids_for_gst = identities.clone();
    let ids_for_shr = identities.clone();
    let acc_kind_now = acc_kind.read().clone();
    let acc_name_now = acc_name.read().clone();
    let acc_validation_now = acc_validation.read().clone();
    let con_account_now = con_account.read().clone();
    let con_name_now = con_name.read().clone();
    let con_detail_now = con_detail.read().clone();
    let con_validation_now = con_validation.read().clone();
    let fin_account_now = fin_account.read().clone();
    let fin_customer_now = fin_customer.read().clone();
    let fin_evidence_now = fin_evidence.read().clone();
    let fin_validation_now = fin_validation.read().clone();
    let gst_contact_now = gst_contact.read().clone();
    let gst_guest_now = gst_guest.read().clone();
    let gst_property_now = gst_property.read().clone();
    let gst_evidence_now = gst_evidence.read().clone();
    let gst_sharing_now = gst_sharing.read().clone();
    let gst_validation_now = gst_validation.read().clone();
    let shr_link_now = shr_link.read().clone();
    let shr_state_now = shr_state.read().clone();
    let shr_evidence_now = shr_evidence.read().clone();
    let shr_validation_now = shr_validation.read().clone();
    let shr_purchase_note = match shr_state_now.trim() {
        "granted" => guest_sharing_purchase_block(purchase_ctx.as_ref(), true),
        "revoked" => guest_sharing_purchase_block(purchase_ctx.as_ref(), false),
        _ => Some(PURCHASE_BLOCKED_TEXT.to_owned()),
    };
    let shr_allowed = shr_purchase_note.is_none();
    let acc_locked = acc_locked || stale || acc_purchase_note.is_some();
    let con_locked = con_locked || stale || con_purchase_note.is_some();
    let fin_locked = fin_locked || stale || fin_purchase_note.is_some();
    let gst_locked = gst_locked || stale || gst_purchase_note.is_some();
    let shr_locked = shr_locked || stale || shr_purchase_note.is_some();
    let any_locked = acc_locked || con_locked || fin_locked || gst_locked || shr_locked;
    let retry_ids = Callback::new(move |_: ()| {
        let mut r = ids_res;
        r.restart();
    });
    let acc_restore = restore_intent(acc_error.as_ref());
    let con_restore = restore_intent(con_error.as_ref());
    let fin_restore = restore_intent(fin_error.as_ref());
    let gst_restore = restore_intent(gst_error.as_ref());
    let shr_restore = restore_intent(shr_error.as_ref());
    let retry_acc = Callback::new(move |_: ()| {
        acc_validation.set(None);
        if !acc_restore {
            acc_intent.set(None);
            forget_intent("crm-identity-account");
        }
        let mut s = acc_submit;
        s.restart();
    });
    let retry_con = Callback::new(move |_: ()| {
        con_validation.set(None);
        if !con_restore {
            con_intent.set(None);
            forget_intent("crm-identity-contact");
        }
        let mut s = con_submit;
        s.restart();
    });
    let retry_fin = Callback::new(move |_: ()| {
        fin_validation.set(None);
        if !fin_restore {
            fin_intent.set(None);
            forget_intent("crm-identity-link-finance");
        }
        let mut s = fin_submit;
        s.restart();
    });
    let retry_gst = Callback::new(move |_: ()| {
        gst_validation.set(None);
        if !gst_restore {
            gst_intent.set(None);
            forget_intent("crm-identity-guest-link");
        }
        let mut s = gst_submit;
        s.restart();
    });
    let retry_shr = Callback::new(move |_: ()| {
        shr_validation.set(None);
        if !shr_restore {
            shr_intent.set(None);
            forget_intent("crm-identity-guest-sharing");
        }
        let mut s = shr_submit;
        s.restart();
    });
    let retry_hist = Callback::new(move |_: ()| {
        let mut r = hist_res;
        r.restart();
    });
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Prospects and identities", &holding_slug)}
            p { class: "crm-muted", "Prospects stay separate until their customer link is reviewed." }
            if ids_waiting {
                p { class: "crm-muted", "Loading identities…" }
            }
            if let Some(error) = &ids_error {
                {fail_block(error, retry_ids)}
            }
            if let Some(found) = &identities {
                if stale {
                    p { class: "crm-error", role: "alert", "{SOURCE_CHANGED_TEXT}" }
                    div { class: "crm-actions",
                        button {
                            class: "crm-btn crm-btn-ghost",
                            type: "button",
                            onclick: move |_| reload_ids.call(()),
                            "Reload identities"
                        }
                    }
                }
                section { class: "crm-card", "aria-label": "Prospect accounts",
                    h2 { class: "crm-h2", "Prospects" }
                    if accounts_now.is_empty() {
                        p { class: "crm-empty", "No matching records in this scope." }
                    }
                    div { class: "crm-rows",
                        for account in accounts_now.clone() {
                            div { class: "crm-row", key: "{account.id}",
                                span { class: "crm-row-title", "{account.name}" }
                                span { class: "crm-row-sub", "{account_row(&account).sub}" }
                            }
                        }
                    }
                }
                section { class: "crm-card", "aria-label": "Prospect contacts",
                    h2 { class: "crm-h2", "Contacts" }
                    if contacts_now.is_empty() {
                        p { class: "crm-empty", "No matching records in this scope." }
                    }
                    div { class: "crm-rows",
                        for contact in contacts_now.clone() {
                            div { class: "crm-row", key: "{contact.id}",
                                span { class: "crm-row-title", "{contact.name}" }
                                span { class: "crm-row-sub", "{contact_row(found, &contact).sub}" }
                            }
                        }
                    }
                }
                section { class: "crm-card", "aria-label": "New prospect account",
                    h2 { class: "crm-h2", "New prospect account" }
                    if let Some(note) = &create_note {
                        p { class: "crm-action-note", "{note}" }
                    } else {
                        label { class: "crm-form-label", r#for: "crm-identity-account-kind",
                            "Account type"
                            select {
                                id: "crm-identity-account-kind",
                                class: "crm-input",
                                value: "{acc_kind_now}",
                                disabled: acc_locked,
                                onchange: move |event| acc_kind.set(event.value()),
                                option { value: "business", "Business" }
                                option { value: "individual", "Individual" }
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-identity-account-name",
                            "Account name"
                            input {
                                id: "crm-identity-account-name",
                                class: "crm-input",
                                value: "{acc_name_now}",
                                disabled: acc_locked,
                                oninput: move |event| acc_name.set(event.value()),
                            }
                        }
                        if let Some(note) = &acc_purchase_note {
                            p { class: "crm-muted", role: "status", "{note}" }
                        }
                        if let Some(message) = &acc_validation_now {
                            p { class: "crm-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &acc_error {
                            {fail_block(error, retry_acc)}
                        }
                        if let Some(done) = &acc_receipt {
                            p { class: "crm-done", "Account recorded — version {done.version}." }
                        }
                        button {
                            class: "crm-btn",
                            type: "button",
                            disabled: acc_locked,
                            onclick: move |_| {
                                let Some(found) = ids_for_acc.clone() else {
                                    return;
                                };
                                if let Some(message) = draft_block(stale, acc_allowed) {
                                    acc_validation.set(Some(message));
                                    return;
                                }
                                if acc_held {
                                    let Some(prev) = acc_intent.read().clone() else {
                                        return;
                                    };
                                    let same = acc_kind.read().trim() == prev.kind.as_str()
                                        && acc_name.read().trim() == prev.name.as_str();
                                    if same {
                                        acc_validation.set(None);
                                        let mut s = acc_submit;
                                        s.restart();
                                    } else {
                                        acc_validation.set(Some(
                                            "This account is already being recorded. Retry the recorded change or reload the identities."
                                                .to_owned(),
                                        ));
                                    }
                                    return;
                                }
                                match build_identity_account(
                                    &found,
                                    &acc_kind.read(),
                                    &acc_name.read(),
                                ) {
                                    Ok(mut change) => {
                                        acc_validation.set(None);
                                        if let Some(prev) = acc_intent.read().clone() {
                                            let mut held = change.clone();
                                            held.intent = prev.intent.clone();
                                            if held == prev && acc_restore {
                                                change.intent = prev.intent;
                                            }
                                        }
                                        let mut plain = change.clone();
                                        plain.intent = String::new();
                                        let fingerprint = identity_account_key(&plain);
                                        if acc_restore {
                                            if let Some(saved) = stored_intent(
                                                "crm-identity-account",
                                                &fingerprint,
                                            ) {
                                                change.intent = saved;
                                            }
                                        }
                                        remember_intent(
                                            "crm-identity-account",
                                            &fingerprint,
                                            &change.intent,
                                        );
                                        acc_intent.set(Some(change));
                                        let mut s = acc_submit;
                                        s.restart();
                                    }
                                    Err(message) => acc_validation.set(Some(message)),
                                }
                            },
                            if acc_submitting { "Creating…" } else { "Create account" }
                        }
                    }
                }
                section { class: "crm-card", "aria-label": "New prospect contact",
                    h2 { class: "crm-h2", "New contact" }
                    if let Some(note) = &create_note {
                        p { class: "crm-action-note", "{note}" }
                    } else {
                        label { class: "crm-form-label", r#for: "crm-identity-contact-account",
                            "Prospect account"
                            select {
                                id: "crm-identity-contact-account",
                                class: "crm-input",
                                value: "{con_account_now}",
                                disabled: con_locked,
                                onchange: move |event| con_account.set(event.value()),
                                option { value: "", "Select account" }
                                for account in accounts_now.clone() {
                                    option { key: "{account.id}", value: "{account.id}", "{account.name}" }
                                }
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-identity-contact-name",
                            "Contact name"
                            input {
                                id: "crm-identity-contact-name",
                                class: "crm-input",
                                value: "{con_name_now}",
                                disabled: con_locked,
                                oninput: move |event| con_name.set(event.value()),
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-identity-contact-detail",
                            "Contact detail"
                            textarea {
                                id: "crm-identity-contact-detail",
                                class: "crm-input crm-area",
                                value: "{con_detail_now}",
                                disabled: con_locked,
                                oninput: move |event| con_detail.set(event.value()),
                            }
                        }
                        if let Some(note) = &con_purchase_note {
                            p { class: "crm-muted", role: "status", "{note}" }
                        }
                        if let Some(message) = &con_validation_now {
                            p { class: "crm-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &con_error {
                            {fail_block(error, retry_con)}
                        }
                        if let Some(done) = &con_receipt {
                            p { class: "crm-done", "Contact recorded — version {done.version}." }
                        }
                        button {
                            class: "crm-btn",
                            type: "button",
                            disabled: con_locked,
                            onclick: move |_| {
                                let Some(found) = ids_for_con.clone() else {
                                    return;
                                };
                                if let Some(message) = draft_block(stale, con_allowed) {
                                    con_validation.set(Some(message));
                                    return;
                                }
                                if con_held {
                                    let Some(prev) = con_intent.read().clone() else {
                                        return;
                                    };
                                    let same = con_account.read().trim() == prev.account_id.as_str()
                                        && con_name.read().trim() == prev.name.as_str()
                                        && con_detail.read().trim() == prev.detail.as_str();
                                    if same {
                                        con_validation.set(None);
                                        let mut s = con_submit;
                                        s.restart();
                                    } else {
                                        con_validation.set(Some(
                                            "This contact is already being recorded. Retry the recorded change or reload the identities."
                                                .to_owned(),
                                        ));
                                    }
                                    return;
                                }
                                match build_identity_contact(
                                    &found,
                                    &con_account.read(),
                                    &con_name.read(),
                                    &con_detail.read(),
                                ) {
                                    Ok(mut change) => {
                                        con_validation.set(None);
                                        if let Some(prev) = con_intent.read().clone() {
                                            let mut held = change.clone();
                                            held.intent = prev.intent.clone();
                                            if held == prev && con_restore {
                                                change.intent = prev.intent;
                                            }
                                        }
                                        let mut plain = change.clone();
                                        plain.intent = String::new();
                                        let fingerprint = identity_contact_key(&plain);
                                        if con_restore {
                                            if let Some(saved) = stored_intent(
                                                "crm-identity-contact",
                                                &fingerprint,
                                            ) {
                                                change.intent = saved;
                                            }
                                        }
                                        remember_intent(
                                            "crm-identity-contact",
                                            &fingerprint,
                                            &change.intent,
                                        );
                                        con_intent.set(Some(change));
                                        let mut s = con_submit;
                                        s.restart();
                                    }
                                    Err(message) => con_validation.set(Some(message)),
                                }
                            },
                            if con_submitting { "Creating…" } else { "Create contact" }
                        }
                    }
                }
                section { class: "crm-card", "aria-label": "Review Finance customer link",
                    h2 { class: "crm-h2", "Review Finance customer link" }
                    if let Some(note) = &review_note {
                        p { class: "crm-action-note", "{note}" }
                    } else {
                        label { class: "crm-form-label", r#for: "crm-identity-link-account",
                            "Prospect account"
                            select {
                                id: "crm-identity-link-account",
                                class: "crm-input",
                                value: "{fin_account_now}",
                                disabled: fin_locked,
                                onchange: move |event| fin_account.set(event.value()),
                                option { value: "", "Select account" }
                                for account in unlinked_now.clone() {
                                    option { key: "{account.id}", value: "{account.id}", "{account.name}" }
                                }
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-identity-link-customer",
                            "Verified Finance customer"
                            select {
                                id: "crm-identity-link-customer",
                                class: "crm-input",
                                value: "{fin_customer_now}",
                                disabled: fin_locked,
                                onchange: move |event| fin_customer.set(event.value()),
                                option { value: "", "Select customer" }
                                for customer in customers_now.clone() {
                                    option { key: "{customer.id}", value: "{customer.id}", "{customer.name}" }
                                }
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-identity-link-evidence",
                            "Review evidence"
                            textarea {
                                id: "crm-identity-link-evidence",
                                class: "crm-input crm-area",
                                value: "{fin_evidence_now}",
                                disabled: fin_locked,
                                oninput: move |event| fin_evidence.set(event.value()),
                            }
                        }
                        if let Some(note) = &fin_purchase_note {
                            p { class: "crm-muted", role: "status", "{note}" }
                        }
                        if let Some(message) = &fin_validation_now {
                            p { class: "crm-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &fin_error {
                            {fail_block(error, retry_fin)}
                        }
                        if let Some(done) = &fin_receipt {
                            p { class: "crm-done", "Finance customer linked — version {done.version}." }
                        }
                        button {
                            class: "crm-btn",
                            type: "button",
                            disabled: fin_locked,
                            onclick: move |_| {
                                let Some(found) = ids_for_fin.clone() else {
                                    return;
                                };
                                if let Some(message) = draft_block(stale, fin_allowed) {
                                    fin_validation.set(Some(message));
                                    return;
                                }
                                if fin_held {
                                    let Some(prev) = fin_intent.read().clone() else {
                                        return;
                                    };
                                    let same = fin_account.read().trim() == prev.account_id.as_str()
                                        && fin_customer.read().trim() == prev.customer_id.as_str()
                                        && fin_evidence.read().trim() == prev.evidence.as_str();
                                    if same {
                                        fin_validation.set(None);
                                        let mut s = fin_submit;
                                        s.restart();
                                    } else {
                                        fin_validation.set(Some(
                                            "This link is already being recorded. Retry the recorded change or reload the identities."
                                                .to_owned(),
                                        ));
                                    }
                                    return;
                                }
                                match build_identity_link_finance(
                                    &found,
                                    &fin_account.read(),
                                    &fin_customer.read(),
                                    &fin_evidence.read(),
                                ) {
                                    Ok(mut change) => {
                                        fin_validation.set(None);
                                        if let Some(prev) = fin_intent.read().clone() {
                                            let mut held = change.clone();
                                            held.intent = prev.intent.clone();
                                            if held == prev && fin_restore {
                                                change.intent = prev.intent;
                                            }
                                        }
                                        let mut plain = change.clone();
                                        plain.intent = String::new();
                                        let fingerprint = identity_link_finance_key(&plain);
                                        if fin_restore {
                                            if let Some(saved) = stored_intent(
                                                "crm-identity-link-finance",
                                                &fingerprint,
                                            ) {
                                                change.intent = saved;
                                            }
                                        }
                                        remember_intent(
                                            "crm-identity-link-finance",
                                            &fingerprint,
                                            &change.intent,
                                        );
                                        fin_intent.set(Some(change));
                                        let mut s = fin_submit;
                                        s.restart();
                                    }
                                    Err(message) => fin_validation.set(Some(message)),
                                }
                            },
                            if fin_submitting { "Linking…" } else { "Confirm link" }
                        }
                    }
                }
                section { class: "crm-card", "aria-label": "Hotel guest sharing",
                    h2 { class: "crm-h2", "Hotel guest links" }
                    if guest_links_now.is_empty() {
                        p { class: "crm-empty", "No guest links in this scope." }
                    }
                    div { class: "crm-rows",
                        for link in guest_links_now.clone() {
                            div { class: "crm-row", key: "{link.id}",
                                span { class: "crm-row-title", "{guest_link_label(found, &link)}" }
                                span { class: "crm-row-sub", "{link.sharing_state}" }
                                button {
                                    class: "crm-btn crm-btn-ghost",
                                    type: "button",
                                    disabled: guest_history_block(&link).is_some() || hist_loading || any_locked,
                                    onclick: move |_| {
                                        hist_for.set(Some(link.contact_id.clone()));
                                        let mut r = hist_res;
                                        r.restart();
                                    },
                                    "Hotel service history"
                                }
                            }
                        }
                    }
                }
                if hist_for_now.is_some() {
                    section { class: "crm-card", "aria-label": "Authorized hotel service history",
                        h2 { class: "crm-h2", "Authorized hotel service history" }
                        p { class: "crm-muted", "Latest 200 stays in the authorized Company/Branch scope. Revocation is applied on every history request." }
                        if hist_loading {
                            p { class: "crm-muted", "Loading hotel service history…" }
                        }
                        if let Some(error) = &hist_error {
                            {fail_block(error, retry_hist)}
                        }
                        if let Some(shown) = &hist {
                            div { class: "crm-row",
                                span { class: "crm-row-title", "{shown.contact_name}" }
                                span { class: "crm-row-sub", "{identity_account_name(found, &shown.account_id)}" }
                            }
                            if shown.stays.is_empty() {
                                p { class: "crm-empty", "No authorized stays in this scope." }
                            }
                            div { class: "crm-rows",
                                for row in guest_stay_rows(found, shown) {
                                    div { class: "crm-row", key: "{row.id}",
                                        span { class: "crm-row-title", "{row.title}" }
                                        span { class: "crm-row-sub", "{row.sub}" }
                                        span { class: "crm-row-amount", "{row.amount}" }
                                    }
                                }
                            }
                            if shown.has_more {
                                p { class: "crm-muted", "Showing the latest 200 stays." }
                            }
                            button {
                                class: "crm-btn crm-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    hist_for.set(None);
                                    let mut r = hist_res;
                                    r.restart();
                                },
                                "Close history"
                            }
                        }
                    }
                }
                section { class: "crm-card", "aria-label": "Link hotel guest",
                    h2 { class: "crm-h2", "Link hotel guest" }
                    p { class: "crm-muted", "A different reviewer confirms the contact identity. Sharing hotel service history requires separate guest authorization evidence." }
                    if let Some(note) = &guest_note {
                        p { class: "crm-action-note", "{note}" }
                    } else {
                        label { class: "crm-form-label", r#for: "crm-identity-guest-contact",
                            "Contact"
                            select {
                                id: "crm-identity-guest-contact",
                                class: "crm-input",
                                value: "{gst_contact_now}",
                                disabled: gst_locked,
                                onchange: move |event| gst_contact.set(event.value()),
                                option { value: "", "Choose contact" }
                                for contact in contacts_now.clone() {
                                    option { key: "{contact.id}", value: "{contact.id}", "{contact.name}" }
                                }
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-identity-guest-id",
                            "Hotel guest ID"
                            input {
                                id: "crm-identity-guest-id",
                                class: "crm-input",
                                value: "{gst_guest_now}",
                                disabled: gst_locked,
                                oninput: move |event| gst_guest.set(event.value()),
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-identity-guest-property",
                            "Hotel property ID"
                            input {
                                id: "crm-identity-guest-property",
                                class: "crm-input",
                                value: "{gst_property_now}",
                                disabled: gst_locked,
                                oninput: move |event| gst_property.set(event.value()),
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-identity-guest-evidence",
                            "Identity review evidence"
                            textarea {
                                id: "crm-identity-guest-evidence",
                                class: "crm-input crm-area",
                                value: "{gst_evidence_now}",
                                disabled: gst_locked,
                                oninput: move |event| gst_evidence.set(event.value()),
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-identity-guest-sharing",
                            "Guest authorization evidence (optional)"
                            textarea {
                                id: "crm-identity-guest-sharing",
                                class: "crm-input crm-area",
                                value: "{gst_sharing_now}",
                                disabled: gst_locked,
                                oninput: move |event| gst_sharing.set(event.value()),
                            }
                        }
                        if let Some(note) = &gst_purchase_note {
                            p { class: "crm-muted", role: "status", "{note}" }
                        }
                        if let Some(message) = &gst_validation_now {
                            p { class: "crm-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &gst_error {
                            {fail_block(error, retry_gst)}
                        }
                        if let Some(done) = &gst_receipt {
                            p { class: "crm-done", "Hotel guest linked — version {done.version}." }
                        }
                        button {
                            class: "crm-btn",
                            type: "button",
                            disabled: gst_locked,
                            onclick: move |_| {
                                let Some(found) = ids_for_gst.clone() else {
                                    return;
                                };
                                if let Some(message) = draft_block(stale, gst_allowed) {
                                    gst_validation.set(Some(message));
                                    return;
                                }
                                if gst_held {
                                    let Some(prev) = gst_intent.read().clone() else {
                                        return;
                                    };
                                    let same = gst_contact.read().trim() == prev.contact_id.as_str()
                                        && gst_guest.read().trim() == prev.guest_id.as_str()
                                        && gst_property.read().trim() == prev.property_id.as_str()
                                        && gst_evidence.read().trim() == prev.evidence.as_str()
                                        && gst_sharing.read().trim()
                                            == prev.sharing_evidence.as_deref().unwrap_or("");
                                    if same {
                                        gst_validation.set(None);
                                        let mut s = gst_submit;
                                        s.restart();
                                    } else {
                                        gst_validation.set(Some(
                                            "This guest link is already being recorded. Retry the recorded change or reload the identities."
                                                .to_owned(),
                                        ));
                                    }
                                    return;
                                }
                                match build_identity_guest_link(
                                    &found,
                                    &gst_contact.read(),
                                    &gst_guest.read(),
                                    &gst_property.read(),
                                    &gst_evidence.read(),
                                    &gst_sharing.read(),
                                ) {
                                    Ok(mut change) => {
                                        gst_validation.set(None);
                                        if let Some(prev) = gst_intent.read().clone() {
                                            let mut held = change.clone();
                                            held.intent = prev.intent.clone();
                                            if held == prev && gst_restore {
                                                change.intent = prev.intent;
                                            }
                                        }
                                        let mut plain = change.clone();
                                        plain.intent = String::new();
                                        let fingerprint = identity_link_guest_key(&plain);
                                        if gst_restore {
                                            if let Some(saved) = stored_intent(
                                                "crm-identity-guest-link",
                                                &fingerprint,
                                            ) {
                                                change.intent = saved;
                                            }
                                        }
                                        remember_intent(
                                            "crm-identity-guest-link",
                                            &fingerprint,
                                            &change.intent,
                                        );
                                        gst_intent.set(Some(change));
                                        let mut s = gst_submit;
                                        s.restart();
                                    }
                                    Err(message) => gst_validation.set(Some(message)),
                                }
                            },
                            if gst_submitting { "Linking…" } else { "Confirm guest link" }
                        }
                    }
                }
                section { class: "crm-card", "aria-label": "Guest history sharing",
                    h2 { class: "crm-h2", "Guest sharing authority" }
                    if let Some(note) = &guest_note {
                        p { class: "crm-action-note", "{note}" }
                    } else {
                        label { class: "crm-form-label", r#for: "crm-identity-sharing-link",
                            "Guest link"
                            select {
                                id: "crm-identity-sharing-link",
                                class: "crm-input",
                                value: "{shr_link_now}",
                                disabled: shr_locked,
                                onchange: move |event| shr_link.set(event.value()),
                                option { value: "", "Choose link" }
                                for link in guest_links_now.clone() {
                                    option { key: "{link.id}", value: "{link.id}", "{guest_link_label(found, &link)}" }
                                }
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-identity-sharing-state",
                            "Decision"
                            select {
                                id: "crm-identity-sharing-state",
                                class: "crm-input",
                                value: "{shr_state_now}",
                                disabled: shr_locked,
                                onchange: move |event| shr_state.set(event.value()),
                                option { value: "granted", "Authorize service history sharing" }
                                option { value: "revoked", "Revoke sharing" }
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-identity-sharing-evidence",
                            "Authority or withdrawal evidence"
                            textarea {
                                id: "crm-identity-sharing-evidence",
                                class: "crm-input crm-area",
                                value: "{shr_evidence_now}",
                                disabled: shr_locked,
                                oninput: move |event| shr_evidence.set(event.value()),
                            }
                        }
                        if let Some(note) = &shr_purchase_note {
                            p { class: "crm-muted", role: "status", "{note}" }
                        }
                        if let Some(message) = &shr_validation_now {
                            p { class: "crm-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &shr_error {
                            {fail_block(error, retry_shr)}
                        }
                        if let Some(done) = &shr_receipt {
                            p { class: "crm-done", "Sharing decision recorded — version {done.version}." }
                        }
                        button {
                            class: "crm-btn",
                            type: "button",
                            disabled: shr_locked,
                            onclick: move |_| {
                                let Some(found) = ids_for_shr.clone() else {
                                    return;
                                };
                                if let Some(message) = draft_block(stale, shr_allowed) {
                                    shr_validation.set(Some(message));
                                    return;
                                }
                                if shr_held {
                                    let Some(prev) = shr_intent.read().clone() else {
                                        return;
                                    };
                                    let same = shr_link.read().trim() == prev.link_id.as_str()
                                        && shr_state.read().trim() == prev.state.as_str()
                                        && shr_evidence.read().trim() == prev.evidence.as_str();
                                    if same {
                                        shr_validation.set(None);
                                        let mut s = shr_submit;
                                        s.restart();
                                    } else {
                                        shr_validation.set(Some(
                                            "This sharing decision is already being recorded. Retry the recorded change or reload the identities."
                                                .to_owned(),
                                        ));
                                    }
                                    return;
                                }
                                match build_identity_guest_sharing(
                                    &found,
                                    &shr_link.read(),
                                    &shr_state.read(),
                                    &shr_evidence.read(),
                                ) {
                                    Ok(mut change) => {
                                        shr_validation.set(None);
                                        if let Some(prev) = shr_intent.read().clone() {
                                            let mut held = change.clone();
                                            held.intent = prev.intent.clone();
                                            if held == prev && shr_restore {
                                                change.intent = prev.intent;
                                            }
                                        }
                                        let mut plain = change.clone();
                                        plain.intent = String::new();
                                        let fingerprint = guest_sharing_key(&plain);
                                        if shr_restore {
                                            if let Some(saved) = stored_intent(
                                                "crm-identity-guest-sharing",
                                                &fingerprint,
                                            ) {
                                                change.intent = saved;
                                            }
                                        }
                                        remember_intent(
                                            "crm-identity-guest-sharing",
                                            &fingerprint,
                                            &change.intent,
                                        );
                                        shr_intent.set(Some(change));
                                        hist_for.set(None);
                                        let mut s = shr_submit;
                                        s.restart();
                                    }
                                    Err(message) => shr_validation.set(Some(message)),
                                }
                            },
                            if shr_submitting { "Saving…" } else { "Save sharing decision" }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ReportsPanel(port: Arc<dyn CrmPort>, holding_slug: String) -> Element {
    ReportsPanelWithFilters(port, holding_slug, ReportFilters::default())
}

#[allow(non_snake_case)]
pub fn ReportsPanelWithFilters(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    initial: ReportFilters,
) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let f_from = use_signal(|| initial.from.clone().unwrap_or_default());
    let f_to = use_signal(|| initial.to.clone().unwrap_or_default());
    let f_branch = use_signal(String::new);
    let f_property = use_signal(String::new);
    let f_campaign = use_signal(String::new);
    let f_owner = use_signal(String::new);
    let applied = use_signal(|| initial.clone());
    let filter_failed = use_signal(|| None::<String>);
    let first = port.clone();
    let report = use_resource(move || {
        let p = first.clone();
        let filters = applied.read().clone();
        async move {
            let stamp = live_stamp.read().clone();
            let key = source_fingerprint(&[stamp, report_filters_key(&filters)]);
            (key, p.get_report(&filters).await)
        }
    });
    let mut picked_lead = use_signal(|| None::<String>);
    let retry_report = Callback::new(move |_: ()| {
        let mut r = report;
        r.restart();
    });
    let apply = Callback::new(move |_: ()| {
        match build_report_filters(
            &f_from.read().clone(),
            &f_to.read().clone(),
            &f_branch.read().clone(),
            &f_property.read().clone(),
            &f_campaign.read().clone(),
            &f_owner.read().clone(),
        ) {
            Ok(filters) => {
                let mut a = applied;
                a.set(filters);
                let mut f = filter_failed;
                f.set(None);
                let mut picked = picked_lead;
                picked.set(None);
            }
            Err(message) => {
                let mut f = filter_failed;
                f.set(Some(message));
            }
        }
    });
    let report_key_now =
        source_fingerprint(&[stamp_now.clone(), report_filters_key(&applied.read().clone())]);
    let got_raw = report.read();
    let got = tenant_record_current((*got_raw).as_ref(), &report_key_now);
    let ready_view: Option<ReportView> = match got {
        Some(Ok(held)) => Some(held.clone()),
        _ => None,
    };
    let waiting = got.is_none();
    let view_error = match got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let branches = ready_view
        .as_ref()
        .map(|held| held.branches.clone())
        .unwrap_or_default();
    let properties = ready_view
        .as_ref()
        .map(|held| held.properties.clone())
        .unwrap_or_default();
    let campaigns = ready_view
        .as_ref()
        .map(|held| held.campaigns.clone())
        .unwrap_or_default();
    let owners = ready_view
        .as_ref()
        .map(|held| held.owners.clone())
        .unwrap_or_default();
    let show_property = ready_view
        .as_ref()
        .map(|held| held.access.hotel)
        .unwrap_or(true);
    let show_campaign = ready_view
        .as_ref()
        .map(|held| held.access.marketing)
        .unwrap_or(true);
    let blocked = ready_view.as_ref().and_then(report_block);
    let picked_lead_now = picked_lead.read().clone();
    let from_text = f_from.read().clone();
    let to_text = f_to.read().clone();
    let branch_text = f_branch.read().clone();
    let property_text = f_property.read().clone();
    let campaign_text = f_campaign.read().clone();
    let owner_text = f_owner.read().clone();
    let filter_error = filter_failed.read().clone();
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("CRM reports", &holding_slug)}
            section { class: "crm-card", aria_label: "Report filters",
                h2 { class: "crm-h2", "CRM report" }
                p { class: "crm-muted", "Holding-scoped report. Leave dates empty for the default period. Only filters your role can use are offered." }
                label { class: "crm-form-label",
                    "From"
                    input {
                        class: "crm-input",
                        r#type: "date",
                        value: "{from_text}",
                        aria_label: "Report from date",
                        oninput: move |e| {
                            let mut s = f_from;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "crm-form-label",
                    "To"
                    input {
                        class: "crm-input",
                        r#type: "date",
                        value: "{to_text}",
                        aria_label: "Report to date",
                        oninput: move |e| {
                            let mut s = f_to;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "crm-form-label",
                    "Branch"
                    select {
                        class: "crm-input",
                        value: "{branch_text}",
                        aria_label: "Report branch",
                        onchange: move |e| {
                            let mut s = f_branch;
                            s.set(e.value());
                        },
                        option { value: "", "All branches" }
                        for option in branches.iter() {
                            option { key: "{option.id}", value: "{option.id}", "{option.name}" }
                        }
                    }
                }
                if show_property {
                    label { class: "crm-form-label",
                        "Property"
                        select {
                            class: "crm-input",
                            value: "{property_text}",
                            aria_label: "Report property",
                            onchange: move |e| {
                                let mut s = f_property;
                                s.set(e.value());
                            },
                            option { value: "", "All properties" }
                            for option in properties.iter() {
                                option { key: "{option.id}", value: "{option.id}", "{option.name}" }
                            }
                        }
                    }
                }
                if show_campaign {
                    label { class: "crm-form-label",
                        "Campaign"
                        select {
                            class: "crm-input",
                            value: "{campaign_text}",
                            aria_label: "Report campaign",
                            onchange: move |e| {
                                let mut s = f_campaign;
                                s.set(e.value());
                            },
                            option { value: "", "All campaigns" }
                            for option in campaigns.iter() {
                                option { key: "{option.id}", value: "{option.id}", "{option.name}" }
                            }
                        }
                    }
                }
                label { class: "crm-form-label",
                    "Owner"
                    select {
                        class: "crm-input",
                        value: "{owner_text}",
                        aria_label: "Report owner",
                        onchange: move |e| {
                            let mut s = f_owner;
                            s.set(e.value());
                        },
                        option { value: "", "All owners" }
                        for option in owners.iter() {
                            option { key: "{option.id}", value: "{option.id}", "{option.name}" }
                        }
                    }
                }
                div { class: "crm-actions",
                    button {
                        class: "crm-btn",
                        aria_label: "Apply report filters",
                        onclick: move |_| apply.call(()),
                        "Apply filters"
                    }
                }
                if let Some(message) = &filter_error {
                    p { class: "crm-error", role: "alert", "{message}" }
                }
            }
            section { class: "crm-card", aria_label: "CRM report results",
                if waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_report) }
                }
                if let Some(message) = &blocked {
                    div { class: "crm-empty",
                        p { class: "crm-empty-title", "Report unavailable" }
                        p { class: "crm-muted", "{message}" }
                    }
                }
                if let Some(held) = &ready_view {
                    if blocked.is_none() {
                        p { class: "crm-row-title", "{held.from} — {held.to} · Asia/Bangkok" }
                        p { class: "crm-muted", "{report_access_text(&held.access)}" }
                        if held.metrics.is_empty() {
                            div { class: "crm-empty",
                                p { class: "crm-muted", "No report metrics for these filters." }
                            }
                        }
                        div { class: "crm-rows",
                            for metric in held.metrics.iter() {
                                div {
                                    key: "{metric.id}",
                                    class: "crm-row",
                                    span {
                                        span { class: "crm-row-title", "{report_row(metric).title}" }
                                        span { class: "crm-row-sub", "{report_row(metric).sub}" }
                                    }
                                    span { class: "crm-row-amount", "{report_row(metric).amount}" }
                                    for lead_id in report_drilldown_ids(metric) {
                                        button {
                                            key: "drill-{metric.id}-{lead_id}",
                                            class: "crm-btn crm-btn-ghost",
                                            r#type: "button",
                                            aria_label: "Open lead {lead_id}",
                                            onclick: move |_| {
                                                picked_lead.set(Some(lead_id.clone()));
                                            },
                                            "Open lead"
                                        }
                                    }
                                }
                            }
                        }
                        if !held.transitions.is_empty() {
                            h2 { class: "crm-h2", "Transitions" }
                            div { class: "crm-rows",
                                for item in held.transitions.iter() {
                                    div {
                                        key: "transition-{item.name}",
                                        class: "crm-row",
                                        span {
                                            span { class: "crm-row-title", "{item.name}" }
                                            span { class: "crm-row-sub", "{report_break_row(item).sub}" }
                                        }
                                        span { class: "crm-row-amount", "{report_count_text(item.count)}" }
                                        for lead_id in break_drilldown_ids(item) {
                                            button {
                                                key: "drill-transition-{item.name}-{lead_id}",
                                                class: "crm-btn crm-btn-ghost",
                                                r#type: "button",
                                                aria_label: "Open lead {lead_id}",
                                                onclick: move |_| {
                                                    picked_lead.set(Some(lead_id.clone()));
                                                },
                                                "Open lead"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if !held.loss_reasons.is_empty() {
                            h2 { class: "crm-h2", "Loss reasons" }
                            div { class: "crm-rows",
                                for item in held.loss_reasons.iter() {
                                    div {
                                        key: "loss-{item.name}",
                                        class: "crm-row",
                                        span {
                                            span { class: "crm-row-title", "{item.name}" }
                                            span { class: "crm-row-sub", "{report_break_row(item).sub}" }
                                        }
                                        span { class: "crm-row-amount", "{report_count_text(item.count)}" }
                                        for lead_id in break_drilldown_ids(item) {
                                            button {
                                                key: "drill-loss-{item.name}-{lead_id}",
                                                class: "crm-btn crm-btn-ghost",
                                                r#type: "button",
                                                aria_label: "Open lead {lead_id}",
                                                onclick: move |_| {
                                                    picked_lead.set(Some(lead_id.clone()));
                                                },
                                                "Open lead"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if !held.outcomes.is_empty() {
                            h2 { class: "crm-h2", "Outcomes" }
                            div { class: "crm-rows",
                                for outcome in held.outcomes.clone() {
                                    div {
                                        key: "outcome-{outcome.lead_id}",
                                        class: "crm-row",
                                        span {
                                            span { class: "crm-row-title", "{outcome.lead_id}" }
                                            span { class: "crm-row-sub", "{report_outcome_row(&outcome).sub}" }
                                        }
                                        span { class: "crm-row-amount", "{report_outcome_row(&outcome).amount}" }
                                        button {
                                            class: "crm-btn crm-btn-ghost",
                                            r#type: "button",
                                            aria_label: "Open lead {outcome.lead_id}",
                                            onclick: move |_| {
                                                picked_lead.set(Some(outcome.lead_id.clone()));
                                            },
                                            "Open lead"
                                        }
                                    }
                                }
                            }
                        }
                        if !held.definitions.is_empty() {
                            h2 { class: "crm-h2", "Definitions" }
                            div { class: "crm-rows",
                                for def in held.definitions.iter() {
                                    div {
                                        key: "definition-{def.id}",
                                        class: "crm-row",
                                        span {
                                            span { class: "crm-row-title", "{def.id}" }
                                            span { class: "crm-row-sub", "{def.formula} · {def.source} · {def.unit}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(lead_id) = picked_lead_now.clone() {
                button {
                    class: "crm-btn crm-btn-ghost",
                    r#type: "button",
                    onclick: move |_| {
                        picked_lead.set(None);
                    },
                    "Close lead"
                }
                ReportLeadRecord {
                    key: "report-lead-{lead_id}",
                    port: ActPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    id: lead_id.clone(),
                }
            }
        }
    }
}

#[component]
fn ReportLeadRecord(port: ActPort, holding_slug: String, id: String) -> Element {
    LeadRecord(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn ProviderReadinessPanel(port: Arc<dyn CrmPort>, holding_slug: String) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let readiness = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_provider_readiness().await)
        }
    });
    let retry_readiness = Callback::new(move |_: ()| {
        let mut r = readiness;
        r.restart();
    });
    let key_now = stamp_now.clone();
    let got_raw = readiness.read();
    let got = tenant_record_current((*got_raw).as_ref(), &key_now);
    let ready_view: Option<ProviderReadinessView> = match got {
        Some(Ok(held)) => Some(held.clone()),
        _ => None,
    };
    let waiting = got.is_none();
    let view_error = match got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Provider readiness", &holding_slug)}
            section { class: "crm-card", aria_label: "Provider readiness",
                h2 { class: "crm-h2", "Provider readiness" }
                p { class: "crm-muted", "Derived from the stored provider status in this workspace. No external provider is contacted." }
                if waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_readiness) }
                }
                if let Some(held) = &ready_view {
                    p { class: "crm-row-title",
                        "{provider_readiness_ready_count(held)} of {held.items.len()} providers ready"
                    }
                    if held.items.is_empty() {
                        div { class: "crm-empty",
                            p { class: "crm-muted", "No providers in this workspace." }
                        }
                    }
                    div { class: "crm-rows",
                        for item in held.items.iter() {
                            div {
                                key: "provider-{provider_readiness_row(item).id}",
                                class: "crm-row",
                                span {
                                    span { class: "crm-row-title", "{provider_readiness_row(item).title}" }
                                    span { class: "crm-row-sub", "{provider_readiness_row(item).sub}" }
                                }
                                span { class: "crm-row-amount", "{provider_readiness_row(item).amount}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn build_marketing_asset_create(
    kind: &str,
    name: &str,
    headline: &str,
    summary: &str,
    reference: &str,
    consent_required: bool,
    intent: &str,
) -> MarketingAssetCreate {
    MarketingAssetCreate {
        kind: kind.trim().to_owned(),
        name: name.trim().to_owned(),
        headline: headline.trim().to_owned(),
        summary: summary.trim().to_owned(),
        reference: reference.trim().to_owned(),
        consent_required,
        content_asset_id: None,
        content_version: None,
        media_publication_id: None,
        intent: intent.to_owned(),
    }
}

pub fn MarketingAssetDraftPanel(port: Arc<dyn CrmPort>, holding_slug: String) -> Element {
    let mut f_kind = use_signal(|| "form".to_owned());
    let mut f_name = use_signal(String::new);
    let mut f_headline = use_signal(String::new);
    let mut f_summary = use_signal(String::new);
    let mut f_reference = use_signal(String::new);
    let mut f_consent = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut validation = use_signal(|| None::<String>);
    let mut done = use_signal(|| None::<MarketingAssetReceipt>);
    let scope = format!(
        "marketing-asset-create:{}",
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None)
    );
    let kind_now = f_kind.read().clone();
    let name_now = f_name.read().clone();
    let headline_now = f_headline.read().clone();
    let summary_now = f_summary.read().clone();
    let reference_now = f_reference.read().clone();
    let consent_now = *f_consent.read();
    let busy_now = *busy.read();
    let error_now = validation.read().clone();
    let done_now = done.read().clone();
    let is_form = kind_now == "form";
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Marketing assets", &holding_slug)}
            section { class: "crm-card", aria_label: "Draft marketing asset",
                h2 { class: "crm-h2", "Draft marketing asset" }
                p { class: "crm-muted", "Saving drafts the profile in draft state. A separate reviewer must activate it before public use." }
                label { class: "crm-form-label", r#for: "crm-mkt-asset-kind",
                    "Kind"
                    select {
                        id: "crm-mkt-asset-kind",
                        class: "crm-input",
                        value: "{kind_now}",
                        disabled: busy_now,
                        aria_label: "Marketing asset kind",
                        onchange: move |e| f_kind.set(e.value()),
                        option { value: "form", "Form" }
                        option { value: "content", "Content" }
                        option { value: "domain", "Domain" }
                        option { value: "provider", "Provider" }
                    }
                }
                label { class: "crm-form-label", r#for: "crm-mkt-asset-name",
                    "Name"
                    input {
                        id: "crm-mkt-asset-name",
                        class: "crm-input",
                        value: "{name_now}",
                        disabled: busy_now,
                        aria_label: "Marketing asset name",
                        oninput: move |e| f_name.set(e.value()),
                    }
                }
                if is_form {
                    label { class: "crm-form-label", r#for: "crm-mkt-asset-headline",
                        "Public headline"
                        input {
                            id: "crm-mkt-asset-headline",
                            class: "crm-input",
                            value: "{headline_now}",
                            disabled: busy_now,
                            aria_label: "Marketing form headline",
                            oninput: move |e| f_headline.set(e.value()),
                        }
                    }
                    label { class: "crm-form-label", r#for: "crm-mkt-asset-summary",
                        "Supporting text"
                        input {
                            id: "crm-mkt-asset-summary",
                            class: "crm-input",
                            value: "{summary_now}",
                            disabled: busy_now,
                            aria_label: "Marketing form supporting text",
                            oninput: move |e| f_summary.set(e.value()),
                        }
                    }
                    label { class: "crm-form-label", r#for: "crm-mkt-asset-consent",
                        input {
                            id: "crm-mkt-asset-consent",
                            r#type: "checkbox",
                            checked: consent_now,
                            disabled: busy_now,
                            onclick: move |_| { let now = *f_consent.read(); f_consent.set(!now); },
                        }
                        " Require visitor consent before submitting"
                    }
                } else {
                    label { class: "crm-form-label", r#for: "crm-mkt-asset-reference",
                        "Evidence or reference"
                        input {
                            id: "crm-mkt-asset-reference",
                            class: "crm-input",
                            value: "{reference_now}",
                            disabled: busy_now,
                            aria_label: "Marketing asset reference",
                            oninput: move |e| f_reference.set(e.value()),
                        }
                    }
                    label { class: "crm-form-label", r#for: "crm-mkt-asset-summary",
                        "What should reviewers know?"
                        input {
                            id: "crm-mkt-asset-summary",
                            class: "crm-input",
                            value: "{summary_now}",
                            disabled: busy_now,
                            aria_label: "Marketing asset review summary",
                            oninput: move |e| f_summary.set(e.value()),
                        }
                    }
                }
                if let Some(error) = &error_now {
                    p { class: "crm-muted", role: "alert", "{error}" }
                }
                if let Some(receipt) = &done_now {
                    div { class: "crm-done", role: "status",
                        p { class: "crm-empty-title", "Asset drafted" }
                        p { class: "crm-muted", "Draft {receipt.id} · status {receipt.status} · version {receipt.version}. Independent review is still required." }
                    }
                }
                button {
                    class: "crm-btn",
                    r#type: "button",
                    disabled: busy_now,
                    aria_label: "Save marketing asset draft",
                    onclick: move |_| {
                        let draft_kind = f_kind.read().clone();
                        let draft_name = f_name.read().clone();
                        let draft_headline = f_headline.read().clone();
                        let draft_summary = f_summary.read().clone();
                        let draft_reference = f_reference.read().clone();
                        let draft_consent = *f_consent.read();
                        let fingerprint = source_fingerprint(&[
                            draft_kind.clone(),
                            draft_name.trim().to_owned(),
                            draft_headline.trim().to_owned(),
                            draft_summary.trim().to_owned(),
                            draft_reference.trim().to_owned(),
                            if draft_consent { "true".to_owned() } else { "false".to_owned() },
                        ]);
                        let intent = match stored_intent(&scope, &fingerprint) {
                            Some(held) => held,
                            None => match mint() {
                                Some(minted) => {
                                    remember_intent(&scope, &fingerprint, &minted);
                                    minted
                                }
                                None => String::new(),
                            },
                        };
                        let draft = build_marketing_asset_create(
                            &draft_kind,
                            &draft_name,
                            &draft_headline,
                            &draft_summary,
                            &draft_reference,
                            draft_consent,
                            &intent,
                        );
                        let p = port.clone();
                        let scope_done = scope.clone();
                        busy.set(true);
                        validation.set(None);
                        spawn(async move {
                            match p.create_marketing_asset(&draft).await {
                                Ok(receipt) => {
                                    forget_intent(&scope_done);
                                    done.set(Some(receipt));
                                }
                                Err(error) => {
                                    validation.set(Some(error.to_string()));
                                }
                            }
                            busy.set(false);
                        });
                    },
                    "Save draft"
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn MarketingCandidatePanel(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    candidate_id: String,
    engagement_port: Option<Arc<dyn erpx_marketing_product_ui::MarketingEngagementPort>>,
    campaign_cost_port: Option<erpx_marketing_product_ui::CostPort>,
    campaign_id: Option<String>,
) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
        candidate_id.clone(),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut refresh = use_signal(|| 0i64);
    let first = port.clone();
    let want = candidate_id.clone();
    let detail_res = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let stamp = source_fingerprint(&[stamp, refresh.read().to_string()]);
            (stamp, p.get_marketing_candidate(&want).await)
        }
    });
    let mut q_event = use_signal(String::new);
    let mut q_channel = use_signal(String::new);
    let mut q_reason = use_signal(String::new);
    let mut q_intent = use_signal(|| None::<CandidateEngagement>);
    let mut q_validation = use_signal(|| None::<String>);
    let second = port.clone();
    let q_candidate = candidate_id.clone();
    let q_submit = use_resource(move || {
        let p = second.clone();
        let q_candidate = q_candidate.clone();
        async move {
            match q_intent.read().clone() {
                Some(engagement) => p
                    .record_candidate_engagement(&q_candidate, &engagement)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let mut h_reason = use_signal(String::new);
    let mut h_due = use_signal(String::new);
    let mut h_intent = use_signal(|| None::<CandidateHandoff>);
    let mut h_validation = use_signal(|| None::<String>);
    let mut engaged_mark = use_signal(|| None::<(String, i64)>);
    let engaged_candidate = candidate_id.clone();
    let engaged_reported = Callback::new(move |version: i64| {
        let mut mark = engaged_mark;
        mark.set(Some((engaged_candidate.clone(), version)));
    });
    let third = port.clone();
    let h_candidate = candidate_id.clone();
    let h_submit = use_resource(move || {
        let p = third.clone();
        let h_candidate = h_candidate.clone();
        async move {
            match h_intent.read().clone() {
                Some(handoff) => p
                    .handoff_marketing_candidate(&h_candidate, &handoff)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = detail_res;
        r.restart();
    });
    let reload = Callback::new(move |_: ()| {
        let mut n = refresh;
        let next = n.read().saturating_add(1);
        n.set(next);
        let mut r = detail_res;
        r.restart();
    });
    let detail_key = source_fingerprint(&[stamp_now.clone(), refresh.read().to_string()]);
    let got_raw = detail_res.read();
    let got = tenant_record_current((*got_raw).as_ref(), &detail_key);
    let detail_now: Option<&MarketingCandidateDetail> = match got {
        Some(Ok(Some(detail))) => Some(detail),
        _ => None,
    };
    let q_block = detail_now.and_then(candidate_qualify_block);
    let h_block = detail_now.and_then(candidate_handoff_block);
    let q_error = q_validation.read().clone();
    let h_error = h_validation.read().clone();
    let h_held = h_intent.read().clone();
    let q_receipt = match &*q_submit.read() {
        Some(Ok(Some(receipt))) => Some(receipt.clone()),
        _ => None,
    };
    let h_receipt = match &*h_submit.read() {
        Some(Ok(Some(receipt))) => Some(receipt.clone()),
        _ => None,
    }
    .filter(|receipt| {
        h_held
            .as_ref()
            .is_some_and(|held| candidate_handoff_receipt_matches_held(receipt, &candidate_id, held))
    });
    let h_receipt_lead = h_receipt
        .as_ref()
        .and_then(|receipt| receipt.crm_lead_id.clone())
        .unwrap_or_default();
    let detail_error = match got {
        Some(Err(error)) => Some(error),
        _ => None,
    };
    let h_result_lead = candidate_handoff_tracked_result_lead(
        h_receipt.as_ref(),
        h_held.as_ref(),
        &candidate_id,
        detail_now,
        detail_error,
    );
    let h_recorded = h_receipt.is_some() && !candidate_engagement_revoked(detail_error);
    let engaged_mark_now = engaged_mark
        .read()
        .clone()
        .filter(|(id, _)| id == &candidate_id)
        .map(|(_, version)| version);
    let engaged_version = [
        q_receipt.as_ref().map(|receipt| receipt.version),
        engaged_mark_now,
    ]
    .into_iter()
    .flatten()
    .max();
    let h_engaged = detail_now.and_then(|detail| {
        candidate_handoff_engaged_block(detail, engaged_version)
    });
    let q_submit_error = match &*q_submit.read() {
        Some(Err(error)) => Some(error.to_string()),
        _ => None,
    };
    let h_submit_error = match &*h_submit.read() {
        Some(Err(error)) => Some(error.to_string()),
        _ => None,
    };
    let detail_owned = detail_now.cloned();
    let q_detail = detail_owned.clone();
    let h_detail = detail_owned.clone();
    let h_engaged_now = h_engaged.clone();
    let q_busy = matches!(*q_submit.state().read(), UseResourceState::Pending);
    let h_busy = matches!(*h_submit.state().read(), UseResourceState::Pending);
    let q_event_now = q_event.read().clone();
    let q_channel_now = q_channel.read().clone();
    let q_reason_now = q_reason.read().clone();
    let h_reason_now = h_reason.read().clone();
    let h_due_now = h_due.read().clone();
    let engagement_access = candidate_engagement_access(
        port.company_id().unwrap_or_default(),
        detail_now,
        detail_error,
    );
    let engagement_revoked = candidate_engagement_revoked(detail_error);
    let (campaign_cost_port, campaign_id) = candidate_cost_link(campaign_cost_port, campaign_id);
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Marketing lead candidate", &holding_slug)}
            section { class: "crm-card", aria_label: "Marketing lead candidate",
                h2 { class: "crm-h2", "Lead candidate" }
                match view(got) {
                    View::Wait => rsx! { p { class: "crm-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(None) => not_found("Lead candidate not found"),
                    View::Ready(Some(detail)) => rsx! {
                        p { class: "crm-muted",
                            "{detail.candidate.contact_name} · {detail.candidate.form_name} v{detail.candidate.form_version} · {detail.candidate.status} · version {detail.candidate.version}"
                        }
                        p { class: "crm-muted", "{detail.candidate.contact_detail}" }
                        p { class: "crm-muted", "{detail.candidate.brief}" }
                        if let Some(crm_lead_id) = &detail.candidate.crm_lead_id {
                            p { class: "crm-muted", "CRM lead {crm_lead_id}" }
                        }
                        if !detail.history.is_empty() {
                            ul { class: "crm-readiness", aria_label: "Candidate history",
                                for event in &detail.history {
                                    li { key: "{event.id}", "{event.event_type} · {event.channel} · {event.evidence}" }
                                }
                            }
                        }
                    },
                }
            }
            if detail_owned.is_some() || engagement_revoked {
                if let Some(engagement) = &engagement_port {
                    erpx_marketing_product_ui::EngagementReportEntry {
                        port: erpx_marketing_product_ui::feature_engagement::EngagementPort(
                            engagement.clone(),
                        ),
                        access: engagement_access.clone(),
                        journey: erpx_marketing_product_ui::EngagementJourney::MarketingPanel,
                        holding_slug: holding_slug.clone(),
                        candidate_id: candidate_id.clone(),
                        candidate_version: detail_owned
                            .as_ref()
                            .map_or(0, |detail| detail.candidate.version),
                        candidate_status: detail_owned.as_ref().map_or_else(String::new, |detail| {
                            detail.candidate.status.clone()
                        }),
                        revoked: engagement_revoked,
                        on_recorded_version: engaged_reported,
                        campaign_cost_port: campaign_cost_port,
                        campaign_id: campaign_id,
                    }
                }
            }
            if let Some(result_lead) = &h_result_lead {
                p { class: "crm-muted", role: "status", "Handed off as CRM lead {result_lead}." }
            }
            if detail_now.is_some() && detail_now.map(|detail| detail.candidate.status.as_str()) == Some("pending") {
                if engagement_port.is_none() {
                section { class: "crm-card", aria_label: "Qualify lead candidate",
                    h2 { class: "crm-h2", "Qualify candidate" }
                    p { class: "crm-muted", "Record engagement evidence for this pending candidate. The server re-checks your role, branch scope and candidate version." }
                    if let Some(note) = &q_block {
                        p { class: "crm-muted", role: "alert", "{note}" }
                    }
                    label { class: "crm-form-label",
                        "Event type"
                        input {
                            class: "crm-input",
                            value: "{q_event_now}",
                            aria_label: "Candidate event type",
                            disabled: q_block.is_some() || q_busy,
                            oninput: move |e| {
                                let mut s = q_event;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "crm-form-label",
                        "Channel"
                        input {
                            class: "crm-input",
                            value: "{q_channel_now}",
                            aria_label: "Candidate channel",
                            disabled: q_block.is_some() || q_busy,
                            oninput: move |e| {
                                let mut s = q_channel;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "crm-form-label",
                        "Qualification evidence"
                        textarea {
                            class: "crm-input",
                            value: "{q_reason_now}",
                            aria_label: "Candidate qualification evidence",
                            disabled: q_block.is_some() || q_busy,
                            oninput: move |e| {
                                let mut s = q_reason;
                                s.set(e.value());
                            },
                        }
                    }
                    if let Some(message) = &q_error {
                        p { class: "crm-muted", role: "alert", "{message}" }
                    }
                    if let Some(message) = &q_submit_error {
                        p { class: "crm-muted", role: "alert", "{message}" }
                    }
                    if let Some(receipt) = &q_receipt {
                        p { class: "crm-muted", role: "status", "Recorded qualification for version {receipt.version}." }
                    }
                    button {
                        class: "crm-btn",
                        r#type: "button",
                        disabled: q_block.is_some() || q_busy,
                        aria_label: "Record candidate qualification",
                        onclick: move |_| {
                            let Some(detail) = &q_detail else {
                                return;
                            };
                            match build_candidate_engagement(detail, &q_event_now, &q_channel_now, &q_reason_now) {
                                Ok(mut engagement) => {
                                    if let Some(prev) = q_intent.read().clone() {
                                        let mut held = engagement.clone();
                                        held.intent = prev.intent.clone();
                                        if held == prev {
                                            engagement.intent = prev.intent;
                                        }
                                    }
                                    q_validation.set(None);
                                    q_intent.set(Some(engagement));
                                    let mut s = q_submit;
                                    s.restart();
                                }
                                Err(message) => q_validation.set(Some(message)),
                            }
                        },
                        if q_busy { "Recording…" } else { "Record qualification" }
                    }
                }
                }
                section { class: "crm-card", aria_label: "Hand off lead candidate",
                    h2 { class: "crm-h2", "Independent CRM handoff" }
                    p { class: "crm-muted", "Create the CRM lead from this pending candidate. The candidate creator cannot hand off their own candidate; the server enforces independent review." }
                    if let Some(note) = &h_block {
                        p { class: "crm-muted", role: "alert", "{note}" }
                    }
                    if let Some(note) = &h_engaged {
                        p { class: "crm-muted", role: "alert", "{note}" }
                    }
                    label { class: "crm-form-label",
                        "Follow-up due date"
                        input {
                            class: "crm-input",
                            r#type: "date",
                            value: "{h_due_now}",
                            aria_label: "Candidate handoff due date",
                            disabled: h_block.is_some() || h_engaged.is_some() || h_busy || h_recorded,
                            oninput: move |e| {
                                let mut s = h_due;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "crm-form-label",
                        "Review evidence"
                        textarea {
                            class: "crm-input",
                            value: "{h_reason_now}",
                            aria_label: "Candidate handoff review evidence",
                            disabled: h_block.is_some() || h_engaged.is_some() || h_busy || h_recorded,
                            oninput: move |e| {
                                let mut s = h_reason;
                                s.set(e.value());
                            },
                        }
                    }
                    if let Some(message) = &h_error {
                        p { class: "crm-muted", role: "alert", "{message}" }
                    }
                    if let Some(message) = &h_submit_error {
                        p { class: "crm-muted", role: "alert", "{message}" }
                    }
                    if h_recorded {
                        p { class: "crm-muted", role: "status", "Handoff recorded as CRM lead {h_receipt_lead}. Reload the candidate to confirm it persisted." }
                    }
                    button {
                        class: "crm-btn",
                        r#type: "button",
                        disabled: h_block.is_some() || h_engaged.is_some() || h_busy || h_recorded,
                        aria_label: "Hand off candidate to CRM",
                        onclick: move |_| {
                            if h_recorded || h_engaged_now.is_some() {
                                return;
                            }
                            let Some(detail) = &h_detail else {
                                return;
                            };
                            match build_candidate_handoff(detail, &h_reason_now, &h_due_now) {
                                Ok(mut handoff) => {
                                    if let Some(prev) = h_intent.read().clone() {
                                        let mut held = handoff.clone();
                                        held.intent = prev.intent.clone();
                                        if held == prev {
                                            handoff.intent = prev.intent;
                                        }
                                    }
                                    h_validation.set(None);
                                    h_intent.set(Some(handoff));
                                    let mut s = h_submit;
                                    s.restart();
                                }
                                Err(message) => h_validation.set(Some(message)),
                            }
                        },
                        if h_busy { "Handing off…" } else { "Create CRM lead" }
                    }
                }
            }
            if q_receipt.is_some() || h_recorded {
                button {
                    class: "crm-btn crm-btn-ghost",
                    r#type: "button",
                    aria_label: "Reload lead candidate",
                    onclick: move |_| reload.call(()),
                    "Reload candidate"
                }
            }
        }
    }
}

pub fn MarketingReportsPanel(port: Arc<dyn CrmPort>, holding_slug: String) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let f_from = use_signal(String::new);
    let f_to = use_signal(String::new);
    let f_branch = use_signal(String::new);
    let f_property = use_signal(String::new);
    let f_campaign = use_signal(String::new);
    let f_owner = use_signal(String::new);
    let applied = use_signal(ReportFilters::default);
    let filter_failed = use_signal(|| None::<String>);
    let entry_ready = use_signal(|| !cfg!(target_arch = "wasm32"));
    let entry_blocked = use_signal(|| None::<String>);
    let entry_started = use_signal(|| false);
    use_effect(move || {
        if *entry_started.read() || *entry_ready.read() {
            return;
        }
        let mut started = entry_started;
        started.set(true);
        spawn(async move {
            #[cfg(target_arch = "wasm32")]
            let search = document::eval("return window.location.search;")
                .join::<String>()
                .await
                .unwrap_or_default();
            #[cfg(not(target_arch = "wasm32"))]
            let search = String::new();
            match marketing_report_filters_from_search(&search) {
                Ok(filters) => {
                    let mut from = f_from;
                    from.set(filters.from.clone().unwrap_or_default());
                    let mut to = f_to;
                    to.set(filters.to.clone().unwrap_or_default());
                    let mut branch = f_branch;
                    branch.set(filters.branch_id.clone().unwrap_or_default());
                    let mut property = f_property;
                    property.set(filters.property_id.clone().unwrap_or_default());
                    let mut campaign = f_campaign;
                    campaign.set(filters.campaign_id.clone().unwrap_or_default());
                    let mut owner = f_owner;
                    owner.set(filters.owner_id.clone().unwrap_or_default());
                    let mut held = applied;
                    held.set(filters);
                    let mut failed = filter_failed;
                    failed.set(None);
                    let mut blocked = entry_blocked;
                    blocked.set(None);
                }
                Err(message) => {
                    let mut failed = filter_failed;
                    failed.set(Some(message.clone()));
                    let mut blocked = entry_blocked;
                    blocked.set(Some(message));
                }
            }
            let mut ready = entry_ready;
            ready.set(true);
        });
    });
    let mut picked_lead = use_signal(|| None::<String>);
    let first = port.clone();
    let report = use_resource(move || {
        let p = first.clone();
        let filters = applied.read().clone();
        let ready = *entry_ready.read();
        let blocked = entry_blocked.read().clone();
        async move {
            let stamp = live_stamp.read().clone();
            let key = source_fingerprint(&[stamp, report_filters_key(&filters)]);
            if !ready {
                return (
                    format!("{key}:entry-pending"),
                    Err(CrmError::Unavailable("Loading…".to_owned())),
                );
            }
            if let Some(message) = blocked {
                return (key, Err(CrmError::Invalid(message)));
            }
            (key, p.get_marketing_report(&filters).await)
        }
    });
    let retry_report = Callback::new(move |_: ()| {
        let mut r = report;
        r.restart();
    });
    let apply = Callback::new(move |_: ()| {
        match build_report_filters(
            &f_from.read().clone(),
            &f_to.read().clone(),
            &f_branch.read().clone(),
            &f_property.read().clone(),
            &f_campaign.read().clone(),
            &f_owner.read().clone(),
        ) {
            Ok(filters) => {
                let mut a = applied;
                a.set(filters);
                let mut f = filter_failed;
                f.set(None);
                let mut blocked = entry_blocked;
                blocked.set(None);
                let mut picked = picked_lead;
                picked.set(None);
            }
            Err(message) => {
                let mut f = filter_failed;
                f.set(Some(message));
            }
        }
    });
    let report_key_now =
        source_fingerprint(&[stamp_now.clone(), report_filters_key(&applied.read().clone())]);
    let got_raw = report.read();
    let got = tenant_record_current((*got_raw).as_ref(), &report_key_now);
    let ready_view: Option<MarketingReportView> = match got {
        Some(Ok(held)) => Some(held.clone()),
        _ => None,
    };
    let waiting = got.is_none();
    let view_error = match got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let from_text = f_from.read().clone();
    let to_text = f_to.read().clone();
    let branch_text = f_branch.read().clone();
    let property_text = f_property.read().clone();
    let campaign_text = f_campaign.read().clone();
    let owner_text = f_owner.read().clone();
    let filter_error = filter_failed.read().clone();
    let picked_lead_now = picked_lead.read().clone();
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Marketing reports", &holding_slug)}
            section { class: "crm-card", aria_label: "Marketing report filters",
                h2 { class: "crm-h2", "Marketing attribution report" }
                p { class: "crm-muted", "Holding-scoped report. Leave dates empty for the default period. Filters your role cannot use are refused by the server." }
                label { class: "crm-form-label",
                    "From"
                    input {
                        class: "crm-input",
                        r#type: "date",
                        value: "{from_text}",
                        aria_label: "Marketing report from date",
                        oninput: move |e| {
                            let mut s = f_from;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "crm-form-label",
                    "To"
                    input {
                        class: "crm-input",
                        r#type: "date",
                        value: "{to_text}",
                        aria_label: "Marketing report to date",
                        oninput: move |e| {
                            let mut s = f_to;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "crm-form-label",
                    "Branch"
                    input {
                        class: "crm-input",
                        value: "{branch_text}",
                        aria_label: "Marketing report branch",
                        oninput: move |e| {
                            let mut s = f_branch;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "crm-form-label",
                    "Property"
                    input {
                        class: "crm-input",
                        value: "{property_text}",
                        aria_label: "Marketing report property",
                        oninput: move |e| {
                            let mut s = f_property;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "crm-form-label",
                    "Campaign"
                    input {
                        class: "crm-input",
                        value: "{campaign_text}",
                        aria_label: "Marketing report campaign",
                        oninput: move |e| {
                            let mut s = f_campaign;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "crm-form-label",
                    "Owner"
                    input {
                        class: "crm-input",
                        value: "{owner_text}",
                        aria_label: "Marketing report owner",
                        oninput: move |e| {
                            let mut s = f_owner;
                            s.set(e.value());
                        },
                    }
                }
                div { class: "crm-actions",
                    button {
                        class: "crm-btn",
                        aria_label: "Apply marketing report filters",
                        onclick: move |_| apply.call(()),
                        "Apply filters"
                    }
                }
                if let Some(message) = &filter_error {
                    p { class: "crm-error", role: "alert", "{message}" }
                }
            }
            section { class: "crm-card", aria_label: "Marketing report results",
                if waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_report) }
                }
                if let Some(held) = &ready_view {
                    p { class: "crm-row-title", "{held.from} — {held.to} · Asia/Bangkok" }
                    if held.metrics.is_empty() {
                        div { class: "crm-empty",
                            p { class: "crm-muted", "No marketing metrics for these filters." }
                        }
                    }
                    div { class: "crm-rows",
                        for metric in held.metrics.iter() {
                            div {
                                key: "metric-{metric.id}",
                                class: "crm-row",
                                span {
                                    span { class: "crm-row-title", "{report_row(metric).title}" }
                                    span { class: "crm-row-sub", "{report_row(metric).sub}" }
                                }
                                span { class: "crm-row-amount", "{report_row(metric).amount}" }
                                if !metric.drilldown.is_empty() {
                                    details {
                                        summary { class: "crm-row-sub",
                                            "Source records ({metric.drilldown.len()})"
                                        }
                                        for candidate_id in report_drilldown_ids(metric) {
                                            div {
                                                key: "metric-cand-{metric.id}-{candidate_id}",
                                                if let Some(href) = marketing_report_candidate_href(&holding_slug, &candidate_id) {
                                                    a {
                                                        class: "crm-row-sub",
                                                        href: "{href}",
                                                        "{candidate_id}"
                                                    }
                                                } else {
                                                    span { class: "crm-row-sub", "{candidate_id}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    h2 { class: "crm-h2", "First touch" }
                    if held.first_touch.is_empty() {
                        p { class: "crm-muted", "No first-touch attribution for these filters." }
                    }
                    div { class: "crm-rows",
                        for touch in held.first_touch.iter() {
                            div {
                                key: "first-{marketing_touch_row(touch).id}-{marketing_touch_row(touch).title}",
                                class: "crm-row",
                                span {
                                    span { class: "crm-row-title", "{marketing_touch_row(touch).title}" }
                                    span { class: "crm-row-sub", "{marketing_touch_row(touch).sub}" }
                                }
                                span { class: "crm-row-amount", "{marketing_touch_row(touch).amount}" }
                                if !touch.candidate_ids.is_empty() {
                                    details {
                                        summary { class: "crm-row-sub",
                                            "Source records ({touch.candidate_ids.len()})"
                                        }
                                        for candidate_id in marketing_touch_candidate_ids(touch) {
                                            div {
                                                key: "first-cand-{candidate_id}",
                                                if let Some(href) = marketing_report_candidate_href(&holding_slug, &candidate_id) {
                                                    a {
                                                        class: "crm-row-sub",
                                                        href: "{href}",
                                                        "{candidate_id}"
                                                    }
                                                } else {
                                                    span { class: "crm-row-sub", "{candidate_id}" }
                                                }
                                            }
                                        }
                                    }
                                }
                                for lead_id in marketing_touch_lead_ids(touch) {
                                    button {
                                        key: "first-drill-{lead_id}",
                                        class: "crm-btn crm-btn-ghost",
                                        r#type: "button",
                                        aria_label: "Open lead {lead_id}",
                                        onclick: move |_| {
                                            picked_lead.set(Some(lead_id.clone()));
                                        },
                                        "Open lead"
                                    }
                                }
                            }
                        }
                    }
                    h2 { class: "crm-h2", "Last touch" }
                    if held.last_touch.is_empty() {
                        p { class: "crm-muted", "No last-touch attribution for these filters." }
                    }
                    div { class: "crm-rows",
                        for touch in held.last_touch.iter() {
                            div {
                                key: "last-{marketing_touch_row(touch).id}-{marketing_touch_row(touch).title}",
                                class: "crm-row",
                                span {
                                    span { class: "crm-row-title", "{marketing_touch_row(touch).title}" }
                                    span { class: "crm-row-sub", "{marketing_touch_row(touch).sub}" }
                                }
                                span { class: "crm-row-amount", "{marketing_touch_row(touch).amount}" }
                                if !touch.candidate_ids.is_empty() {
                                    details {
                                        summary { class: "crm-row-sub",
                                            "Source records ({touch.candidate_ids.len()})"
                                        }
                                        for candidate_id in marketing_touch_candidate_ids(touch) {
                                            div {
                                                key: "last-cand-{candidate_id}",
                                                if let Some(href) = marketing_report_candidate_href(&holding_slug, &candidate_id) {
                                                    a {
                                                        class: "crm-row-sub",
                                                        href: "{href}",
                                                        "{candidate_id}"
                                                    }
                                                } else {
                                                    span { class: "crm-row-sub", "{candidate_id}" }
                                                }
                                            }
                                        }
                                    }
                                }
                                for lead_id in marketing_touch_lead_ids(touch) {
                                    button {
                                        key: "last-drill-{lead_id}",
                                        class: "crm-btn crm-btn-ghost",
                                        r#type: "button",
                                        aria_label: "Open lead {lead_id}",
                                        onclick: move |_| {
                                            picked_lead.set(Some(lead_id.clone()));
                                        },
                                        "Open lead"
                                    }
                                }
                            }
                        }
                    }
                    p { class: "crm-muted", "{marketing_unattributed_text(held)}" }
                    if !held.unattributed_candidate_ids.is_empty() {
                        p { class: "crm-muted", "{held.unattributed_candidate_ids.len()} unattributed candidates" }
                        details {
                            summary { class: "crm-row-sub",
                                "Source records ({held.unattributed_candidate_ids.len()})"
                            }
                            for candidate_id in marketing_unattributed_ids(held) {
                                div {
                                    key: "unattributed-cand-{candidate_id}",
                                    if let Some(href) = marketing_report_candidate_href(&holding_slug, &candidate_id) {
                                        a {
                                            class: "crm-row-sub",
                                            href: "{href}",
                                            "{candidate_id}"
                                        }
                                    } else {
                                        span { class: "crm-row-sub", "{candidate_id}" }
                                    }
                                }
                            }
                        }
                    }
                    if !held.definitions.is_empty() {
                        h2 { class: "crm-h2", "Definitions" }
                        div { class: "crm-rows",
                            for def in held.definitions.iter() {
                                div {
                                    key: "definition-{def.id}",
                                    class: "crm-row",
                                    span {
                                        span { class: "crm-row-title", "{def.id}" }
                                        span { class: "crm-row-sub", "{def.formula} · {def.source} · {def.unit}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if picked_lead_now.is_some() {
                button {
                    class: "crm-btn crm-btn-ghost",
                    r#type: "button",
                    onclick: move |_| {
                        picked_lead.set(None);
                    },
                    "Close lead"
                }
            }
            if let Some(lead_id) = picked_lead_now.clone() {
                ReportLeadRecord {
                    key: "marketing-lead-{lead_id}",
                    port: ActPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    id: lead_id.clone(),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CrmHome(port: Arc<dyn CrmPort>, holding_slug: String) -> Element {
    let mut tab = use_signal(|| "overview".to_owned());
    let tenant = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_tenant = use_signal(|| tenant.clone());
    if *live_tenant.read() != tenant {
        live_tenant.set(tenant.clone());
    }
    let first = port.clone();
    let leads = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_tenant.read().clone();
            (stamp, p.list_leads(None).await)
        }
    });
    let got_raw = leads.read();
    let got = tenant_record_current((*got_raw).as_ref(), &tenant);
    let (lead_value, lead_caption) = tile(view(got), |page: &LeadPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let (qual_value, qual_caption) = tile(view(got), |page: &LeadPage| {
        (qualified_count(page), false)
    });
    let (open_value, open_caption) = tile(view(got), |page: &LeadPage| {
        (open_opportunity_count(page), false)
    });
    let overview_error = home_overview_error(got);
    let retry_home = Callback::new(move |_: ()| {
        let mut r = leads;
        r.restart();
    });
    let tab_now = tab.read().clone();
    let overview_label = home_tab_label("overview");
    let leads_label = home_tab_label("leads");
    let opportunities_label = home_tab_label("opportunities");
    let work_label = home_tab_label("work");
    let activity_work_label = home_tab_label("activity-work");
    let identities_label = home_tab_label("identities");
    let reports_label = home_tab_label("reports");
    let marketing_label = home_tab_label("marketing");
    let projection_label = home_tab_label("projection");
    let calendar_label = home_tab_label("calendar");
    let attachments_label = home_tab_label("attachments");
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("CRM home", &holding_slug)}
            nav { class: "crm-tabs", aria_label: "CRM home screens",
                button {
                    class: if tab_now == "overview" { "crm-btn" } else { "crm-btn crm-btn-ghost" },
                    r#type: "button",
                    aria_pressed: if tab_now == "overview" { "true" } else { "false" },
                    aria_label: "Open CRM overview",
                    onclick: move |_| {
                        if let Ok(found) = build_home_tab("overview") {
                            tab.set(found);
                        }
                    },
                    "{overview_label}"
                }
                button {
                    class: if tab_now == "leads" { "crm-btn" } else { "crm-btn crm-btn-ghost" },
                    r#type: "button",
                    aria_pressed: if tab_now == "leads" { "true" } else { "false" },
                    aria_label: "Open CRM leads",
                    onclick: move |_| {
                        if let Ok(found) = build_home_tab("leads") {
                            tab.set(found);
                        }
                    },
                    "{leads_label}"
                }
                button {
                    class: if tab_now == "opportunities" { "crm-btn" } else { "crm-btn crm-btn-ghost" },
                    r#type: "button",
                    aria_pressed: if tab_now == "opportunities" { "true" } else { "false" },
                    aria_label: "Open CRM opportunities",
                    onclick: move |_| {
                        if let Ok(found) = build_home_tab("opportunities") {
                            tab.set(found);
                        }
                    },
                    "{opportunities_label}"
                }
                button {
                    class: if tab_now == "work" { "crm-btn" } else { "crm-btn crm-btn-ghost" },
                    r#type: "button",
                    aria_pressed: if tab_now == "work" { "true" } else { "false" },
                    aria_label: "Open CRM work queues",
                    onclick: move |_| {
                        if let Ok(found) = build_home_tab("work") {
                            tab.set(found);
                        }
                    },
                    "{work_label}"
                }
                button {
                    class: if tab_now == "activity-work" { "crm-btn" } else { "crm-btn crm-btn-ghost" },
                    r#type: "button",
                    aria_pressed: if tab_now == "activity-work" { "true" } else { "false" },
                    aria_label: "Open CRM activity work queues",
                    onclick: move |_| {
                        if let Ok(found) = build_home_tab("activity-work") {
                            tab.set(found);
                        }
                    },
                    "{activity_work_label}"
                }
                button {
                    class: if tab_now == "identities" { "crm-btn" } else { "crm-btn crm-btn-ghost" },
                    r#type: "button",
                    aria_pressed: if tab_now == "identities" { "true" } else { "false" },
                    aria_label: "Open prospects and identities",
                    onclick: move |_| {
                        if let Ok(found) = build_home_tab("identities") {
                            tab.set(found);
                        }
                    },
                    "{identities_label}"
                }
                button {
                    class: if tab_now == "reports" { "crm-btn" } else { "crm-btn crm-btn-ghost" },
                    r#type: "button",
                    aria_pressed: if tab_now == "reports" { "true" } else { "false" },
                    aria_label: "Open CRM reports",
                    onclick: move |_| {
                        if let Ok(found) = build_home_tab("reports") {
                            tab.set(found);
                        }
                    },
                    "{reports_label}"
                }
                button {
                    class: if tab_now == "marketing" { "crm-btn" } else { "crm-btn crm-btn-ghost" },
                    r#type: "button",
                    aria_pressed: if tab_now == "marketing" { "true" } else { "false" },
                    aria_label: "Open marketing reports",
                    onclick: move |_| {
                        if let Ok(found) = build_home_tab("marketing") {
                            tab.set(found);
                        }
                    },
                    "{marketing_label}"
                }
                button {
                    class: if tab_now == "projection" { "crm-btn" } else { "crm-btn crm-btn-ghost" },
                    r#type: "button",
                    aria_pressed: if tab_now == "projection" { "true" } else { "false" },
                    aria_label: "Open open opportunities projection",
                    onclick: move |_| {
                        if let Ok(found) = build_home_tab("projection") {
                            tab.set(found);
                        }
                    },
                    "{projection_label}"
                }
                button {
                    class: if tab_now == "calendar" { "crm-btn" } else { "crm-btn crm-btn-ghost" },
                    r#type: "button",
                    aria_pressed: if tab_now == "calendar" { "true" } else { "false" },
                    aria_label: "Open CRM calendar leads",
                    onclick: move |_| {
                        if let Ok(found) = build_home_tab("calendar") {
                            tab.set(found);
                        }
                    },
                    "{calendar_label}"
                }
                button {
                    class: if tab_now == "attachments" { "crm-btn" } else { "crm-btn crm-btn-ghost" },
                    r#type: "button",
                    aria_pressed: if tab_now == "attachments" { "true" } else { "false" },
                    aria_label: "Open CRM file access",
                    onclick: move |_| {
                        if let Ok(found) = build_home_tab("attachments") {
                            tab.set(found);
                        }
                    },
                    "{attachments_label}"
                }
            }
            if tab_now == "leads" {
                HomeLeads {
                    key: "home-leads-{tenant}",
                    port: HomePort(port.clone()),
                    holding_slug: holding_slug.clone(),
                }
            }
            if tab_now == "opportunities" {
                HomeOpportunities {
                    key: "home-opportunities-{tenant}",
                    port: HomePort(port.clone()),
                    holding_slug: holding_slug.clone(),
                }
            }
            if tab_now == "work" {
                HomeWork {
                    key: "home-work-{tenant}",
                    port: HomePort(port.clone()),
                    holding_slug: holding_slug.clone(),
                }
            }
            if tab_now == "activity-work" {
                HomeActivityWork {
                    key: "home-activity-work-{tenant}",
                    port: HomePort(port.clone()),
                    holding_slug: holding_slug.clone(),
                }
            }
            if tab_now == "identities" {
                HomeIdentities {
                    key: "home-identities-{tenant}",
                    port: HomePort(port.clone()),
                    holding_slug: holding_slug.clone(),
                }
            }
            if tab_now == "reports" {
                HomeReports {
                    key: "home-reports-{tenant}",
                    port: HomePort(port.clone()),
                    holding_slug: holding_slug.clone(),
                }
            }
            if tab_now == "marketing" {
                HomeMarketing {
                    key: "home-marketing-{tenant}",
                    port: HomePort(port.clone()),
                    holding_slug: holding_slug.clone(),
                }
            }
            if tab_now == "projection" {
                HomeProjection {
                    key: "home-projection-{tenant}",
                    port: HomePort(port.clone()),
                    holding_slug: holding_slug.clone(),
                }
            }
            if tab_now == "calendar" {
                HomeCalendar {
                    key: "home-calendar-{tenant}",
                    port: HomePort(port.clone()),
                    holding_slug: holding_slug.clone(),
                }
            }
            if tab_now == "attachments" {
                HomeAttachments {
                    key: "home-attachments-{tenant}",
                    port: HomePort(port.clone()),
                    holding_slug: holding_slug.clone(),
                }
            }
            if tab_now == "overview" {
            if let Some(error) = &overview_error {
                {fail_block(error, retry_home)}
            }
            if overview_error.is_none() {
            section { class: "crm-tiles", aria_label: "CRM summary",
                div { class: "crm-tile",
                    span { class: "crm-tile-label", "Leads" }
                    span { class: "crm-tile-value", "{lead_value}" }
                    span { class: "crm-tile-caption", "{lead_caption}" }
                }
                div { class: "crm-tile",
                    span { class: "crm-tile-label", "Qualified" }
                    span { class: "crm-tile-value", "{qual_value}" }
                    span { class: "crm-tile-caption", "{qual_caption}" }
                }
                div { class: "crm-tile",
                    span { class: "crm-tile-label", "Open opportunities" }
                    span { class: "crm-tile-value", "{open_value}" }
                    span { class: "crm-tile-caption",
                        "Discovery, proposal or negotiation · {open_caption}"
                    }
                }
            }
            }
            }
        }
    }
}

#[derive(Clone)]
struct HomePort(Arc<dyn CrmPort>);

impl PartialEq for HomePort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn HomeLeads(port: HomePort, holding_slug: String) -> Element {
    LeadList(port.0, holding_slug)
}

#[component]
fn HomeOpportunities(port: HomePort, holding_slug: String) -> Element {
    OpportunitiesPanel(port.0, holding_slug)
}

#[component]
fn HomeWork(port: HomePort, holding_slug: String) -> Element {
    WorkPanel(port.0, holding_slug)
}

#[component]
fn HomeActivityWork(port: HomePort, holding_slug: String) -> Element {
    ActivityWorkPanel(port.0, holding_slug)
}

#[component]
fn HomeIdentities(port: HomePort, holding_slug: String) -> Element {
    IdentitiesPanel(port.0, holding_slug)
}

#[component]
fn HomeReports(port: HomePort, holding_slug: String) -> Element {
    ReportsPanel(port.0, holding_slug)
}

#[component]
fn HomeMarketing(port: HomePort, holding_slug: String) -> Element {
    MarketingReportsPanel(port.0, holding_slug)
}

#[component]
fn HomeProjection(port: HomePort, holding_slug: String) -> Element {
    match port.0.company_id() {
        Some(company) if !company.trim().is_empty() => {
            SalesProjectionPanel(port.0, holding_slug, company)
        }
        _ => rsx! {
            div { class: "crm-root",
                style { "{CSS}" }
                {head("Open opportunities", &holding_slug)}
                section { class: "crm-card", aria_label: "Customer open opportunities",
                    h2 { class: "crm-h2", "Open opportunities" }
                    p { class: "crm-error", role: "alert", "{PROJECTION_COMPANY_BLOCKED}" }
                }
            }
        },
    }
}

#[component]
fn HomeCalendar(port: HomePort, holding_slug: String) -> Element {
    let company = port.0.company_id().unwrap_or_default();
    let user = port.0.user_id().unwrap_or_default();
    let scopes = port.0.scope_ids();
    match calendar_home_block(&company, &user, &scopes) {
        None => CalendarPanel(port.0, holding_slug, company, user, scopes),
        Some(blocked) => rsx! {
            div { class: "crm-root",
                style { "{CSS}" }
                {head("CRM calendar", &holding_slug)}
                section { class: "crm-card", aria_label: "CRM calendar leads",
                    h2 { class: "crm-h2", "CRM calendar" }
                    p { class: "crm-error", role: "alert", "{blocked}" }
                }
            }
        },
    }
}

#[component]
fn HomeAttachments(port: HomePort, holding_slug: String) -> Element {
    let company = port.0.company_id().unwrap_or_default();
    let user = port.0.user_id().unwrap_or_default();
    match attachment_home_block(&company, &user) {
        None => AttachmentPolicyPanel(port.0, holding_slug, company, user),
        Some(blocked) => rsx! {
            div { class: "crm-root",
                style { "{CSS}" }
                {head("File access", &holding_slug)}
                section { class: "crm-card", aria_label: "CRM file access",
                    h2 { class: "crm-h2", "File access" }
                    p { class: "crm-error", role: "alert", "{blocked}" }
                }
            }
        },
    }
}

#[derive(Clone)]
struct ActivitiesPort(Arc<dyn CrmPort>);

impl PartialEq for ActivitiesPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn LeadActivities(port: ActivitiesPort, holding_slug: String, lead_id: String) -> Element {
    ActivityList(port.0, holding_slug, lead_id)
}

#[derive(Clone)]
struct CapturePort(Arc<dyn CrmPort>);

impl PartialEq for CapturePort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[cfg(any(feature = "blitz", test))]
fn pick_step(current: usize, count: usize, key: &Key) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match key {
        Key::Named(NamedKey::ArrowDown | NamedKey::ArrowRight) => {
            Some(if current + 1 >= count { 0 } else { current + 1 })
        }
        Key::Named(NamedKey::ArrowUp | NamedKey::ArrowLeft) => {
            Some(if current == 0 || current >= count {
                count - 1
            } else {
                current - 1
            })
        }
        Key::Named(NamedKey::Home) => Some(0),
        Key::Named(NamedKey::End) => Some(count - 1),
        _ => None,
    }
}

#[cfg(any(feature = "blitz", test))]
fn pick_index(branches: &[CaptureBranch], value: &str) -> usize {
    branches
        .iter()
        .position(|item| item.id == value)
        .map(|index| index + 1)
        .unwrap_or(0)
}

#[cfg(any(feature = "blitz", test))]
fn pick_value<'a>(branches: &'a [CaptureBranch], index: usize) -> &'a str {
    match index.checked_sub(1).and_then(|i| branches.get(i)) {
        Some(item) => item.id.as_str(),
        None => "",
    }
}

#[cfg(any(feature = "blitz", test))]
fn pick_announce(shown: &str) -> String {
    format!("Branch: {shown}")
}

#[cfg(any(feature = "blitz", test))]
fn pick_descendant(open: bool, index: usize) -> Option<String> {
    open.then(|| format!("crm-lead-branch-opt-{index}"))
}

#[cfg(any(feature = "blitz", test))]
fn pick_class(index: usize, highlighted: usize, selected: usize) -> &'static str {
    match (index == highlighted, index == selected) {
        (true, true) => "crm-picker-opt crm-picker-opt-on crm-picker-opt-sel",
        (true, false) => "crm-picker-opt crm-picker-opt-on",
        (false, true) => "crm-picker-opt crm-picker-opt-sel",
        (false, false) => "crm-picker-opt",
    }
}

fn branch_label(item: &CaptureBranch) -> String {
    if item.name.is_empty() {
        item.id.clone()
    } else {
        item.name.clone()
    }
}

#[component]
fn BranchField(
    branches: Vec<CaptureBranch>,
    value: Signal<String>,
    disabled: bool,
) -> Element {
    #[cfg(feature = "blitz")]
    let field = {
        let mut open = use_signal(|| false);
        let mut hi = use_signal(|| 0usize);
        let mut mount = use_signal(|| None::<std::rc::Rc<dioxus::html::MountedData>>);
        let count = branches.len() + 1;
        let value_now = value.read().clone();
        let hi_now = (*hi.read()).min(count - 1);
        let is_open = *open.read();
        let shown_open = is_open && !disabled;
        let shown = branches
            .iter()
            .find(|item| item.id == value_now.trim())
            .map(branch_label)
            .unwrap_or_else(|| "Choose branch".to_owned());
        let current = pick_index(&branches, value_now.trim());
        let mut opts: Vec<(usize, String, String)> =
            vec![(0, String::new(), "Choose branch".to_owned())];
        for (index, item) in branches.iter().enumerate() {
            opts.push((index + 1, item.id.clone(), branch_label(item)));
        }
        let key_branches = branches.clone();
        let key_value = value_now.clone();
        let click_branches = branches.clone();
        let click_value = value_now.clone();
        rsx! {
            div { class: "crm-picker",
                button {
                    id: "crm-lead-branch",
                    class: "crm-input crm-picker-btn",
                    r#type: "button",
                    disabled: disabled,
                    aria_label: pick_announce(&shown),
                    aria_haspopup: "listbox",
                    aria_expanded: if shown_open { "true" } else { "false" },
                    aria_controls: "crm-lead-branch-list",
                    aria_activedescendant: pick_descendant(shown_open, hi_now),
                    onmounted: move |evt| {
                        mount.set(Some(evt.data()));
                    },
                    onclick: move |_| {
                        if !disabled {
                            let now = *open.read();
                            if !now {
                                hi.set(pick_index(&click_branches, click_value.trim()));
                                if let Some(data) = (*mount.read()).clone() {
                                    spawn(async move {
                                        let _ = data.set_focus(true).await;
                                    });
                                }
                            }
                            open.set(!now);
                        }
                    },
                    onkeydown: move |evt| {
                        if !disabled {
                            let key = evt.key();
                            let base = if is_open {
                                hi_now
                            } else {
                                pick_index(&key_branches, key_value.trim())
                            };
                            if let Some(next) = pick_step(base, count, &key) {
                                evt.prevent_default();
                                evt.stop_propagation();
                                hi.set(next);
                                open.set(true);
                            } else if (matches!(key, Key::Named(NamedKey::Enter))
                                || matches!(&key, Key::Character(text) if text.as_str() == " "))
                                && !evt.is_auto_repeating()
                            {
                                evt.prevent_default();
                                evt.stop_propagation();
                                if *open.read() {
                                    let mut held = value;
                                    held.set(
                                        pick_value(&key_branches, hi_now).to_owned(),
                                    );
                                    open.set(false);
                                } else {
                                    hi.set(pick_index(
                                        &key_branches,
                                        key_value.trim(),
                                    ));
                                    open.set(true);
                                }
                            } else if matches!(key, Key::Named(NamedKey::Escape)) && is_open
                            {
                                evt.prevent_default();
                                evt.stop_propagation();
                                open.set(false);
                            }
                        }
                    },
                    "{shown}"
                }
                if shown_open {
                    div {
                        class: "crm-picker-list",
                        role: "listbox",
                        id: "crm-lead-branch-list",
                        aria_label: "Branch",
                        for (idx, opt_value, opt_label) in opts {
                            button {
                                key: "{idx}",
                                id: format!("crm-lead-branch-opt-{idx}"),
                                class: pick_class(idx, hi_now, current),
                                r#type: "button",
                                role: "option",
                                aria_selected: if idx == current {
                                    "true"
                                } else {
                                    "false"
                                },
                                disabled: disabled,
                                onclick: move |_| {
                                    if !disabled {
                                        let mut held = value;
                                        held.set(opt_value.clone());
                                        open.set(false);
                                    }
                                },
                                "{opt_label}"
                            }
                        }
                    }
                }
            }
        }
    };
    #[cfg(not(feature = "blitz"))]
    let field = {
        let value_now = value.read().clone();
        rsx! {
            select {
                id: "crm-lead-branch",
                class: "crm-input",
                value: "{value_now}",
                disabled: disabled,
                onchange: move |event| {
                    if !disabled {
                        let mut held = value;
                        held.set(event.value());
                    }
                },
                option { value: "", "Choose branch" }
                for item in branches.clone() {
                    option { key: "{item.id}", value: "{item.id}", "{branch_label(&item)}" }
                }
            }
        }
    };
    field
}

#[component]
fn LeadCapturePanel(
    port: CapturePort,
    holding_slug: String,
    on_created: Callback<String>,
) -> Element {
    LeadCapture(port.0, holding_slug, on_created)
}

#[allow(non_snake_case)]
pub fn LeadCapture(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    on_created: Callback<String>,
) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let context = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_capture_context().await)
        }
    });
    let mut branch = use_signal(String::new);
    let mut title = use_signal(String::new);
    let mut contact_name = use_signal(String::new);
    let mut contact_detail = use_signal(String::new);
    let mut source = use_signal(String::new);
    let mut evidence = use_signal(String::new);
    let mut campaign = use_signal(String::new);
    let mut brief = use_signal(String::new);
    let mut due = use_signal(String::new);
    let mut account = use_signal(String::new);
    let mut contact = use_signal(String::new);
    let mut pending = use_signal(|| None::<LeadCreate>);
    let mut validation = use_signal(|| None::<String>);
    let mut source_at = use_signal(|| None::<String>);
    let purchase_first = port.clone();
    let purchase_res = use_resource(move || {
        let p = purchase_first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_capture_purchase().await)
        }
    });
    let identities_first = port.clone();
    let identities_res = use_resource(move || {
        let p = identities_first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_identities().await)
        }
    });
    let second = port.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        async move {
            let held_create = pending.read().clone();
            match held_create {
                Some(create) => p.create_lead(&create).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_context_raw = context.read();
    let got_context = tenant_record_current((*got_context_raw).as_ref(), &stamp_now);
    let (ctx, ctx_error) = match got_context {
        None => (None, None),
        Some(Ok(found)) => (Some(found.clone()), None),
        Some(Err(error)) => (None, Some(error.clone())),
    };
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), pending.read().clone()) {
        (Some(Ok(Some(done))), Some(create)) if lead_create_receipt_matches(&done, &create) => {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(CrmError::Unavailable(
                "The recorded response did not match this lead. Retry this capture or reload the leads."
                    .to_owned(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting =
        pending.read().is_some() && matches!(*submit.state().read(), UseResourceState::Pending);
    let held_uncertain = matches!(&submit_error, Some(CrmError::Unavailable(_)));
    let locked = submitting || held_uncertain;
    let done_id = receipt.as_ref().map(|done| done.id.clone());
    let show_id = done_id.clone();
    let title_now = title.read().clone();
    let contact_now = contact_name.read().clone();
    let detail_now = contact_detail.read().clone();
    let source_now = source.read().clone();
    let evidence_now = evidence.read().clone();
    let campaign_now = campaign.read().clone();
    let brief_now = brief.read().clone();
    let due_now = due.read().clone();
    let validation_now = validation.read().clone();
    let got_purchase_raw = purchase_res.read();
    let got_purchase = tenant_record_current((*got_purchase_raw).as_ref(), &stamp_now);
    let (purchase_ctx, purchase_failed) = match got_purchase {
        Some(Ok(Some(found))) => (Some(found.clone()), false),
        Some(Ok(None)) => (None, false),
        Some(Err(_)) => (None, true),
        None => (None, false),
    };
    let purchase_note_now = capture_purchase_block(
        purchase_ctx.as_ref(),
        !campaign_now.trim().is_empty(),
    );
    let capture_allowed = purchase_note_now.is_none() && !purchase_failed;
    let got_identities_raw = identities_res.read();
    let got_identities = tenant_record_current((*got_identities_raw).as_ref(), &stamp_now);
    let (ids, ids_failed) = match got_identities {
        Some(Ok(found)) => (Some(found.clone()), false),
        Some(Err(_)) => (None, true),
        None => (None, false),
    };
    let account_now = account.read().clone();
    let existing_now = contact.read().clone();
    let captured_source = source_at.read().clone();
    let stale = ctx.as_ref().is_some_and(|found| {
        draft_stale(
            captured_source.as_deref(),
            &capture_link_source(found, ids.as_ref()),
        )
    });
    let locked = locked || stale || purchase_failed || purchase_note_now.is_some();
    use_effect(move || {
        let got_raw = context.read();
        let got_ids_raw = identities_res.read();
        let stamp = live_stamp.read().clone();
        let got = tenant_record_current((*got_raw).as_ref(), &stamp);
        let got_ids = tenant_record_current((*got_ids_raw).as_ref(), &stamp);
        if let Some(Ok(found)) = got {
            let linked = match got_ids {
                Some(Ok(ids)) => Some(ids),
                _ => None,
            };
            let fingerprint = capture_link_source(found, linked);
            let plain = capture_source(found);
            let mut held = source_at;
            let current = held.read().clone();
            if current.is_none() || current.as_deref() == Some(plain.as_str()) {
                held.set(Some(fingerprint));
            }
        }
    });
    let reload_capture = Callback::new(move |_: ()| {
        source_at.set(None);
        let mut c = context;
        c.restart();
        let mut p = purchase_res;
        p.restart();
        let mut i = identities_res;
        i.restart();
    });
    let retry_context = Callback::new(move |_: ()| {
        source_at.set(None);
        let mut r = context;
        r.restart();
        let mut p = purchase_res;
        p.restart();
        let mut i = identities_res;
        i.restart();
    });
    let capture_definitive = definitive_error(submit_error.as_ref());
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if capture_definitive {
            pending.set(None);
            forget_intent("crm-lead-capture");
        }
        let mut s = submit;
        s.restart();
        source_at.set(None);
        let mut c = context;
        c.restart();
        let mut p = purchase_res;
        p.restart();
        let mut i = identities_res;
        i.restart();
    });
    let capture_restore = restore_intent(submit_error.as_ref());
    let ctx_for_submit = ctx.clone();
    let ids_for_submit = ids.clone();
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Capture lead", &holding_slug)}
            section { class: "crm-card", aria_label: "Capture lead",
                h2 { class: "crm-h2", "Capture lead" }
                if got_context.is_none() {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(error) = &ctx_error {
                    {fail_block(error, retry_context)}
                }
                if let Some(found) = &ctx {
                    if let Some(note) = capture_block(found) {
                        p { class: "crm-muted", role: "status", "{note}" }
                    } else if found.branches.is_empty() {
                        p { class: "crm-muted", role: "status",
                            "No branch is available for a new lead."
                        }
                    } else if let Some(done) = &receipt {
                        div { class: "crm-done", role: "status",
                            p { class: "crm-empty-title", "Lead captured" }
                            p { class: "crm-muted",
                                "Lead version {done.version} was recorded."
                            }
                            button {
                                class: "crm-btn crm-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    if let Some(id) = show_id.clone() {
                                        on_created.call(id);
                                    }
                                },
                                "Show the new lead"
                            }
                        }
                    } else {
                        if stale {
                            p { class: "crm-error", role: "alert", "{SOURCE_CHANGED_TEXT}" }
                            div { class: "crm-actions",
                                button {
                                    class: "crm-btn crm-btn-ghost",
                                    type: "button",
                                    onclick: move |_| reload_capture.call(()),
                                    "Reload leads"
                                }
                            }
                        }
                        if let Some(note) = &purchase_note_now {
                            p { class: "crm-muted", role: "status", "{note}" }
                        }
                        label { class: "crm-form-label", r#for: "crm-lead-branch",
                            "Branch"
                            BranchField {
                                branches: found.branches.clone(),
                                value: branch,
                                disabled: locked,
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-lead-account",
                            "Existing account (optional)"
                            select {
                                id: "crm-lead-account",
                                class: "crm-input",
                                value: "{account_now}",
                                disabled: locked,
                                onchange: move |event| {
                                    account.set(event.value());
                                    contact.set(String::new());
                                },
                                option { value: "", "New individual prospect" }
                                if let Some(found_ids) = &ids {
                                    for item in capture_accounts(found_ids) {
                                        option { key: "{item.id}", value: "{item.id}", "{item.name}" }
                                    }
                                }
                            }
                        }
                        if !account_now.trim().is_empty() {
                            label { class: "crm-form-label", r#for: "crm-lead-existing-contact",
                                "Existing contact (optional)"
                                select {
                                    id: "crm-lead-existing-contact",
                                    class: "crm-input",
                                    value: "{existing_now}",
                                    disabled: locked,
                                    onchange: move |event| contact.set(event.value()),
                                    option { value: "", "Create contact in this account" }
                                    if let Some(found_ids) = &ids {
                                        for item in capture_contacts(found_ids, &account_now) {
                                            option { key: "{item.id}", value: "{item.id}", "{item.name}" }
                                        }
                                    }
                                }
                            }
                        }
                        if ids_failed {
                            p { class: "crm-muted", role: "status",
                                "Existing accounts are unavailable right now. You can still capture a new individual prospect."
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-lead-title",
                            "Inquiry title"
                            input {
                                id: "crm-lead-title",
                                class: "crm-input",
                                value: "{title_now}",
                                disabled: locked,
                                oninput: move |event| title.set(event.value()),
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-lead-contact",
                            "Contact name"
                            input {
                                id: "crm-lead-contact",
                                class: "crm-input",
                                value: "{contact_now}",
                                disabled: locked,
                                oninput: move |event| contact_name.set(event.value()),
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-lead-detail",
                            "Contact details and requested channel"
                            textarea {
                                id: "crm-lead-detail",
                                class: "crm-input crm-area",
                                value: "{detail_now}",
                                disabled: locked,
                                oninput: move |event| contact_detail.set(event.value()),
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-lead-source",
                            "Inquiry source"
                            input {
                                id: "crm-lead-source",
                                class: "crm-input",
                                value: "{source_now}",
                                disabled: locked,
                                oninput: move |event| source.set(event.value()),
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-lead-evidence",
                            "Source evidence"
                            textarea {
                                id: "crm-lead-evidence",
                                class: "crm-input crm-area",
                                value: "{evidence_now}",
                                disabled: locked,
                                oninput: move |event| evidence.set(event.value()),
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-lead-campaign",
                            "Campaign"
                            select {
                                id: "crm-lead-campaign",
                                class: "crm-input",
                                value: "{campaign_now}",
                                disabled: locked,
                                onchange: move |event| campaign.set(event.value()),
                                option { value: "", "No linked campaign" }
                                for item in found.campaigns.clone() {
                                    option { key: "{item.id}", value: "{item.id}", "{campaign_label(&item)}" }
                                }
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-lead-brief",
                            "Customer needs and conditions"
                            textarea {
                                id: "crm-lead-brief",
                                class: "crm-input crm-area",
                                value: "{brief_now}",
                                disabled: locked,
                                oninput: move |event| brief.set(event.value()),
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-lead-due",
                            "Follow-up due date"
                            input {
                                id: "crm-lead-due",
                                class: "crm-input",
                                type: "{DATE_INPUT_TYPE}",
                                placeholder: "{DATE_INPUT_PLACEHOLDER}",
                                value: "{due_now}",
                                disabled: locked,
                                oninput: move |event| due.set(event.value()),
                            }
                        }
                        if let Some(message) = &validation_now {
                            p { class: "crm-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &submit_error {
                            {fail_block(error, retry_submit)}
                        }
                        button {
                            class: "crm-btn",
                            type: "button",
                            disabled: locked,
                            onclick: move |_| {
                                let Some(found) = ctx_for_submit.clone() else {
                                    return;
                                };
                                if let Some(message) = draft_block(stale, capture_allowed) {
                                    validation.set(Some(message));
                                    return;
                                }
                                if held_uncertain {
                                    let Some(prev) = pending.read().clone() else {
                                        return;
                                    };
                                    let same = branch.read().trim() == prev.branch_id.as_str()
                                        && title.read().trim() == prev.title.as_str()
                                        && contact_name.read().trim() == prev.contact_name.as_str()
                                        && contact_detail.read().trim() == prev.contact_detail.as_str()
                                        && source.read().trim() == prev.source.as_str()
                                        && evidence.read().trim()
                                            == prev.source_evidence.as_deref().unwrap_or("")
                                        && campaign.read().trim()
                                            == prev.campaign_id.as_deref().unwrap_or("")
                                        && account.read().trim()
                                            == prev.account_id.as_deref().unwrap_or("")
                                        && contact.read().trim()
                                            == prev.contact_id.as_deref().unwrap_or("")
                                        && brief.read().trim() == prev.brief.as_str()
                                        && due.read().trim() == prev.due_date.as_str();
                                    if same {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    } else {
                                        validation.set(Some(
                                            "This lead is already being captured. Retry the recorded capture or reload the leads."
                                                .to_owned(),
                                        ));
                                    }
                                    return;
                                }
                                match build_lead_create_linked(
                                    &found,
                                    ids_for_submit.as_ref(),
                                    &branch.read(),
                                    &title.read(),
                                    &contact_name.read(),
                                    &contact_detail.read(),
                                    &source.read(),
                                    &evidence.read(),
                                    &campaign.read(),
                                    &account.read(),
                                    &contact.read(),
                                    &brief.read(),
                                    &due.read(),
                                ) {
                                    Ok(mut create) => {
                                        validation.set(None);
                                        if let Some(prev) = pending.read().clone() {
                                            let mut held = create.clone();
                                            held.intent = prev.intent.clone();
                                            if held == prev && capture_restore {
                                                create.intent = prev.intent;
                                            }
                                        }
                                        let mut plain = create.clone();
                                        plain.intent = String::new();
                                        let fingerprint = lead_create_key(&plain);
                                        if capture_restore {
                                            if let Some(saved) = stored_intent(
                                                "crm-lead-capture",
                                                &fingerprint,
                                            ) {
                                                create.intent = saved;
                                            }
                                        }
                                        remember_intent(
                                            "crm-lead-capture",
                                            &fingerprint,
                                            &create.intent,
                                        );
                                        pending.set(Some(create));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => validation.set(Some(message)),
                                }
                            },
                            if submitting { "Capturing…" } else { "Capture lead" }
                        }
                    }
                }
            }
        }
    }
}

struct LeadLoad {
    page: LeadPage,
    more_error: Option<CrmError>,
}

#[allow(non_snake_case)]
pub fn lead_scope_key(port: &Arc<dyn CrmPort>, holding_slug: &str) -> String {
    source_fingerprint(&[
        tenant_key(holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
        format!("{:p}", Arc::as_ptr(port)),
    ])
}

#[allow(non_snake_case)]
pub fn LeadList(port: Arc<dyn CrmPort>, holding_slug: String) -> Element {
    let key = lead_scope_key(&port, &holding_slug);
    rsx! { for identity in [key] { ScopedLeadList { key: "{identity}", port: HomePort(port.clone()), holding_slug: holding_slug.clone() } } }
}

#[component]
fn ScopedLeadList(port: HomePort, holding_slug: String) -> Element {
    let port = port.0;
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    let mut picked = use_signal(|| None::<String>);
    if *live_stamp.read() != stamp_now {
        let held_pick = picked.read().clone();
        let held_stamp = live_stamp.read().clone();
        let next_pick = pick_for_stamp(&held_pick, &held_stamp, &stamp_now);
        picked.set(next_pick);
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let mut pages_wanted = use_signal(|| 1u32);
    let mut applied_search = use_signal(String::new);
    let mut applied_stage = use_signal(|| None::<String>);
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let want_pages = pages_wanted.read().max(1);
            let search = applied_search.read().clone();
            let stage = applied_stage.read().clone();
            let mut merged: Vec<Lead> = Vec::new();
            let mut cursor: Option<String> = None;
            let mut next_cursor: Option<String> = None;
            let mut more_error: Option<CrmError> = None;
            let mut failed: Option<CrmError> = None;
            for _ in 0..want_pages {
                let fetched = p
                    .list_leads_filtered(cursor.as_deref(), &search, stage.as_deref())
                    .await;
                match fetched {
                    Ok(page) => {
                        append_leads(&mut merged, &page);
                        next_cursor = page.next_cursor.clone();
                        cursor = page.next_cursor;
                        if cursor.is_none() {
                            break;
                        }
                    }
                    Err(error) => {
                        if cursor.is_none() {
                            failed = Some(error);
                        } else {
                            more_error = Some(error);
                        }
                        break;
                    }
                }
            }
            let result = match failed {
                Some(error) => Err(error),
                None => Ok(LeadLoad {
                    page: LeadPage {
                        items: merged,
                        next_cursor,
                    },
                    more_error,
                }),
            };
            (stamp, result)
        }
    });
    let mut capture_open = use_signal(|| false);
    let mut search_text = use_signal(String::new);
    let mut stage_text = use_signal(String::new);
    let mut filter_error = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let want = picked.read().clone();
            let key = source_fingerprint(&[stamp, want.clone().unwrap_or_default()]);
            let result = match want {
                Some(id) => p.get_lead(&id).await,
                None => Ok(None),
            };
            (key, result)
        }
    });
    let got_raw = list.read();
    let got = tenant_record_current((*got_raw).as_ref(), &stamp_now);
    let (rows, next_cursor_now, more_error_now, list_error) = match view(got) {
        View::Ready(load) => (
            lead_rows(&load.page),
            load.page.next_cursor.clone(),
            load.more_error.clone(),
            None,
        ),
        View::Fail(error) => (Vec::new(), None, None, Some(error.clone())),
        View::Wait => (Vec::new(), None, None, None),
    };
    let waiting = got.is_none();
    let want = picked.read().clone();
    let capture_now = *capture_open.read();
    let search_now = search_text.read().clone();
    let stage_now = stage_text.read().clone();
    let filter_note = filter_error.read().clone();
    let filtered_now = !applied_search.read().is_empty() || applied_stage.read().is_some();
    let activities_id = activities_lead(&want);
    let got_record_raw = record.read();
    let record_key = activities_id
        .as_ref()
        .map(|id| source_fingerprint(&[stamp_now.clone(), id.clone()]));
    let record_now = record_key
        .as_ref()
        .and_then(|key| tenant_record_current((*got_record_raw).as_ref(), key));
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let apply_filter = Callback::new(move |_: ()| {
        match build_lead_filter(&search_text.read(), &stage_text.read()) {
            Ok((search, stage)) => {
                filter_error.set(None);
                applied_search.set(search);
                applied_stage.set(stage);
                pages_wanted.set(1);
            }
            Err(note) => filter_error.set(Some(note)),
        }
    });
    let clear_filter = Callback::new(move |_: ()| {
        filter_error.set(None);
        search_text.set(String::new());
        stage_text.set(String::new());
        applied_search.set(String::new());
        applied_stage.set(None);
        pages_wanted.set(1);
    });
    let load_more = Callback::new(move |_: ()| {
        let next = pages_wanted.read().saturating_add(1);
        pages_wanted.set(next);
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let created = Callback::new(move |id: String| {
        capture_open.set(false);
        picked.set(Some(id));
        let mut r = list;
        r.restart();
    });
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Leads", &holding_slug)}
            section { class: "crm-card", aria_label: "Leads",
                h2 { class: "crm-h2", "Leads" }
                div { class: "crm-actions",
                    label { class: "crm-form-label", r#for: "crm-lead-search",
                        "Search leads"
                        input {
                            id: "crm-lead-search",
                            class: "crm-input",
                            value: "{search_now}",
                            placeholder: "Title, contact or customer",
                            oninput: move |event| search_text.set(event.value()),
                        }
                    }
                    label { class: "crm-form-label", r#for: "crm-lead-stage",
                        "Stage"
                        select {
                            id: "crm-lead-stage",
                            class: "crm-input",
                            value: "{stage_now}",
                            onchange: move |event| stage_text.set(event.value()),
                            option { value: "", "All stages" }
                            for stage in STAGE_FILTERS {
                                option { key: "{stage}", value: "{stage}",
                                    "{stage_filter_label(stage)}"
                                }
                            }
                        }
                    }
                    button {
                        class: "crm-btn",
                        type: "button",
                        onclick: move |_| apply_filter.call(()),
                        onkeydown: move |evt| {
                            let key = evt.key();
                            if search_key(&key) {
                                evt.prevent_default();
                                evt.stop_propagation();
                                if !evt.is_auto_repeating() {
                                    apply_filter.call(());
                                }
                            }
                        },
                        "Search"
                    }
                    button {
                        class: "crm-btn crm-btn-ghost",
                        type: "button",
                        onclick: move |_| clear_filter.call(()),
                        "Clear"
                    }
                    button {
                        class: "crm-btn",
                        type: "button",
                        onclick: move |_| capture_open.set(true),
                        "Capture lead"
                    }
                }
                if let Some(note) = &filter_note {
                    p { class: "crm-error", role: "alert", "{note}" }
                }
                if waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "crm-empty",
                        if filtered_now {
                            p { class: "crm-empty-title", "No leads match" }
                        }
                        if !filtered_now {
                            p { class: "crm-empty-title", "No leads yet" }
                        }
                        p { class: "crm-muted", "New leads will appear here as soon as they arrive." }
                    }
                }
                div { class: "crm-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "crm-row crm-row-active" } else { "crm-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "crm-row-title", "{row.title}" }
                                span { class: "crm-row-sub", "{row.sub}" }
                            }
                            span { class: "crm-row-amount", "{row.amount}" }
                        }
                    }
                }
                if let Some(error) = &more_error_now {
                    {fail_block(error, retry_list)}
                }
                if next_cursor_now.is_some() && more_error_now.is_none() {
                    div { class: "crm-actions",
                        button {
                            class: "crm-btn crm-btn-ghost",
                            type: "button",
                            onclick: move |_| load_more.call(()),
                            "Load more leads"
                        }
                    }
                }
            }
            if capture_now {
                button {
                    class: "crm-scrim",
                    type: "button",
                    aria_label: "Close capture lead",
                    onclick: move |_| capture_open.set(false),
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            capture_open.set(false);
                        }
                    },
                }
                section { class: "crm-drawer", role: "dialog", aria_modal: "true", aria_label: "Capture lead",
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            capture_open.set(false);
                        }
                    },
                    div { class: "crm-drawer-head",
                        h2 { class: "crm-h2", "Capture lead" }
                        button {
                            class: "crm-btn crm-btn-ghost",
                            type: "button",
                            autofocus: true,
                            onclick: move |_| capture_open.set(false),
                            "Close"
                        }
                    }
                    LeadCapturePanel {
                        key: "capture-{stamp_now}",
                        port: CapturePort(port.clone()),
                        holding_slug: holding_slug.clone(),
                        on_created: created,
                    }
                }
            }
            if let Some(id) = &activities_id {
                section { class: "crm-card", aria_label: "Lead record",
                    h2 { class: "crm-h2", "Lead {id}" }
                    button {
                        class: "crm-btn crm-btn-ghost",
                        r#type: "button",
                        onclick: move |_| picked.set(None),
                        "Close lead"
                    }
                    match view(record_now) {
                        View::Wait => rsx! { p { class: "crm-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(lead)) => lead_detail(lead),
                        View::Ready(None) => not_found("Lead not found"),
                    }
                }
            }
            if let Some(id) = &activities_id {
                LeadOpportunity {
                    key: "opp-{stamp_now}-{id}",
                    port: OppPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    lead_id: id.clone(),
                }
            }
            if let Some(id) = &activities_id {
                LeadGuestLink {
                    key: "guest-{stamp_now}-{id}",
                    port: ActPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    lead_id: id.clone(),
                }
            }
            if let Some(id) = &activities_id {
                LeadCaseHistory {
                    key: "case-{stamp_now}-{id}",
                    port: HistPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    lead_id: id.clone(),
                }
            }
            if let Some(id) = &activities_id {
                LeadActivities {
                    key: "{stamp_now}-{id}",
                    port: ActivitiesPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    lead_id: id.clone(),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn OpportunitiesPanel(port: Arc<dyn CrmPort>, holding_slug: String) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    let mut picked = use_signal(|| None::<String>);
    if *live_stamp.read() != stamp_now {
        let held_pick = picked.read().clone();
        let held_stamp = live_stamp.read().clone();
        let next_pick = pick_for_stamp(&held_pick, &held_stamp, &stamp_now);
        picked.set(next_pick);
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let stages = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let mut loaded: Vec<(String, Result<LeadPage, CrmError>)> = Vec::new();
            for stage in OPPORTUNITY_STAGES {
                let mut merged: Vec<Lead> = Vec::new();
                let mut cursor: Option<String> = None;
                let mut seen_cursors: Vec<Option<String>> = Vec::new();
                let mut failed: Option<CrmError> = None;
                loop {
                    seen_cursors.push(cursor.clone());
                    match p
                        .list_leads_filtered(cursor.as_deref(), "", Some(stage))
                        .await
                    {
                        Ok(page) => {
                            let next_cursor = page.next_cursor.clone();
                            append_leads(&mut merged, &page);
                            if next_cursor.is_none() || seen_cursors.contains(&next_cursor) {
                                break;
                            }
                            cursor = next_cursor;
                        }
                        Err(error) => {
                            failed = Some(error);
                            break;
                        }
                    }
                }
                let page = match failed {
                    Some(error) => Err(error),
                    None => Ok(LeadPage {
                        items: merged,
                        next_cursor: None,
                    }),
                };
                loaded.push((stage.to_owned(), page));
            }
            (stamp, loaded)
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = stages;
        r.restart();
    });
    let got_raw = stages.read();
    let got = tenant_record_current((*got_raw).as_ref(), &stamp_now);
    let waiting = got.is_none();
    let sections: Vec<(String, String, Vec<Row>, String, Option<CrmError>)> = match got {
        Some(loaded) => loaded
            .iter()
            .map(|(stage, result)| {
                let label = stage_filter_label(stage);
                match result {
                    Ok(page) => {
                        let staged: Vec<Lead> = opportunity_stage_leads(page, stage)
                            .iter()
                            .map(|lead| (*lead).clone())
                            .collect();
                        let rows = lead_rows(&LeadPage {
                            items: staged.clone(),
                            next_cursor: None,
                        });
                        (stage.clone(), label, rows, forecast_line(&staged), None)
                    }
                    Err(error) => (stage.clone(), label, Vec::new(), String::new(), Some(error.clone())),
                }
            })
            .collect(),
        _ => Vec::new(),
    };
    let want = picked.read().clone();
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Opportunities", &holding_slug)}
            section { class: "crm-card", aria_label: "Opportunities by stage",
                h2 { class: "crm-h2", "Opportunities" }
                p { class: "crm-muted",
                    "Qualified opportunities by pipeline stage. Choose one to link a quote, move its stage, or record a win or loss."
                }
                if waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                for (stage, label, rows, forecast, error) in sections {
                    section { class: "crm-card", key: "{stage}", aria_label: "{label} opportunities",
                        h3 { class: "crm-h2", "{label}" }
                        if let Some(error) = &error {
                            {fail_block(error, retry.clone())}
                        }
                        if error.is_none() {
                            p { class: "crm-muted", "{rows.len()} opportunities · Forecast {forecast}" }
                            if rows.is_empty() {
                                p { class: "crm-muted", "No opportunities in this stage yet." }
                            }
                            div { class: "crm-rows",
                                for row in rows {
                                    button {
                                        key: "{row.id}",
                                        class: if want.as_ref() == Some(&row.id) { "crm-row crm-row-active" } else { "crm-row" },
                                        aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                        onclick: move |_| picked.set(Some(row.id.clone())),
                                        span {
                                            span { class: "crm-row-title", "{row.title}" }
                                            span { class: "crm-row-sub", "{row.sub}" }
                                        }
                                        span { class: "crm-row-amount", "{row.amount}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                LeadOpportunity {
                    key: "opp-{stamp_now}-{id}",
                    port: OppPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    lead_id: id.clone(),
                }
            }
        }
    }
}

#[derive(Clone)]
struct HistPort(Arc<dyn CrmPort>);

impl PartialEq for HistPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn LeadCaseHistory(port: HistPort, holding_slug: String, lead_id: String) -> Element {
    CaseHistoryPanel(port.0, holding_slug, lead_id)
}

#[allow(non_snake_case)]
pub fn CaseHistoryPanel(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    lead_id: String,
) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
        lead_id.clone(),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want_lead = lead_id.clone();
    let history = use_resource(move || {
        let p = first.clone();
        let want_lead = want_lead.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.list_case_events(&want_lead).await)
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = history;
        r.restart();
    });
    let got_raw = history.read();
    let got = tenant_record_current((*got_raw).as_ref(), &stamp_now);
    let (rows, error) = match view(got) {
        View::Ready(events) => (case_event_rows(events), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = got.is_none();
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Case history", &holding_slug)}
            section { class: "crm-card", aria_label: "Case history",
                h2 { class: "crm-h2", "Case history" }
                p { class: "crm-muted", "Recorded decisions for this lead, newest first." }
                if waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(error) = &error {
                    {fail_block(error, retry)}
                }
                if !waiting && error.is_none() && rows.is_empty() {
                    div { class: "crm-empty",
                        p { class: "crm-empty-title", "No recorded decisions yet" }
                        p { class: "crm-muted", "Lead and opportunity decisions will appear here as they are recorded." }
                    }
                }
                div { class: "crm-rows",
                    for row in rows.clone() {
                        div {
                            key: "{row.id}",
                            class: "crm-row",
                            span {
                                span { class: "crm-row-title", "{row.title}" }
                                span { class: "crm-row-sub", "{row.sub}" }
                            }
                            span { class: "crm-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn WorkLeadRecord(port: ActPort, holding_slug: String, id: String) -> Element {
    LeadRecord(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn WorkPanel(port: Arc<dyn CrmPort>, holding_slug: String) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let work = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.list_work().await)
        }
    });
    let mut picked_lead = use_signal(|| None::<String>);
    let mut picked_activity = use_signal(|| None::<String>);
    let mut queue = use_signal(|| "all".to_owned());
    let mut queue_error = use_signal(|| None::<String>);
    let retry = Callback::new(move |_: ()| {
        let mut r = work;
        r.restart();
    });
    let got_raw = work.read();
    let got = tenant_record_current((*got_raw).as_ref(), &stamp_now);
    let (entries, error) = match view(got) {
        View::Ready(found) => (found.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = got.is_none();
    let (todo, waiting_count, completed) = activity_work_counts(&entries);
    let queue_now = queue.read().clone();
    let queue_error_now = queue_error.read().clone();
    let shown = work_entries_for_queue(&entries, &queue_now);
    let queue_label = if queue_now == "all" {
        "all queues".to_owned()
    } else {
        work_queue_label(&queue_now).to_lowercase()
    };
    let rows: Vec<(WorkEntry, Row)> = shown
        .iter()
        .map(|entry| (entry.clone(), work_row(entry)))
        .collect();
    let picked_lead_now = picked_lead.read().clone();
    let picked_activity_now = picked_activity.read().clone();
    let has_picked = picked_lead_now.is_some() || picked_activity_now.is_some();
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("CRM work", &holding_slug)}
            section { class: "crm-card", aria_label: "CRM work queue",
                h2 { class: "crm-h2", "CRM work" }
                p { class: "crm-muted", "Leads and activities needing attention, in server order." }
                if waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(error) = &error {
                    {fail_block(error, retry)}
                }
                if !waiting && error.is_none() && entries.is_empty() {
                    div { class: "crm-empty",
                        p { class: "crm-empty-title", "No CRM work" }
                        p { class: "crm-muted", "Leads and activities needing attention will appear here." }
                    }
                }
                if !entries.is_empty() {
                    p { class: "crm-muted", "{todo} to do · {waiting_count} waiting · {completed} completed" }
                    label { class: "crm-form-label", r#for: "crm-work-queue",
                        "Queue"
                        select {
                            id: "crm-work-queue",
                            class: "crm-input",
                            value: "{queue_now}",
                            disabled: waiting,
                            onchange: move |event| {
                                match build_work_queue_filter(&event.value()) {
                                    Ok(found) => {
                                        queue_error.set(None);
                                        queue.set(found);
                                        picked_lead.set(None);
                                        picked_activity.set(None);
                                    }
                                    Err(message) => queue_error.set(Some(message)),
                                }
                            },
                            option { value: "all", "All queues" }
                            option { value: "todo", "To do" }
                            option { value: "waiting", "Waiting" }
                            option { value: "completed", "Completed" }
                        }
                    }
                }
                if let Some(message) = &queue_error_now {
                    p { class: "crm-error", role: "alert", "{message}" }
                }
                if !waiting && error.is_none() && !entries.is_empty() && shown.is_empty() {
                    div { class: "crm-empty",
                        p { class: "crm-empty-title", "No work in this queue" }
                        p { class: "crm-muted", "No leads or activities are in {queue_label} right now. Choose another queue to see the rest." }
                    }
                }
                div { class: "crm-rows",
                    for (entry, row) in rows.clone() {
                        div {
                            key: "work-{entry.kind}-{entry.id}",
                            class: "crm-row",
                            span {
                                a {
                                    href: "{entry.href}",
                                    span { class: "crm-row-title", "{row.title}" }
                                }
                                span { class: "crm-row-sub", "{row.sub}" }
                            }
                            span { class: "crm-row-amount", "{row.amount}" }
                            if work_can_review(&entry) && entry.kind == "crm_lead" {
                                button {
                                    class: "crm-btn crm-btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| {
                                        picked_activity.set(None);
                                        picked_lead.set(Some(row.id.clone()));
                                    },
                                    "Review lead"
                                }
                            } else if work_can_review(&entry) && entry.kind == "crm_activity" {
                                button {
                                    class: "crm-btn crm-btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| {
                                        picked_lead.set(None);
                                        picked_activity.set(Some(row.id.clone()));
                                    },
                                    "Review activity"
                                }
                            } else if let Some(block) = work_review_block(&entry) {
                                span { class: "crm-action-note", "{block}" }
                            }
                        }
                    }
                }
                if has_picked {
                    button {
                        class: "crm-btn crm-btn-ghost",
                        r#type: "button",
                        onclick: move |_| {
                            picked_lead.set(None);
                            picked_activity.set(None);
                        },
                        "Close review"
                    }
                }
            }
            if let Some(lead_id) = picked_lead_now.clone() {
                WorkLeadRecord {
                    key: "work-lead-{lead_id}",
                    port: ActPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    id: lead_id.clone(),
                }
            }
            if let Some(activity_id) = picked_activity_now.clone() {
                LeadActivityChange {
                    key: "work-act-change-{activity_id}",
                    port: ActPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    activity_id: activity_id.clone(),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ActivityWorkPanel(port: Arc<dyn CrmPort>, holding_slug: String) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let work = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.list_activity_work().await)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut queue = use_signal(|| "all".to_owned());
    let mut queue_error = use_signal(|| None::<String>);
    let retry = Callback::new(move |_: ()| {
        let mut r = work;
        r.restart();
    });
    let got_raw = work.read();
    let got = tenant_record_current((*got_raw).as_ref(), &stamp_now);
    let (entries, error) = match view(got) {
        View::Ready(found) => (found.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = got.is_none();
    let (todo, waiting_count, completed) = activity_work_counts(&entries);
    let queue_now = queue.read().clone();
    let queue_error_now = queue_error.read().clone();
    let shown = work_entries_for_queue(&entries, &queue_now);
    let queue_label = if queue_now == "all" {
        "all queues".to_owned()
    } else {
        work_queue_label(&queue_now).to_lowercase()
    };
    let rows: Vec<(WorkEntry, Row)> = shown
        .iter()
        .map(|entry| (entry.clone(), work_row(entry)))
        .collect();
    let picked_now = picked.read().clone();
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("CRM activity work", &holding_slug)}
            section { class: "crm-card", aria_label: "CRM activity work",
                h2 { class: "crm-h2", "CRM activity work" }
                p { class: "crm-muted", "Your assigned, requested and team activities, in server order." }
                if waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(error) = &error {
                    {fail_block(error, retry)}
                }
                if !waiting && error.is_none() && entries.is_empty() {
                    div { class: "crm-empty",
                        p { class: "crm-empty-title", "No activity work" }
                        p { class: "crm-muted", "Activities needing attention will appear here." }
                    }
                }
                if !entries.is_empty() {
                    p { class: "crm-muted", "{todo} to do · {waiting_count} waiting · {completed} completed" }
                    label { class: "crm-form-label", r#for: "crm-act-work-queue",
                        "Queue"
                        select {
                            id: "crm-act-work-queue",
                            class: "crm-input",
                            value: "{queue_now}",
                            disabled: waiting,
                            onchange: move |event| {
                                match build_work_queue_filter(&event.value()) {
                                    Ok(found) => {
                                        queue_error.set(None);
                                        queue.set(found);
                                        picked.set(None);
                                    }
                                    Err(message) => queue_error.set(Some(message)),
                                }
                            },
                            option { value: "all", "All queues" }
                            option { value: "todo", "To do" }
                            option { value: "waiting", "Waiting" }
                            option { value: "completed", "Completed" }
                        }
                    }
                }
                if let Some(message) = &queue_error_now {
                    p { class: "crm-error", role: "alert", "{message}" }
                }
                if !waiting && error.is_none() && !entries.is_empty() && shown.is_empty() {
                    div { class: "crm-empty",
                        p { class: "crm-empty-title", "No activity work in this queue" }
                        p { class: "crm-muted", "No activities are in {queue_label} right now. Choose another queue to see the rest." }
                    }
                }
                div { class: "crm-rows",
                    for (entry, row) in rows.clone() {
                        div {
                            key: "act-work-{entry.id}",
                            class: "crm-row",
                            span {
                                a {
                                    href: "{entry.href}",
                                    span { class: "crm-row-title", "{row.title}" }
                                }
                                span { class: "crm-row-sub", "{row.sub}" }
                            }
                            span { class: "crm-row-amount", "{row.amount}" }
                            if work_can_review(&entry) {
                                button {
                                    class: "crm-btn crm-btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| picked.set(Some(row.id.clone())),
                                    "Review activity"
                                }
                            } else if let Some(block) = work_review_block(&entry) {
                                span { class: "crm-action-note", "{block}" }
                            }
                        }
                    }
                }
                if picked_now.is_some() {
                    button {
                        class: "crm-btn crm-btn-ghost",
                        r#type: "button",
                        onclick: move |_| picked.set(None),
                        "Close review"
                    }
                }
            }
            if let Some(activity_id) = picked_now.clone() {
                LeadActivityChange {
                    key: "act-work-change-{activity_id}",
                    port: ActPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    activity_id: activity_id.clone(),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CalendarPanel(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    company_id: String,
    user_id: String,
    scope_ids: Vec<String>,
) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let mut pending = use_signal(|| None::<CalendarLeadFactsQuery>);
    let leads = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let pending_query = pending.read().clone();
            let key = source_fingerprint(&[
                stamp,
                pending_query
                    .as_ref()
                    .map(calendar_query_key)
                    .unwrap_or_default(),
            ]);
            let result = match pending_query {
                Some(query) => p.list_calendar_leads(&query).await,
                None => Ok(Vec::new()),
            };
            (key, result)
        }
    });
    let mut from = use_signal(String::new);
    let mut to = use_signal(String::new);
    let mut mode = use_signal(|| "mine".to_owned());
    let mut search = use_signal(String::new);
    let mut branch = use_signal(String::new);
    let mut department = use_signal(String::new);
    let mut person = use_signal(String::new);
    let mut validation = use_signal(|| None::<String>);
    let retry = Callback::new(move |_: ()| {
        let mut r = leads;
        r.restart();
    });
    let pending_now = pending.read().clone();
    let queried = pending_now.is_some();
    let leads_key_now = source_fingerprint(&[
        stamp_now.clone(),
        pending_now
            .as_ref()
            .map(calendar_query_key)
            .unwrap_or_default(),
    ]);
    let got_raw = leads.read();
    let got = tenant_record_current((*got_raw).as_ref(), &leads_key_now);
    let (facts, error) = if !queried {
        (Vec::new(), None)
    } else {
        match view(got) {
            View::Ready(found) => (found.clone(), None),
            View::Fail(found_error) => (Vec::new(), Some(found_error.clone())),
            View::Wait => (Vec::new(), None),
        }
    };
    let waiting = queried && got.is_none();
    let rows: Vec<(CalendarLeadFact, Row)> = facts
        .iter()
        .map(|fact| (fact.clone(), calendar_row(fact)))
        .collect();
    let mode_now = mode.read().clone();
    let mode_label = calendar_mode_label(&mode_now).to_lowercase();
    let from_now = from.read().clone();
    let to_now = to.read().clone();
    let search_now = search.read().clone();
    let branch_now = branch.read().clone();
    let department_now = department.read().clone();
    let person_now = person.read().clone();
    let validation_now = validation.read().clone();
    let company_now = company_id.clone();
    let user_now = user_id.clone();
    let scopes_now = scope_ids.clone();
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("CRM calendar", &holding_slug)}
            section { class: "crm-card", aria_label: "CRM calendar leads",
                h2 { class: "crm-h2", "CRM calendar" }
                p { class: "crm-muted",
                    "Open leads due in a window, {mode_label} first by due date."
                }
                label { class: "crm-form-label", r#for: "crm-cal-from",
                    "From"
                    input {
                        id: "crm-cal-from",
                        class: "crm-input",
                        r#type: "date",
                        value: "{from_now}",
                        disabled: waiting,
                        oninput: move |event| from.set(event.value()),
                    }
                }
                label { class: "crm-form-label", r#for: "crm-cal-to",
                    "To"
                    input {
                        id: "crm-cal-to",
                        class: "crm-input",
                        r#type: "date",
                        value: "{to_now}",
                        disabled: waiting,
                        oninput: move |event| to.set(event.value()),
                    }
                }
                label { class: "crm-form-label", r#for: "crm-cal-mode",
                    "Show"
                    select {
                        id: "crm-cal-mode",
                        class: "crm-input",
                        value: "{mode_now}",
                        disabled: waiting,
                        onchange: move |event| mode.set(event.value()),
                        option { value: "mine", "Mine" }
                        option { value: "team", "Team" }
                    }
                }
                label { class: "crm-form-label", r#for: "crm-cal-search",
                    "Search titles"
                    input {
                        id: "crm-cal-search",
                        class: "crm-input",
                        value: "{search_now}",
                        disabled: waiting,
                        oninput: move |event| search.set(event.value()),
                    }
                }
                label { class: "crm-form-label", r#for: "crm-cal-branch",
                    "Branch filter"
                    input {
                        id: "crm-cal-branch",
                        class: "crm-input",
                        value: "{branch_now}",
                        disabled: waiting,
                        oninput: move |event| branch.set(event.value()),
                    }
                }
                label { class: "crm-form-label", r#for: "crm-cal-department",
                    "Department filter"
                    input {
                        id: "crm-cal-department",
                        class: "crm-input",
                        value: "{department_now}",
                        disabled: waiting,
                        oninput: move |event| department.set(event.value()),
                    }
                }
                label { class: "crm-form-label", r#for: "crm-cal-person",
                    "Person filter"
                    input {
                        id: "crm-cal-person",
                        class: "crm-input",
                        value: "{person_now}",
                        disabled: waiting,
                        oninput: move |event| person.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "crm-error", role: "alert", "{message}" }
                }
                if let Some(found_error) = &error {
                    {fail_block(found_error, retry)}
                }
                button {
                    class: "crm-btn",
                    type: "button",
                    disabled: waiting,
                    onclick: move |_| {
                        match build_calendar_query(
                            &company_now,
                            &user_now,
                            &scopes_now,
                            &branch.read(),
                            &department.read(),
                            &person.read(),
                            &from.read(),
                            &to.read(),
                            &mode.read(),
                            &search.read(),
                        ) {
                            Ok(query) => {
                                validation.set(None);
                                pending.set(Some(query));
                                let mut r = leads;
                                r.restart();
                            }
                            Err(message) => validation.set(Some(message)),
                        }
                    },
                    if waiting { "Loading…" } else { "Show leads" }
                }
                if !queried {
                    p { class: "crm-muted",
                        "Choose a window, then show the leads due in it."
                    }
                }
                if waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if queried && !waiting && error.is_none() && facts.is_empty() {
                    div { class: "crm-empty",
                        p { class: "crm-empty-title", "No leads due in this window" }
                        p { class: "crm-muted",
                            "No open lead closes in the chosen window for this view."
                        }
                    }
                }
                if !facts.is_empty() {
                    p { class: "crm-muted", "{facts.len()} leads due" }
                }
                div { class: "crm-rows",
                    for (fact, row) in rows.clone() {
                        div {
                            key: "cal-{fact.id}",
                            class: "crm-row",
                            span {
                                a {
                                    href: "/crm/{fact.id}",
                                    span { class: "crm-row-title", "{row.title}" }
                                }
                                span { class: "crm-row-sub", "{row.sub}" }
                            }
                            span { class: "crm-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SalesProjectionPanel(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    company_id: String,
) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let second = port.clone();
    let mut counts_pending = use_signal(|| None::<OpportunityCountsQuery>);
    let counts = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let pending_query = counts_pending.read().clone();
            let key = source_fingerprint(&[
                stamp,
                pending_query
                    .as_ref()
                    .map(opportunity_counts_key)
                    .unwrap_or_default(),
            ]);
            let result = match pending_query {
                Some(query) => p.get_opportunity_counts(&query).await,
                None => Ok(Vec::new()),
            };
            (key, result)
        }
    });
    let mut open_pending = use_signal(|| None::<OpenOpportunitiesQuery>);
    let open = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let pending_query = open_pending.read().clone();
            let key = source_fingerprint(&[
                stamp,
                pending_query
                    .as_ref()
                    .map(open_opportunities_key)
                    .unwrap_or_default(),
            ]);
            let result = match pending_query {
                Some(query) => p.get_open_opportunities(&query).await,
                None => Ok(Vec::new()),
            };
            (key, result)
        }
    });
    let mut branch = use_signal(String::new);
    let mut department = use_signal(String::new);
    let mut customers = use_signal(String::new);
    let mut customer = use_signal(String::new);
    let mut counts_validation = use_signal(|| None::<String>);
    let mut open_validation = use_signal(|| None::<String>);
    let counts_retry = Callback::new(move |_: ()| {
        let mut r = counts;
        r.restart();
    });
    let open_retry = Callback::new(move |_: ()| {
        let mut r = open;
        r.restart();
    });
    let counts_pending_now = counts_pending.read().clone();
    let counts_queried = counts_pending_now.is_some();
    let counts_key_now = source_fingerprint(&[
        stamp_now.clone(),
        counts_pending_now
            .as_ref()
            .map(opportunity_counts_key)
            .unwrap_or_default(),
    ]);
    let counts_got_raw = counts.read();
    let counts_got = tenant_record_current((*counts_got_raw).as_ref(), &counts_key_now);
    let (found_counts, counts_error) = if !counts_queried {
        (Vec::new(), None)
    } else {
        match view(counts_got) {
            View::Ready(found) => (found.clone(), None),
            View::Fail(found_error) => (Vec::new(), Some(found_error.clone())),
            View::Wait => (Vec::new(), None),
        }
    };
    let counts_waiting = counts_queried && counts_got.is_none();
    let counts_rows = match counts_pending.read().clone() {
        Some(query) => opportunity_count_rows(&query, &found_counts),
        None => Vec::new(),
    };
    let counts_total: i64 = found_counts.iter().map(|count| count.count).sum();
    let open_pending_now = open_pending.read().clone();
    let open_queried = open_pending_now.is_some();
    let open_key_now = source_fingerprint(&[
        stamp_now.clone(),
        open_pending_now
            .as_ref()
            .map(open_opportunities_key)
            .unwrap_or_default(),
    ]);
    let open_got_raw = open.read();
    let open_got = tenant_record_current((*open_got_raw).as_ref(), &open_key_now);
    let (found_open, open_error) = if !open_queried {
        (Vec::new(), None)
    } else {
        match view(open_got) {
            View::Ready(found) => (found.clone(), None),
            View::Fail(found_error) => (Vec::new(), Some(found_error.clone())),
            View::Wait => (Vec::new(), None),
        }
    };
    let open_waiting = open_queried && open_got.is_none();
    let open_rows: Vec<(OpenOpportunity, Row)> = found_open
        .iter()
        .map(|opportunity| (opportunity.clone(), open_opportunity_row(opportunity)))
        .collect();
    let branch_now = branch.read().clone();
    let department_now = department.read().clone();
    let customers_now = customers.read().clone();
    let customer_now = customer.read().clone();
    let counts_validation_now = counts_validation.read().clone();
    let open_validation_now = open_validation.read().clone();
    let company_counts = company_id.clone();
    let company_open = company_id.clone();
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Open opportunities", &holding_slug)}
            section { class: "crm-card", aria_label: "Customer open opportunities",
                h2 { class: "crm-h2", "Open opportunities" }
                p { class: "crm-muted",
                    "Open opportunity counts per customer and the open deals for one customer."
                }
                label { class: "crm-form-label", r#for: "crm-proj-branch",
                    "Branch filter"
                    input {
                        id: "crm-proj-branch",
                        class: "crm-input",
                        value: "{branch_now}",
                        disabled: counts_waiting || open_waiting,
                        oninput: move |event| branch.set(event.value()),
                    }
                }
                label { class: "crm-form-label", r#for: "crm-proj-department",
                    "Department filter"
                    input {
                        id: "crm-proj-department",
                        class: "crm-input",
                        value: "{department_now}",
                        disabled: counts_waiting || open_waiting,
                        oninput: move |event| department.set(event.value()),
                    }
                }
                label { class: "crm-form-label", r#for: "crm-proj-customers",
                    "Customers for counts"
                    input {
                        id: "crm-proj-customers",
                        class: "crm-input",
                        value: "{customers_now}",
                        placeholder: "customer-1, customer-2",
                        disabled: counts_waiting,
                        oninput: move |event| customers.set(event.value()),
                    }
                }
                if let Some(message) = &counts_validation_now {
                    p { class: "crm-error", role: "alert", "{message}" }
                }
                if let Some(found_error) = &counts_error {
                    {fail_block(found_error, counts_retry)}
                }
                button {
                    class: "crm-btn",
                    type: "button",
                    disabled: counts_waiting,
                    onclick: move |_| {
                        match build_opportunity_counts_query(
                            &company_counts,
                            &branch.read(),
                            &department.read(),
                            &customers.read(),
                        ) {
                            Ok(query) => {
                                counts_validation.set(None);
                                counts_pending.set(Some(query));
                                let mut r = counts;
                                r.restart();
                            }
                            Err(message) => counts_validation.set(Some(message)),
                        }
                    },
                    if counts_waiting { "Loading…" } else { "Show counts" }
                }
                if !counts_queried {
                    p { class: "crm-muted",
                        "Enter one or more customers, then show their open opportunity counts."
                    }
                }
                if counts_queried && !counts_waiting && counts_error.is_none() {
                    p { class: "crm-muted", "{counts_total} open opportunities in total" }
                }
                div { class: "crm-rows",
                    for row in counts_rows.clone() {
                        div {
                            key: "count-{row.id}",
                            class: "crm-row",
                            span {
                                span { class: "crm-row-title", "{row.title}" }
                                span { class: "crm-row-sub", "{row.sub}" }
                            }
                            span { class: "crm-row-amount", "{row.amount}" }
                        }
                    }
                }
                label { class: "crm-form-label", r#for: "crm-proj-customer",
                    "Customer for open deals"
                    input {
                        id: "crm-proj-customer",
                        class: "crm-input",
                        value: "{customer_now}",
                        disabled: open_waiting,
                        oninput: move |event| customer.set(event.value()),
                    }
                }
                if let Some(message) = &open_validation_now {
                    p { class: "crm-error", role: "alert", "{message}" }
                }
                if let Some(found_error) = &open_error {
                    {fail_block(found_error, open_retry)}
                }
                button {
                    class: "crm-btn",
                    type: "button",
                    disabled: open_waiting,
                    onclick: move |_| {
                        match build_open_opportunities_query(
                            &company_open,
                            &branch.read(),
                            &department.read(),
                            &customer.read(),
                        ) {
                            Ok(query) => {
                                open_validation.set(None);
                                open_pending.set(Some(query));
                                let mut r = open;
                                r.restart();
                            }
                            Err(message) => open_validation.set(Some(message)),
                        }
                    },
                    if open_waiting { "Loading…" } else { "Show open opportunities" }
                }
                if !open_queried {
                    p { class: "crm-muted",
                        "Enter one customer, then show its open opportunities."
                    }
                }
                if open_waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if open_queried && !open_waiting && open_error.is_none() && found_open.is_empty() {
                    div { class: "crm-empty",
                        p { class: "crm-empty-title", "No open opportunities" }
                        p { class: "crm-muted",
                            "This customer has no open opportunities in the chosen scope."
                        }
                    }
                }
                if !found_open.is_empty() {
                    p { class: "crm-muted", "{found_open.len()} open opportunities" }
                }
                div { class: "crm-rows",
                    for (opportunity, row) in open_rows.clone() {
                        div {
                            key: "open-{opportunity.id}",
                            class: "crm-row",
                            span {
                                a {
                                    href: "/crm/{opportunity.id}",
                                    span { class: "crm-row-title", "{row.title}" }
                                }
                                span { class: "crm-row-sub", "{row.sub}" }
                            }
                            span { class: "crm-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AttachmentPolicyPanel(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    company_id: String,
    user_id: String,
) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let second = port.clone();
    let mut account_pending = use_signal(|| None::<AttachmentAccountQuery>);
    let account = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let pending_query = account_pending.read().clone();
            let key = source_fingerprint(&[
                stamp,
                pending_query
                    .as_ref()
                    .map(attachment_account_key)
                    .unwrap_or_default(),
            ]);
            let result = match pending_query {
                Some(query) => p.get_attachment_account_policy(&query).await,
                None => Ok(None),
            };
            (key, result)
        }
    });
    let mut opportunity_pending = use_signal(|| None::<AttachmentOpportunityQuery>);
    let opportunity = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let pending_query = opportunity_pending.read().clone();
            let key = source_fingerprint(&[
                stamp,
                pending_query
                    .as_ref()
                    .map(attachment_opportunity_key)
                    .unwrap_or_default(),
            ]);
            let result = match pending_query {
                Some(query) => p.get_attachment_opportunity_policy(&query).await,
                None => Ok(None),
            };
            (key, result)
        }
    });
    let mut branch = use_signal(String::new);
    let mut department = use_signal(String::new);
    let mut account_target = use_signal(String::new);
    let mut opportunity_target = use_signal(String::new);
    let mut account_validation = use_signal(|| None::<String>);
    let mut opportunity_validation = use_signal(|| None::<String>);
    let account_retry = Callback::new(move |_: ()| {
        let mut r = account;
        r.restart();
    });
    let opportunity_retry = Callback::new(move |_: ()| {
        let mut r = opportunity;
        r.restart();
    });
    let account_pending_now = account_pending.read().clone();
    let account_queried = account_pending_now.is_some();
    let account_key_now = source_fingerprint(&[
        stamp_now.clone(),
        account_pending_now
            .as_ref()
            .map(attachment_account_key)
            .unwrap_or_default(),
    ]);
    let account_got_raw = account.read();
    let account_got = tenant_record_current((*account_got_raw).as_ref(), &account_key_now);
    let (account_policy, account_error) = if !account_queried {
        (None, None)
    } else {
        match view(account_got) {
            View::Ready(found) => (found.clone(), None),
            View::Fail(found_error) => (None, Some(found_error.clone())),
            View::Wait => (None, None),
        }
    };
    let account_waiting = account_queried && account_got.is_none();
    let account_row = match account_pending.read().clone() {
        Some(query) => account_policy
            .as_ref()
            .map(|policy| attachment_account_row(&query, policy)),
        None => None,
    };
    let account_block = if account_queried && !account_waiting && account_error.is_none() {
        attachment_account_block(account_policy.as_ref())
    } else {
        None
    };
    let opportunity_pending_now = opportunity_pending.read().clone();
    let opportunity_queried = opportunity_pending_now.is_some();
    let opportunity_key_now = source_fingerprint(&[
        stamp_now.clone(),
        opportunity_pending_now
            .as_ref()
            .map(attachment_opportunity_key)
            .unwrap_or_default(),
    ]);
    let opportunity_got_raw = opportunity.read();
    let opportunity_got =
        tenant_record_current((*opportunity_got_raw).as_ref(), &opportunity_key_now);
    let (opportunity_policy, opportunity_error) = if !opportunity_queried {
        (None, None)
    } else {
        match view(opportunity_got) {
            View::Ready(found) => (found.clone(), None),
            View::Fail(found_error) => (None, Some(found_error.clone())),
            View::Wait => (None, None),
        }
    };
    let opportunity_waiting = opportunity_queried && opportunity_got.is_none();
    let opportunity_row = match opportunity_pending.read().clone() {
        Some(query) => opportunity_policy
            .as_ref()
            .map(|policy| attachment_opportunity_row(&query, policy)),
        None => None,
    };
    let user_now = user_id.clone();
    let opportunity_block =
        if opportunity_queried && !opportunity_waiting && opportunity_error.is_none() {
            attachment_opportunity_block(opportunity_policy.as_ref(), &user_now)
        } else {
            None
        };
    let branch_now = branch.read().clone();
    let department_now = department.read().clone();
    let account_target_now = account_target.read().clone();
    let opportunity_target_now = opportunity_target.read().clone();
    let account_validation_now = account_validation.read().clone();
    let opportunity_validation_now = opportunity_validation.read().clone();
    let company_account = company_id.clone();
    let company_opportunity = company_id.clone();
    let user_account = user_id.clone();
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("CRM file access", &holding_slug)}
            section { class: "crm-card", aria_label: "CRM attachment file access",
                h2 { class: "crm-h2", "File access" }
                p { class: "crm-muted",
                    "Check whether files can be attached to a CRM account or opportunity in your current Sales scope. Checking changes nothing."
                }
                label { class: "crm-form-label", r#for: "crm-attach-branch",
                    "Branch filter"
                    input {
                        id: "crm-attach-branch",
                        class: "crm-input",
                        value: "{branch_now}",
                        disabled: account_waiting || opportunity_waiting,
                        oninput: move |event| branch.set(event.value()),
                    }
                }
                label { class: "crm-form-label", r#for: "crm-attach-department",
                    "Department filter"
                    input {
                        id: "crm-attach-department",
                        class: "crm-input",
                        value: "{department_now}",
                        disabled: account_waiting || opportunity_waiting,
                        oninput: move |event| department.set(event.value()),
                    }
                }
                label { class: "crm-form-label", r#for: "crm-attach-account",
                    "CRM account"
                    input {
                        id: "crm-attach-account",
                        class: "crm-input",
                        value: "{account_target_now}",
                        disabled: account_waiting,
                        oninput: move |event| account_target.set(event.value()),
                    }
                }
                if let Some(message) = &account_validation_now {
                    p { class: "crm-error", role: "alert", "{message}" }
                }
                if let Some(found_error) = &account_error {
                    {fail_block(found_error, account_retry)}
                }
                button {
                    class: "crm-btn",
                    type: "button",
                    disabled: account_waiting,
                    onclick: move |_| {
                        match build_attachment_account_query(
                            &company_account,
                            &user_account,
                            &account_target.read(),
                            &branch.read(),
                            &department.read(),
                        ) {
                            Ok(query) => {
                                account_validation.set(None);
                                account_pending.set(Some(query));
                                let mut r = account;
                                r.restart();
                            }
                            Err(message) => account_validation.set(Some(message)),
                        }
                    },
                    if account_waiting { "Loading…" } else { "Check account" }
                }
                if !account_queried {
                    p { class: "crm-muted",
                        "Enter a CRM account, then check its file access."
                    }
                }
                if account_waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(message) = &account_block {
                    p { class: "crm-error", role: "alert", "{message}" }
                }
                if let Some(row) = &account_row {
                    div { class: "crm-rows",
                        div {
                            key: "attach-account-{row.id}",
                            class: "crm-row",
                            span {
                                span { class: "crm-row-title", "{row.title}" }
                                span { class: "crm-row-sub", "{row.sub}" }
                            }
                            span { class: "crm-row-amount", "{row.amount}" }
                        }
                    }
                }
                label { class: "crm-form-label", r#for: "crm-attach-opportunity",
                    "Opportunity"
                    input {
                        id: "crm-attach-opportunity",
                        class: "crm-input",
                        value: "{opportunity_target_now}",
                        disabled: opportunity_waiting,
                        oninput: move |event| opportunity_target.set(event.value()),
                    }
                }
                if let Some(message) = &opportunity_validation_now {
                    p { class: "crm-error", role: "alert", "{message}" }
                }
                if let Some(found_error) = &opportunity_error {
                    {fail_block(found_error, opportunity_retry)}
                }
                button {
                    class: "crm-btn",
                    type: "button",
                    disabled: opportunity_waiting,
                    onclick: move |_| {
                        match build_attachment_opportunity_query(
                            &company_opportunity,
                            &opportunity_target.read(),
                            &branch.read(),
                            &department.read(),
                        ) {
                            Ok(query) => {
                                opportunity_validation.set(None);
                                opportunity_pending.set(Some(query));
                                let mut r = opportunity;
                                r.restart();
                            }
                            Err(message) => opportunity_validation.set(Some(message)),
                        }
                    },
                    if opportunity_waiting { "Loading…" } else { "Check opportunity" }
                }
                if !opportunity_queried {
                    p { class: "crm-muted",
                        "Enter an opportunity, then check its file access."
                    }
                }
                if opportunity_waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(message) = &opportunity_block {
                    p { class: "crm-error", role: "alert", "{message}" }
                }
                if let Some(row) = &opportunity_row {
                    div { class: "crm-rows",
                        div {
                            key: "attach-opportunity-{row.id}",
                            class: "crm-row",
                            span {
                                span { class: "crm-row-title", "{row.title}" }
                                span { class: "crm-row-sub", "{row.sub}" }
                            }
                            span { class: "crm-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn LeadRecord(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = lead_scope_key(&port, &holding_slug);
    rsx! { for identity in [scope] { ScopedLeadRecord { key: "{identity}:{id}", port: HomePort(port.clone()), holding_slug: holding_slug.clone(), id: id.clone() } } }
}

#[component]
fn ScopedLeadRecord(port: HomePort, holding_slug: String, id: String) -> Element {
    let port = port.0;
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
        id.clone(),
    ]);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_lead(&want).await)
        }
    });
    let got_raw = record.read();
    let got = tenant_record_current((*got_raw).as_ref(), &stamp_now);
    let lead_shown = lead_record_ready(got);
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Lead", &holding_slug)}
            section { class: "crm-card", aria_label: "Lead record",
                match view(got) {
                    View::Wait => rsx! { p { class: "crm-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(lead)) => lead_detail(lead),
                    View::Ready(None) => not_found("Lead not found"),
                }
            }
            if lead_shown {
                LeadOpportunity {
                    key: "opp-{stamp_now}-{id}",
                    port: OppPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    lead_id: id.clone(),
                }
            }
            if lead_shown {
                LeadGuestLink {
                    key: "guest-{stamp_now}-{id}",
                    port: ActPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    lead_id: id.clone(),
                }
            }
            if lead_shown {
                LeadCaseHistory {
                    key: "case-{stamp_now}-{id}",
                    port: HistPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    lead_id: id.clone(),
                }
            }
            if lead_shown {
                LeadActivities {
                    key: "lead-activities-{stamp_now}-{id}",
                    port: ActivitiesPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    lead_id: id.clone(),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ActivityList(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    lead_id: String,
) -> Element {
    let stamp_now = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
        lead_id.clone(),
    ]);
    let mut picked = use_signal(|| None::<String>);
    let mut live_lead = use_signal(|| lead_id.clone());
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
        if picked.read().is_some() {
            picked.set(None);
        }
    }
    if *live_lead.read() != lead_id {
        live_lead.set(lead_id.clone());
        if picked.read().is_some() {
            picked.set(None);
        }
    }
    let first = port.clone();
    let want_lead = lead_id.clone();
    let list = use_resource(move || {
        let p = first.clone();
        let want_lead = want_lead.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.list_activities(&want_lead).await)
        }
    });
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let want = picked.read().clone();
            let key = source_fingerprint(&[stamp, want.clone().unwrap_or_default()]);
            let result = match want {
                Some(id) => p.get_activity(&id).await,
                None => Ok(None),
            };
            (key, result)
        }
    });
    let third = port.clone();
    let context_lead = lead_id.clone();
    let context = use_resource(move || {
        let p = third.clone();
        let context_lead = context_lead.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_activity_context(&context_lead).await)
        }
    });
    let mut act_type = use_signal(|| "call".to_owned());
    let mut act_subject = use_signal(String::new);
    let mut act_details = use_signal(String::new);
    let mut act_owner = use_signal(String::new);
    let mut act_due = use_signal(String::new);
    let mut act_intent = use_signal(|| None::<ActivityCreate>);
    let mut act_intent_for = use_signal(|| None::<String>);
    let mut act_validation = use_signal(|| None::<String>);
    let fourth = port.clone();
    let submit = use_resource(move || {
        let p = fourth.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let held_create = act_intent.read().clone();
            let result = match held_create {
                Some(create) => p.create_activity(&create).await.map(Some),
                None => Ok(None),
            };
            (stamp, result)
        }
    });
    let mut source_at = use_signal(|| None::<String>);
    let purchase_first = port.clone();
    let purchase_lead = lead_id.clone();
    let purchase_res = use_resource(move || {
        let p = purchase_first.clone();
        let purchase_lead = purchase_lead.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (stamp, p.get_activity_purchase(&purchase_lead).await)
        }
    });
    let got_raw = list.read();
    let got = tenant_record_current((*got_raw).as_ref(), &stamp_now);
    let (rows, list_error) = match view(got) {
        View::Ready(page) => (activity_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = got.is_none();
    let want = picked.read().clone();
    let got_record_raw = record.read();
    let record_now = activity_record_current((*got_record_raw).as_ref(), want.as_deref(), &stamp_now);
    let got_context_raw = context.read();
    let got_context = tenant_record_current((*got_context_raw).as_ref(), &stamp_now);
    let (act_context, act_error, act_missing) = match got_context {
        None => (None, None, false),
        Some(Ok(Some(found))) => (Some(found.clone()), None, false),
        Some(Ok(None)) => (None, None, true),
        Some(Err(error)) => (None, Some(error.clone()), false),
    };
    let got_submit_raw = submit.read();
    let got_submit = tenant_record_current((*got_submit_raw).as_ref(), &stamp_now);
    let act_intent_for_now = act_intent_for.read().clone();
    let act_bound = act_intent_for_now.as_deref() == Some(stamp_now.as_str());
    let (act_receipt, act_submit_error) = match (got_submit, act_intent.read().clone()) {
        (Some(Ok(Some(done))), Some(create))
            if act_bound && activity_create_receipt_matches(&done, &create) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) if act_bound => (
            None,
            Some(CrmError::Unavailable(
                "The recorded response did not match this activity. Retry this creation or reload the activities."
                    .to_owned(),
            )),
        ),
        (Some(Err(error)), Some(_)) if act_bound => (None, Some(error.clone())),
        _ => (None, None),
    };
    let got_purchase_raw = purchase_res.read();
    let got_purchase = tenant_record_current((*got_purchase_raw).as_ref(), &stamp_now);
    let purchase_ctx: Option<PurchaseContext> = match got_purchase {
        Some(Ok(Some(found))) => Some(found.clone()),
        Some(Ok(None)) => None,
        Some(Err(_)) => Some(denied_purchase_context()),
        None => None,
    };
    let purchase_note = activity_purchase_block(purchase_ctx.as_ref(), "create");
    let act_allowed = purchase_note.is_none();
    let captured_source = source_at.read().clone();
    let stale = act_context
        .as_ref()
        .is_some_and(|found| draft_stale(captured_source.as_deref(), &activity_source(found)));
    use_effect(move || {
        let got_raw = context.read();
        let stamp = live_stamp.read().clone();
        let got = tenant_record_current((*got_raw).as_ref(), &stamp);
        if let Some(Ok(Some(found))) = got {
            let fingerprint = activity_source(found);
            let mut held = source_at;
            if held.read().is_none() {
                held.set(Some(fingerprint));
            }
        }
    });
    let reload_activities = Callback::new(move |_: ()| {
        source_at.set(None);
        let mut c = context;
        c.restart();
        let mut p = purchase_res;
        p.restart();
    });
    let act_submitting =
        act_bound && matches!(*submit.state().read(), UseResourceState::Pending);
    let act_held_uncertain = matches!(&act_submit_error, Some(CrmError::Unavailable(_)));
    let act_locked = act_submitting || act_held_uncertain || stale || purchase_note.is_some();
    let act_type_now = act_type.read().clone();
    let act_subject_now = act_subject.read().clone();
    let act_details_now = act_details.read().clone();
    let act_owner_now = act_owner.read().clone();
    let act_due_now = act_due.read().clone();
    let act_validation_now = act_validation.read().clone();
    let retry_context = Callback::new(move |_: ()| {
        let mut r = context;
        r.restart();
    });
    let act_definitive = definitive_error(act_submit_error.as_ref());
    let act_restore = restore_intent(act_submit_error.as_ref());
    let act_scope = format!("crm-activity-create:{lead_id}");
    let act_reload_scope = act_scope.clone();
    let retry_submit = Callback::new(move |_: ()| {
        act_validation.set(None);
        if act_definitive {
            act_intent.set(None);
            act_intent_for.set(None);
            forget_intent(&act_scope);
        }
        let mut s = submit;
        s.restart();
        let mut c = context;
        c.restart();
        let mut l = list;
        l.restart();
    });
    let act_context_for_submit = act_context.clone();
    let act_lead_scope = lead_id.clone();
    let act_stamp_for_submit = stamp_now.clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Activities", &holding_slug)}
            section { class: "crm-card", aria_label: "Activities",
                h2 { class: "crm-h2", "Activities" }
                if waiting {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "crm-empty",
                        p { class: "crm-empty-title", "No activities yet" }
                        p { class: "crm-muted", "New activities will appear here as soon as they arrive." }
                    }
                }
                div { class: "crm-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "crm-row crm-row-active" } else { "crm-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "crm-row-title", "{row.title}" }
                                span { class: "crm-row-sub", "{row.sub}" }
                            }
                            span { class: "crm-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            section { class: "crm-card", aria_label: "New activity",
                h2 { class: "crm-h2", "New activity" }
                if got_context.is_none() {
                    p { class: "crm-muted", "Loading…" }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_context)}
                }
                if act_missing {
                    {not_found("Lead not found")}
                }
                if let Some(ctx) = &act_context {
                    if !ctx.can_create {
                        p { class: "crm-muted", role: "status",
                            "Creating activities is not available for your role or this lead's current state."
                        }
                    } else if ctx.recipients.is_empty() {
                        p { class: "crm-muted", role: "status",
                            "No eligible sales owner is available for a new activity."
                        }
                    } else if let Some(done) = &act_receipt {
                        div { class: "crm-done", role: "status",
                            p { class: "crm-empty-title", "Activity created" }
                            p { class: "crm-muted",
                                "Status: {done.status} (activity version {done.version})."
                            }
                            button {
                                class: "crm-btn crm-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    act_intent.set(None);
                                    act_intent_for.set(None);
                                    forget_intent(&act_reload_scope);
                                    act_subject.set(String::new());
                                    act_details.set(String::new());
                                    act_owner.set(String::new());
                                    act_due.set(String::new());
                                    let mut s = submit;
                                    s.restart();
                                    let mut c = context;
                                    c.restart();
                                    let mut l = list;
                                    l.restart();
                                },
                                "Reload activities"
                            }
                        }
                    } else {
                        if stale {
                            p { class: "crm-error", role: "alert", "{SOURCE_CHANGED_TEXT}" }
                            div { class: "crm-actions",
                                button {
                                    class: "crm-btn crm-btn-ghost",
                                    type: "button",
                                    onclick: move |_| reload_activities.call(()),
                                    "Reload activities"
                                }
                            }
                        }
                        if let Some(note) = &purchase_note {
                            p { class: "crm-muted", role: "status", "{note}" }
                        }
                        label { class: "crm-form-label", r#for: "crm-act-type",
                            "Activity type"
                            select {
                                id: "crm-act-type",
                                class: "crm-input",
                                value: "{act_type_now}",
                                disabled: act_locked,
                                onchange: move |event| act_type.set(event.value()),
                                for kind in ACTIVITY_TYPES {
                                    option { key: "{kind}", value: "{kind}", "{activity_type_label(kind)}" }
                                }
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-act-subject",
                            "Subject"
                            input {
                                id: "crm-act-subject",
                                class: "crm-input",
                                value: "{act_subject_now}",
                                disabled: act_locked,
                                oninput: move |event| act_subject.set(event.value()),
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-act-details",
                            "Details"
                            textarea {
                                id: "crm-act-details",
                                class: "crm-input crm-area",
                                value: "{act_details_now}",
                                disabled: act_locked,
                                oninput: move |event| act_details.set(event.value()),
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-act-owner",
                            "Owner"
                            select {
                                id: "crm-act-owner",
                                class: "crm-input",
                                value: "{act_owner_now}",
                                disabled: act_locked,
                                onchange: move |event| act_owner.set(event.value()),
                                option { value: "", "Choose an owner" }
                                for person in ctx.recipients.clone() {
                                    option { key: "{person.id}", value: "{person.id}",
                                        if person.name.is_empty() { "{person.id}" } else { "{person.name}" }
                                    }
                                }
                            }
                        }
                        label { class: "crm-form-label", r#for: "crm-act-due",
                            "Due date"
                            input {
                                id: "crm-act-due",
                                class: "crm-input",
                                type: "date",
                                value: "{act_due_now}",
                                disabled: act_locked,
                                oninput: move |event| act_due.set(event.value()),
                            }
                        }
                        if let Some(message) = &act_validation_now {
                            p { class: "crm-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &act_submit_error {
                            {fail_block(error, retry_submit)}
                        }
                        button {
                            class: "crm-btn",
                            type: "button",
                            disabled: act_locked,
                            onclick: move |_| {
                                let Some(found) = act_context_for_submit.clone() else {
                                    return;
                                };
                                if let Some(message) = draft_block(stale, act_allowed) {
                                    act_validation.set(Some(message));
                                    return;
                                }
                                if act_held_uncertain {
                                    let Some(prev) = act_intent.read().clone() else {
                                        return;
                                    };
                                    let same = act_type.read().as_str()
                                        == prev.activity_type.as_str()
                                        && act_subject.read().trim()
                                            == prev.subject.as_str()
                                        && act_details.read().trim()
                                            == prev.details.as_str()
                                        && act_owner.read().as_str()
                                            == prev.owner_id.as_str()
                                        && act_due.read().as_str() == prev.due_date.as_str();
                                    if same {
                                        act_validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    } else {
                                        act_validation.set(Some(
                                            "This activity is already being created. Retry the recorded creation or reload the activities."
                                                .to_owned(),
                                        ));
                                    }
                                    return;
                                }
                                match build_activity_create(
                                    &found,
                                    &act_type.read(),
                                    &act_subject.read(),
                                    &act_details.read(),
                                    &act_owner.read(),
                                    &act_due.read(),
                                ) {
                                    Ok(mut create) => {
                                        act_validation.set(None);
                                        if let Some(prev) = act_intent.read().clone() {
                                            let mut held = create.clone();
                                            held.intent = prev.intent.clone();
                                            if held == prev && act_restore {
                                                create.intent = prev.intent;
                                            }
                                        }
                                        let mut plain = create.clone();
                                        plain.intent = String::new();
                                        let fingerprint = activity_key(&plain);
                                        let scope =
                                            format!("crm-activity-create:{act_lead_scope}");
                                        if act_restore {
                                            if let Some(saved) =
                                                stored_intent(&scope, &fingerprint)
                                            {
                                                create.intent = saved;
                                            }
                                        }
                                        remember_intent(
                                            &scope,
                                            &fingerprint,
                                            &create.intent,
                                        );
                                        act_intent.set(Some(create));
                                        act_intent_for.set(Some(act_stamp_for_submit.clone()));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => act_validation.set(Some(message)),
                                }
                            },
                            if act_submitting { "Creating…" } else { "Create activity" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "crm-card", aria_label: "Activity record",
                    h2 { class: "crm-h2", "Activity {id}" }
                    match view(record_now) {
                        View::Wait => rsx! { p { class: "crm-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(activity)) => activity_detail(activity),
                        View::Ready(None) => not_found("Activity not found"),
                    }
                    if matches!(record_now, Some(Ok(Some(_)))) {
                        LeadActivityChange {
                            key: "act-change-{id}",
                            port: ActPort(port.clone()),
                            holding_slug: holding_slug.clone(),
                            activity_id: id.clone(),
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ActivityRecord(
    port: Arc<dyn CrmPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let tenant_stamp = source_fingerprint(&[
        tenant_key(&holding_slug, port.company_id().as_deref(), None, None, None),
        port.user_id().unwrap_or_default(),
        port.scope_ids().join("\u{1f}"),
    ]);
    let mut live_stamp = use_signal(|| tenant_stamp.clone());
    if *live_stamp.read() != tenant_stamp {
        live_stamp.set(tenant_stamp.clone());
    }
    let mut live_id = use_signal(|| id.clone());
    if *live_id.read() != id {
        live_id.set(id.clone());
    }
    let first = port.clone();
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let want = live_id.read().clone();
            let key = source_fingerprint(&[stamp, want.clone()]);
            (key, p.get_activity(&want).await)
        }
    });
    let got_raw = record.read();
    let got = activity_record_current((*got_raw).as_ref(), Some(id.as_str()), &tenant_stamp);
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "crm-root",
            style { "{CSS}" }
            {head("Activity", &holding_slug)}
            section { class: "crm-card", aria_label: "Activity record",
                match view(got) {
                    View::Wait => rsx! { p { class: "crm-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(activity)) => activity_detail(activity),
                    View::Ready(None) => not_found("Activity not found"),
                }
            }
            if matches!(got, Some(Ok(Some(_)))) {
                LeadActivityChange {
                    key: "act-change-{id}",
                    port: ActPort(port.clone()),
                    holding_slug: holding_slug.clone(),
                    activity_id: id.clone(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CANCEL_BLOCKED, CLOSE_STATUS_BLOCKED, COMPLETE_BLOCKED, IDENTITY_CREATE_ROLE_BLOCKED,
        IDENTITY_CREATE_UNKNOWN_BLOCKED, IDENTITY_GUEST_ROLE_BLOCKED,
        IDENTITY_GUEST_UNKNOWN_BLOCKED, IDENTITY_REVIEW_ROLE_BLOCKED,
        IDENTITY_REVIEW_UNKNOWN_BLOCKED, IDENTITY_VERSIONS_BLOCKED, OWNER_BLOCKED, OWNER_UNKNOWN,
        QUALIFY_CUSTOMER_BLOCKED, QUALIFY_LINK_BLOCKED, QUALIFY_STATUS_BLOCKED,
        DISQUALIFY_OWNER_BLOCKED, DISQUALIFY_UNKNOWN_BLOCKED, DISQUALIFY_VERSIONS_BLOCKED,
        HISTORY_CONTACT_BLOCKED, HISTORY_SHARING_BLOCKED,
        QUALIFY_VERSIONS_BLOCKED, REASSIGN_MANAGER_BLOCKED, REASSIGN_RECIPIENTS_BLOCKED,
        REASSIGN_UNKNOWN_BLOCKED, REASSIGN_VERSIONS_BLOCKED, REOPEN_MANAGER_BLOCKED,
        REOPEN_UNKNOWN_BLOCKED, REOPEN_VERSIONS_BLOCKED, StageAction,
        LEAD_GUEST_CANDIDATES_BLOCKED, LEAD_GUEST_CONTACT_BLOCKED, LEAD_GUEST_MANAGER_BLOCKED,
        LEAD_GUEST_UNKNOWN_BLOCKED, build_lead_guest_link, guest_candidate_label,
        lead_guest_link_block,
        REASSIGN_BLOCKED, REASSIGN_NO_RECIPIENT, activity_reassign_action,
        build_activity_reassign,
        STAGE_FILTERS, activity_change_actions, append_leads, build_close_change,
        build_disqualify, build_identity_account, build_identity_contact, build_identity_guest_link,
        guest_history_block, guest_history_state, guest_stay_rows, stay_row,
        build_identity_guest_sharing, build_identity_link_finance, build_lead_filter,
        build_pms_win_change,
        build_qualify, build_reassign, build_reopen, build_report_filters, change_context_state,
        close_block,
        disqualify_block, identity_create_block, identity_guest_block, identity_review_block,
        qualify_block, reassign_block, reopen_block, report_access_text, report_block,
        report_break_row, report_count_text,
        case_event_date, case_event_label, case_event_row, case_event_rows, report_outcome_row,
        work_kind_label, work_queue_label, work_row, work_rows, activity_work_counts,
        build_work_queue_filter, work_can_review, work_entries_for_queue, work_review_block,
        build_calendar_query, build_lead_create_linked, capture_accounts, capture_contacts,
        capture_link_source, branch_label, pick_announce, pick_class, pick_descendant,
        pick_index, pick_step, pick_value,
        calendar_mode_label, calendar_row, calendar_rows, CALENDAR_LIMIT,
        attachment_account_block, attachment_account_row, attachment_opportunity_block,
        attachment_opportunity_row, build_attachment_account_query,
        build_attachment_opportunity_query, build_open_opportunities_query,
        OPPORTUNITY_STAGES, forecast_line, forecast_totals, opportunity_stage_leads,
        build_opportunity_counts_query, open_opportunity_row,
        open_opportunity_rows, opportunity_count_row, opportunity_count_rows, opportunity_source,
        report_rows, marketing_report_rows, marketing_report_filters_from_search,
        marketing_touch_row, marketing_touch_rows,
        marketing_candidate_href, marketing_report_candidate_href,
        marketing_touch_candidate_ids, marketing_touch_lead_ids,
        marketing_touch_title, marketing_unattributed_ids, marketing_unattributed_text,
        MarketingReportView, MarketingTouch,
        reviewed_customers, stage_actions, stage_filter_label, unlinked_accounts,
        build_quote_link_change, linkable_quotes, quote_label,
        attachment_home_block, build_home_tab, calendar_home_block, definitive_error,
        forget_intent, held_locked, home_overview_error, home_tab_label,
        intent_bound, lead_record_ready, activity_record_current, pick_for_stamp,
        tenant_key, tenant_record_current,
        capture_purchase_block, lead_purchase_block, opportunity_purchase_block,
        activity_purchase_block, identity_purchase_block, guest_sharing_purchase_block,
        guest_link_purchase_block, PURCHASE_BLOCKED_TEXT, SOURCE_CHANGED_TEXT,
        draft_block, draft_dirty, draft_stale, source_fingerprint,
        crm_redirect_view, crm_redirect_href, crm_redirect_label, CRM_PIPELINE_VIEW,
        CRM_REPORTS_VIEW, REPORT_DRILLDOWN_LIMIT, report_drilldown_ids, break_drilldown_ids,
        report_row,
        opp_matches_held, opp_receipt_matches_held, qualify_receipt_matches_held,
        remember_intent, restore_intent,
        stored_intent,
    };
    use crate::port::{
        Activity, ActivityChangeContext, ActivityReassignContext, ActivityRecipient, CalendarLeadFact,
        CaptureBranch, CaptureCampaign, CaptureContext,
        CaseEvent, CrmError,
        GuestHistory, GuestStay,
        Identities,
        IdentityAccount,
        IdentityContact, IdentityGuestLink, Lead, LeadGuestCandidate, LeadGuestContext, LeadPage,
        LinkedQuote, LinkedSales, LeadQualify, LeadQualifyReceipt, Opportunity,
        OpportunityChange, OpportunityReceipt, qualify_key,
        QualifyCustomer,
        ReportAccess, ReportBreak, ReportDefinition, ReportFilters, ReportMetric, ReportOption,
        ReportOutcome,
        AttachmentAccountPolicy, AttachmentAccountQuery, AttachmentOpportunityPolicy,
        AttachmentOpportunityQuery, OpenOpportunity, OpportunityCount, ReportValue,
        ReportView, WorkEntry, LEAD_SEARCH_LIMIT,
        PurchaseContext, PurchaseControls, ReferencePurchases,
        valid_lead_stage_filter,
    };

    fn ctx(
        can_complete: Option<bool>,
        can_manage: Option<bool>,
        can_change: Option<bool>,
    ) -> ActivityChangeContext {
        ActivityChangeContext {
            activity_id: "act-1".to_owned(),
            version: Some(2),
            status: "open".to_owned(),
            can_complete,
            can_change,
            can_manage,
        }
    }

    fn find<'a>(actions: &'a [StageAction], action: &str) -> &'a StageAction {
        actions
            .iter()
            .find(|item| item.action == action)
            .expect("action")
    }

    #[test]
    fn lead_record_ready_only_for_a_loaded_lead() {
        assert!(!lead_record_ready(None));
        assert!(!lead_record_ready(
            Some(Err(CrmError::Denied("no".to_owned()))).as_ref()
        ));
        assert!(!lead_record_ready(
            Some(Err(CrmError::Unauthorized)).as_ref()
        ));
        assert!(!lead_record_ready(Some(Ok(None)).as_ref()));
        assert!(lead_record_ready(
            Some(Ok(Some(sample_lead("lead-1")))).as_ref()
        ));
    }

    #[test]
    fn stale_activity_response_cannot_override_current_selection() {
        let key = |stamp: &str, id: &str| source_fingerprint(&[stamp.to_owned(), id.to_owned()]);
        let stale = (key("org-a", "act-1"), Ok(Some(sample_activity("act-1"))));
        assert!(activity_record_current(Some(&stale), Some("act-2"), "org-b").is_none());
        let stale_error = (
            key("org-a", "act-1"),
            Err(CrmError::Denied("old".to_owned())),
        );
        assert!(activity_record_current(Some(&stale_error), Some("act-2"), "org-b").is_none());
        let stale_missing = (key("org-a", "act-1"), Ok(None));
        assert!(activity_record_current(Some(&stale_missing), Some("act-2"), "org-b").is_none());
        let previous_org = (key("org-a", "act-2"), Ok(Some(sample_activity("act-2"))));
        assert!(activity_record_current(Some(&previous_org), Some("act-2"), "org-b").is_none());
        let previous_org_error = (
            key("org-a", "act-2"),
            Err(CrmError::Denied("old".to_owned())),
        );
        assert!(activity_record_current(Some(&previous_org_error), Some("act-2"), "org-b").is_none());
        let current = (key("org-b", "act-2"), Ok(Some(sample_activity("act-2"))));
        let shown =
            activity_record_current(Some(&current), Some("act-2"), "org-b").expect("current");
        assert!(matches!(shown, Ok(Some(activity)) if activity.id == "act-2"));
        assert!(activity_record_current(None, Some("act-2"), "org-b").is_none());
        let mismatched_payload = (key("org-b", "act-2"), Ok(Some(sample_activity("act-1"))));
        assert!(activity_record_current(Some(&mismatched_payload), Some("act-2"), "org-b").is_none());
        let idle_payload = (key("org-b", ""), Ok(Some(sample_activity("act-1"))));
        assert!(activity_record_current(Some(&idle_payload), None, "org-b").is_none());
        let idle = (key("org-b", ""), Ok(None));
        assert!(matches!(
            activity_record_current(Some(&idle), None, "org-b"),
            Some(Ok(None))
        ));
        assert!(activity_record_current(Some(&idle), None, "org-a").is_none());
    }

    #[test]
    fn tenant_key_isolates_department_on_exact_match_only() {
        let first = tenant_key(
            "acme",
            Some("company-1"),
            Some("assignment-1"),
            Some("branch-1"),
            Some("dept-1"),
        );
        let other_department = tenant_key(
            "acme",
            Some("company-1"),
            Some("assignment-1"),
            Some("branch-1"),
            Some("dept-2"),
        );
        assert_ne!(first, other_department);
        assert_eq!(
            first,
            tenant_key(
                " acme ",
                Some(" company-1 "),
                Some("assignment-1"),
                Some("branch-1"),
                Some("dept-1"),
            )
        );
        let prior = (first.clone(), "prior");
        assert_eq!(
            tenant_record_current(Some(&prior), &first),
            Some(&"prior")
        );
        assert!(tenant_record_current(Some(&prior), &other_department).is_none());
        let other_branch = tenant_key(
            "acme",
            Some("company-1"),
            Some("assignment-1"),
            Some("branch-2"),
            Some("dept-1"),
        );
        assert!(tenant_record_current(Some(&prior), &other_branch).is_none());
        let no_department = tenant_key(
            "acme",
            Some("company-1"),
            Some("assignment-1"),
            Some("branch-1"),
            None,
        );
        assert_ne!(first, no_department);
        assert!(tenant_record_current(Some(&prior), &no_department).is_none());
        assert!(tenant_record_current(None::<&(String, &str)>, &first).is_none());
    }

    #[test]
    fn lead_record_key_rejects_prior_selection_and_tenant() {
        let shown: (String, Result<Option<Lead>, CrmError>) = (
            "company-1:lead-1".to_owned(),
            Ok(Some(sample_lead("lead-1"))),
        );
        assert!(tenant_record_current(Some(&shown), "company-1:lead-2").is_none());
        assert!(tenant_record_current(Some(&shown), "company-2:lead-1").is_none());
        let current = tenant_record_current(Some(&shown), "company-1:lead-1").expect("current");
        assert!(matches!(current, Ok(Some(lead)) if lead.id == "lead-1"));
    }

    #[test]
    fn tenant_guarded_fetch_rejects_prior_actor_data_error_and_missing() {
        let prior_stamp = source_fingerprint(&[
            tenant_key("acme", Some("company-1"), None, None, None),
            "user-1".to_owned(),
            "scope-1".to_owned(),
            "lead-1".to_owned(),
        ]);
        let current_stamp = source_fingerprint(&[
            tenant_key("acme", Some("company-2"), None, None, None),
            "user-2".to_owned(),
            "scope-2".to_owned(),
            "lead-1".to_owned(),
        ]);
        let prior_data: (String, Result<Option<Lead>, CrmError>) =
            (prior_stamp.clone(), Ok(Some(sample_lead("lead-1"))));
        assert!(tenant_record_current(Some(&prior_data), &current_stamp).is_none());
        let prior_error: (String, Result<Option<Lead>, CrmError>) =
            (prior_stamp.clone(), Err(CrmError::Unauthorized));
        assert!(tenant_record_current(Some(&prior_error), &current_stamp).is_none());
        let prior_missing: (String, Result<Option<Lead>, CrmError>) =
            (prior_stamp.clone(), Ok(None));
        assert!(tenant_record_current(Some(&prior_missing), &current_stamp).is_none());
        let refreshed: (String, Result<Option<Lead>, CrmError>) =
            (current_stamp.clone(), Ok(Some(sample_lead("lead-1"))));
        assert!(matches!(
            tenant_record_current(Some(&refreshed), &current_stamp),
            Some(Ok(Some(lead))) if lead.id == "lead-1"
        ));
        let current_error: (String, Result<Option<Lead>, CrmError>) =
            (current_stamp.clone(), Err(CrmError::Unauthorized));
        assert!(matches!(
            tenant_record_current(Some(&current_error), &current_stamp),
            Some(Err(CrmError::Unauthorized))
        ));
        let first_filters = crate::port::ReportFilters {
            from: Some("2026-01-01".to_owned()),
            ..Default::default()
        };
        let other_filters = crate::port::ReportFilters {
            from: Some("2026-02-01".to_owned()),
            ..Default::default()
        };
        assert_ne!(
            super::report_filters_key(&first_filters),
            super::report_filters_key(&other_filters)
        );
        assert_eq!(
            super::report_filters_key(&first_filters),
            super::report_filters_key(&first_filters.clone())
        );
    }

    #[test]
    fn home_tab_builder_accepts_known_tabs_only() {
        assert_eq!(build_home_tab(" overview ").unwrap(), "overview");
        assert_eq!(build_home_tab(" leads ").unwrap(), "leads");
        assert_eq!(build_home_tab("work").unwrap(), "work");
        assert_eq!(build_home_tab("activity-work").unwrap(), "activity-work");
        assert_eq!(build_home_tab(" identities ").unwrap(), "identities");
        assert_eq!(build_home_tab("reports").unwrap(), "reports");
        assert_eq!(build_home_tab("marketing").unwrap(), "marketing");
        assert_eq!(build_home_tab("projection").unwrap(), "projection");
        assert_eq!(build_home_tab(" calendar ").unwrap(), "calendar");
        assert_eq!(build_home_tab("attachments").unwrap(), "attachments");
        assert!(build_home_tab("").is_err());
        assert!(build_home_tab("inbox").is_err());
        assert!(build_home_tab("WORK").is_err());
        assert!(build_home_tab("LEADS").is_err());
        assert!(build_home_tab("lead").is_err());
        assert!(build_home_tab("activity_work").is_err());
        assert!(build_home_tab("attachment").is_err());
    }

    #[test]
    fn home_tab_labels_cover_tabs_and_unknowns() {
        assert_eq!(home_tab_label("overview"), "Overview");
        assert_eq!(home_tab_label("leads"), "Leads");
        assert_eq!(home_tab_label("work"), "Work");
        assert_eq!(home_tab_label("activity-work"), "Activity work");
        assert_eq!(home_tab_label("identities"), "Identities");
        assert_eq!(home_tab_label("reports"), "Reports");
        assert_eq!(home_tab_label("marketing"), "Marketing");
        assert_eq!(home_tab_label("projection"), "Projection");
        assert_eq!(home_tab_label("calendar"), "Calendar");
        assert_eq!(home_tab_label("attachments"), "File access");
        assert_eq!(home_tab_label("other"), "other");
    }

    #[test]
    fn calendar_home_block_denies_missing_company_user_and_scopes() {
        let scopes = vec!["company-1".to_owned()];
        assert_eq!(calendar_home_block("company-1", "user-1", &scopes), None);
        assert!(calendar_home_block(" ", "user-1", &scopes).is_some());
        assert!(calendar_home_block("company-1", " ", &scopes).is_some());
        assert!(calendar_home_block("company-1", "user-1", &[]).is_some());
        assert!(calendar_home_block("company-1", "user-1", &["x\u{1}".to_owned()]).is_some());
    }

    #[test]
    fn attachment_home_block_denies_missing_company_and_user() {
        assert_eq!(attachment_home_block("company-1", "user-1"), None);
        assert!(attachment_home_block(" ", "user-1").is_some());
        assert!(attachment_home_block("company-1", " ").is_some());
    }

    #[test]
    fn creator_only_cannot_cancel() {
        let actions = activity_change_actions(&ctx(Some(false), Some(false), Some(true)));
        let cancel = find(&actions, "cancel");
        assert!(!cancel.ready);
        assert_eq!(cancel.blocked, CANCEL_BLOCKED);
        let complete = find(&actions, "complete");
        assert!(!complete.ready);
        assert_eq!(complete.blocked, COMPLETE_BLOCKED);
    }

    #[test]
    fn owner_can_cancel_and_complete() {
        let actions = activity_change_actions(&ctx(Some(true), Some(false), Some(true)));
        assert!(find(&actions, "cancel").ready);
        assert!(find(&actions, "complete").ready);
    }

    #[test]
    fn manager_can_cancel_but_not_complete() {
        let actions = activity_change_actions(&ctx(Some(false), Some(true), Some(true)));
        assert!(find(&actions, "cancel").ready);
        assert!(!find(&actions, "complete").ready);
    }

    #[test]
    fn unknown_flags_fail_closed() {
        let actions = activity_change_actions(&ctx(None, None, None));
        assert!(!find(&actions, "cancel").ready);
        assert!(!find(&actions, "complete").ready);
        assert!(!find(&actions, "cancel").blocked.is_empty());
    }

    fn rctx(can_manage: Option<bool>) -> ActivityReassignContext {
        ActivityReassignContext {
            activity_id: "act-1".to_owned(),
            version: Some(2),
            status: "open".to_owned(),
            can_manage,
            owner_id: Some("owner-1".to_owned()),
            due_date: Some("2027-01-15".to_owned()),
            recipients: vec![
                ActivityRecipient {
                    id: "owner-1".to_owned(),
                    name: "Owner One".to_owned(),
                },
                ActivityRecipient {
                    id: "owner-2".to_owned(),
                    name: "Owner Two".to_owned(),
                },
            ],
        }
    }

    #[test]
    fn manager_can_reassign_activity() {
        let reassign = activity_reassign_action(&rctx(Some(true)));
        assert!(reassign.ready);
        assert!(reassign.blocked.is_empty());
    }

    #[test]
    fn reassign_denied_without_manager_rights() {
        let denied = activity_reassign_action(&rctx(Some(false)));
        assert!(!denied.ready);
        assert_eq!(denied.blocked, REASSIGN_BLOCKED);
        assert!(!activity_reassign_action(&rctx(None)).ready);
    }

    #[test]
    fn reassign_blocked_without_eligible_recipients() {
        let mut bare = rctx(Some(true));
        bare.recipients.clear();
        let reassign = activity_reassign_action(&bare);
        assert!(!reassign.ready);
        assert_eq!(reassign.blocked, REASSIGN_NO_RECIPIENT);
    }

    #[test]
    fn build_activity_reassign_validates_recipient_date_and_reason() {
        let found = rctx(Some(true));
        let built = build_activity_reassign(&found, " owner-2 ", "2027-02-01", "Reassign for coverage")
            .unwrap();
        assert_eq!(built.owner_id, "owner-2");
        assert_eq!(built.due_date, "2027-02-01");
        assert_eq!(built.expected_version, 2);
        assert!(build_activity_reassign(&found, "owner-9", "2027-02-01", "Reassign for coverage").is_err());
        assert!(build_activity_reassign(&found, "", "2027-02-01", "Reassign for coverage").is_err());
        assert!(build_activity_reassign(&found, "owner-2", "2027-13-01", "Reassign for coverage").is_err());
        assert!(build_activity_reassign(&found, "owner-2", "2027-02-01", "no").is_err());
        assert!(build_activity_reassign(&rctx(Some(false)), "owner-2", "2027-02-01", "Reassign for coverage").is_err());
    }

    #[test]
    fn closed_activity_has_no_actions() {
        let mut closed = ctx(Some(true), Some(true), Some(true));
        closed.status = "completed".to_owned();
        assert!(activity_change_actions(&closed).is_empty());
    }

    fn sample_opp(can_act: Option<bool>, can_manage: Option<bool>, stage: &str) -> Opportunity {
        Opportunity {
            lead_id: "lead-1".to_owned(),
            opportunity_id: Some("opp-1".to_owned()),
            status: "qualified".to_owned(),
            stage: stage.to_owned(),
            lead_version: Some(2),
            opportunity_version: Some(3),
            quote_id: Some("q1".to_owned()),
            quote_version: Some(1),
            sales_id: Some("s1".to_owned()),
            sales_version: Some(1),
            reservation_id: Some("r1".to_owned()),
            property_id: Some("p1".to_owned()),
            expected_minor: Some(100_000),
            currency: "THB".to_owned(),
            close_date: String::new(),
            linked_sales: Vec::new(),
            quotes: Vec::new(),
            can_act,
            can_manage,
            account_customer_id: Some("customer-1".to_owned()),
            customers: vec![QualifyCustomer {
                id: "customer-1".to_owned(),
                name: "Acme Co".to_owned(),
            }],
            company_currency: "THB".to_owned(),
            owner_id: Some("user-1".to_owned()),
            recipients: vec![
                ActivityRecipient {
                    id: "user-1".to_owned(),
                    name: "Somsri".to_owned(),
                },
                ActivityRecipient {
                    id: "user-2".to_owned(),
                    name: "Niran".to_owned(),
                },
            ],
        }
    }

    fn open_opp(can_act: Option<bool>) -> Opportunity {
        let mut found = sample_opp(can_act, None, "");
        found.opportunity_id = None;
        found.status = "open".to_owned();
        found.lead_version = Some(2);
        found
    }

    #[test]
    fn qualify_offers_only_the_reviewed_customer() {
        let mut found = open_opp(Some(true));
        found.customers.push(QualifyCustomer {
            id: "customer-2".to_owned(),
            name: "Other Co".to_owned(),
        });
        let reviewed = reviewed_customers(&found);
        assert_eq!(reviewed.len(), 1);
        assert_eq!(reviewed[0].id, "customer-1");
        assert!(qualify_block(&found).is_none());
        let built = build_qualify(&found, "customer-1", "12500.00", "2026-12-31", "Reviewed")
            .expect("qualify");
        assert_eq!(built.expected_version, 2);
        assert_eq!(built.customer_id, "customer-1");
        assert!(build_qualify(&found, "customer-2", "12500.00", "2026-12-31", "Reviewed").is_err());
    }

    #[test]
    fn qualify_fails_closed_without_confirmed_owner() {
        assert_eq!(qualify_block(&open_opp(None)).as_deref(), Some(OWNER_UNKNOWN));
        assert_eq!(
            qualify_block(&open_opp(Some(false))).as_deref(),
            Some(OWNER_BLOCKED)
        );
        assert!(build_qualify(&open_opp(None), "customer-1", "1.00", "2026-12-31", "Reviewed")
            .is_err());
    }

    #[test]
    fn qualify_needs_open_status_version_and_reviewed_link() {
        let mut closed = open_opp(Some(true));
        closed.status = "qualified".to_owned();
        assert_eq!(
            qualify_block(&closed).as_deref(),
            Some(QUALIFY_STATUS_BLOCKED)
        );
        let mut versionless = open_opp(Some(true));
        versionless.lead_version = None;
        assert_eq!(
            qualify_block(&versionless).as_deref(),
            Some(QUALIFY_VERSIONS_BLOCKED)
        );
        let mut unlinked = open_opp(Some(true));
        unlinked.account_customer_id = None;
        assert_eq!(
            qualify_block(&unlinked).as_deref(),
            Some(QUALIFY_LINK_BLOCKED)
        );
        let mut absent = open_opp(Some(true));
        absent.account_customer_id = Some("customer-9".to_owned());
        assert_eq!(
            qualify_block(&absent).as_deref(),
            Some(QUALIFY_CUSTOMER_BLOCKED)
        );
    }

    #[test]
    fn qualify_builder_rejects_bad_value_date_and_reason() {
        let found = open_opp(Some(true));
        assert!(build_qualify(&found, "customer-1", "1.234", "2026-12-31", "Reviewed").is_err());
        assert!(build_qualify(&found, "customer-1", "1.00", "2026-13-31", "Reviewed").is_err());
        assert!(build_qualify(&found, "customer-1", "1.00", "2026-12-31", "no").is_err());
        assert!(build_qualify(&found, "", "1.00", "2026-12-31", "Reviewed").is_err());
    }

    #[test]
    fn lead_filter_builder_trims_and_carries_stage() {
        assert_eq!(
            build_lead_filter("  acme  ", "").expect("open filter"),
            ("acme".to_owned(), None)
        );
        assert_eq!(
            build_lead_filter("", "discovery").expect("stage filter"),
            (String::new(), Some("discovery".to_owned()))
        );
        assert_eq!(
            build_lead_filter("", "open").expect("status filter"),
            (String::new(), Some("open".to_owned()))
        );
        assert!(build_lead_filter("", "bogus").is_err());
        assert!(build_lead_filter("a\u{1}b", "").is_err());
        assert!(build_lead_filter(&"x".repeat(LEAD_SEARCH_LIMIT + 1), "").is_err());
        assert!(build_lead_filter(&"ก".repeat(LEAD_SEARCH_LIMIT), "won").is_ok());
    }

    #[test]
    fn lead_search_key_matches_enter_and_space_only() {
        use super::search_key;
        use dioxus::prelude::{Key, NamedKey};
        assert!(search_key(&Key::Named(NamedKey::Enter)));
        assert!(search_key(&Key::Character(" ".to_owned())));
        assert!(!search_key(&Key::Character("a".to_owned())));
        assert!(!search_key(&Key::Named(NamedKey::Escape)));
        assert!(!search_key(&Key::Named(NamedKey::Tab)));
        assert!(!search_key(&Key::Named(NamedKey::ArrowDown)));
    }

    #[test]
    fn lead_search_button_keydown_precedes_default_activation() {
        let src = include_str!("screens.rs");
        let start = src.find("fn ScopedLeadList").expect("ScopedLeadList");
        let rest = &src[start..];
        let end = rest.find("\"Capture lead\"").expect("capture button");
        let slice = &rest[..end];
        assert!(slice.contains("onclick: move |_| apply_filter.call(())"));
        let key_start = slice.find("onkeydown:").expect("search onkeydown");
        let keys = &slice[key_start..];
        assert!(keys.contains("search_key(&key)"));
        assert!(keys.contains("evt.prevent_default()"));
        assert!(keys.contains("evt.stop_propagation()"));
        assert!(keys.contains("evt.is_auto_repeating()"));
        let blocked = keys.find("evt.prevent_default()").expect("prevent_default");
        let applied = keys.find("apply_filter.call(())").expect("apply_filter");
        assert!(blocked < applied);
    }

    #[test]
    fn stage_filter_labels_cover_server_values() {
        assert_eq!(stage_filter_label(""), "All stages");
        assert_eq!(stage_filter_label("open"), "Open");
        assert_eq!(stage_filter_label("qualified"), "Qualified");
        assert_eq!(stage_filter_label("disqualified"), "Disqualified");
        assert_eq!(stage_filter_label("discovery"), "Discovery");
        assert_eq!(stage_filter_label("won"), "Won");
        for stage in STAGE_FILTERS {
            assert!(valid_lead_stage_filter(stage), "{stage}");
        }
    }

    #[test]
    fn append_leads_merges_pages_without_duplicates() {
        let first = LeadPage {
            items: vec![sample_lead("lead1"), sample_lead("lead2")],
            next_cursor: Some("cur2".to_owned()),
        };
        let second = LeadPage {
            items: vec![sample_lead("lead2"), sample_lead("lead3")],
            next_cursor: None,
        };
        let mut merged: Vec<Lead> = Vec::new();
        append_leads(&mut merged, &first);
        append_leads(&mut merged, &second);
        let ids: Vec<&str> = merged.iter().map(|lead| lead.id.as_str()).collect();
        assert_eq!(ids, ["lead1", "lead2", "lead3"]);
    }

    fn sample_activity(id: &str) -> Activity {
        Activity {
            id: id.to_owned(),
            lead_title: "Acme expansion".to_owned(),
            subject: "Call Acme".to_owned(),
            kind: "call".to_owned(),
            owner_name: "Somsri".to_owned(),
            due_date: "2026-12-18".to_owned(),
            state: "open".to_owned(),
            outcome: String::new(),
        }
    }

    fn sample_lead(id: &str) -> Lead {
        Lead {
            id: id.to_owned(),
            title: "Acme expansion".to_owned(),
            contact_name: "Niran".to_owned(),
            state: "discovery".to_owned(),
            owner_name: "Somsri".to_owned(),
            customer_name: "Acme Co".to_owned(),
            expected_minor: Some(250_000),
            currency: "THB".to_owned(),
            due_date: "2026-12-18".to_owned(),
            close_date: "2027-01-15".to_owned(),
        }
    }

    fn reassign_opp(can_manage: Option<bool>) -> Opportunity {
        let mut found = sample_opp(Some(true), can_manage, "discovery");
        found.status = "qualified".to_owned();
        found
    }

    #[test]
    fn reassign_needs_confirmed_manager_and_eligible_recipients() {
        assert!(reassign_block(&reassign_opp(Some(true))).is_none());
        let built = build_reassign(
            &reassign_opp(Some(true)),
            "user-2",
            "2026-03-01",
            "Owner left the region",
        )
        .expect("reassign");
        assert_eq!(built.owner_id, "user-2");
        assert_eq!(built.expected_version, 2);
        assert_eq!(
            reassign_block(&reassign_opp(Some(false))).as_deref(),
            Some(REASSIGN_MANAGER_BLOCKED)
        );
        assert_eq!(
            reassign_block(&reassign_opp(None)).as_deref(),
            Some(REASSIGN_UNKNOWN_BLOCKED)
        );
        assert!(build_reassign(&reassign_opp(Some(false)), "user-2", "2026-03-01", "Owner left")
            .is_err());
    }

    #[test]
    fn reassign_blocked_for_won_disqualified_versionless_and_recipientless() {
        let mut won = reassign_opp(Some(true));
        won.stage = "won".to_owned();
        assert_eq!(
            reassign_block(&won).as_deref(),
            Some("A won opportunity cannot be reassigned.")
        );
        let mut disqualified = reassign_opp(Some(true));
        disqualified.status = "disqualified".to_owned();
        assert_eq!(
            reassign_block(&disqualified).as_deref(),
            Some("A disqualified lead cannot be reassigned.")
        );
        let mut versionless = reassign_opp(Some(true));
        versionless.lead_version = None;
        assert_eq!(
            reassign_block(&versionless).as_deref(),
            Some(REASSIGN_VERSIONS_BLOCKED)
        );
        let mut recipientless = reassign_opp(Some(true));
        recipientless.recipients = Vec::new();
        assert_eq!(
            reassign_block(&recipientless).as_deref(),
            Some(REASSIGN_RECIPIENTS_BLOCKED)
        );
    }

    #[test]
    fn reassign_builder_rejects_non_recipient_bad_date_and_short_reason() {
        let found = reassign_opp(Some(true));
        assert!(build_reassign(&found, "user-9", "2026-03-01", "Owner left the region").is_err());
        assert!(build_reassign(&found, "", "2026-03-01", "Owner left the region").is_err());
        assert!(build_reassign(&found, "user-2", "2026-13-01", "Owner left the region").is_err());
        assert!(build_reassign(&found, "user-2", "2026-03-01", "no").is_err());
    }

    #[test]
    fn disqualify_needs_open_status_confirmed_owner_and_version() {
        let found = open_opp(Some(true));
        assert!(disqualify_block(&found).is_none());
        let built = build_disqualify(&found, "Customer confirmed no need").expect("disqualify");
        assert_eq!(built.action, "disqualify");
        assert_eq!(built.expected_version, 2);
        assert_eq!(built.reason, "Customer confirmed no need");
        assert_eq!(
            disqualify_block(&open_opp(Some(false))).as_deref(),
            Some(DISQUALIFY_OWNER_BLOCKED)
        );
        assert_eq!(
            disqualify_block(&open_opp(None)).as_deref(),
            Some(DISQUALIFY_UNKNOWN_BLOCKED)
        );
        assert!(build_disqualify(&open_opp(Some(false)), "Customer confirmed no need").is_err());
        let mut qualified = open_opp(Some(true));
        qualified.status = "qualified".to_owned();
        assert_eq!(
            disqualify_block(&qualified).as_deref(),
            Some("Only an open lead can be disqualified.")
        );
        let mut versionless = open_opp(Some(true));
        versionless.lead_version = None;
        assert_eq!(
            disqualify_block(&versionless).as_deref(),
            Some(DISQUALIFY_VERSIONS_BLOCKED)
        );
        assert!(build_disqualify(&found, "no").is_err());
        assert!(build_disqualify(&found, "").is_err());
    }

    #[test]
    fn reopen_needs_disqualified_status_confirmed_manager_and_version() {
        let mut found = open_opp(Some(true));
        found.status = "disqualified".to_owned();
        found.can_manage = Some(true);
        assert!(reopen_block(&found).is_none());
        let built = build_reopen(&found, "Customer asked to resume").expect("reopen");
        assert_eq!(built.action, "reopen");
        assert_eq!(built.expected_version, 2);
        let mut unmanaged = found.clone();
        unmanaged.can_manage = Some(false);
        assert_eq!(
            reopen_block(&unmanaged).as_deref(),
            Some(REOPEN_MANAGER_BLOCKED)
        );
        assert!(build_reopen(&unmanaged, "Customer asked to resume").is_err());
        let mut unknown = found.clone();
        unknown.can_manage = None;
        assert_eq!(reopen_block(&unknown).as_deref(), Some(REOPEN_UNKNOWN_BLOCKED));
        let mut open = found.clone();
        open.status = "open".to_owned();
        assert_eq!(
            reopen_block(&open).as_deref(),
            Some("Only a disqualified lead can be reopened.")
        );
        let mut versionless = found.clone();
        versionless.lead_version = None;
        assert_eq!(
            reopen_block(&versionless).as_deref(),
            Some(REOPEN_VERSIONS_BLOCKED)
        );
        assert!(build_reopen(&found, "no").is_err());
    }

    #[test]
    fn unknown_owner_blocks_open_actions() {
        let actions = stage_actions(&sample_opp(None, None, "discovery"));
        let negotiate = find(&actions, "negotiate");
        assert!(!negotiate.ready);
        assert_eq!(negotiate.blocked, OWNER_UNKNOWN);
    }

    #[test]
    fn denied_owner_blocks_with_owner_note() {
        let actions = stage_actions(&sample_opp(Some(false), None, "discovery"));
        let negotiate = find(&actions, "negotiate");
        assert!(!negotiate.ready);
        assert_eq!(negotiate.blocked, OWNER_BLOCKED);
    }

    #[test]
    fn confirmed_owner_actions_are_ready() {
        let actions = stage_actions(&sample_opp(Some(true), None, "discovery"));
        assert!(find(&actions, "negotiate").ready);
        assert!(find(&actions, "win").ready);
        assert!(find(&actions, "link-quote").ready);
    }

    #[test]
    fn unknown_manage_blocks_reopen() {
        let actions = stage_actions(&sample_opp(Some(true), None, "lost"));
        assert!(!find(&actions, "reopen").ready);
        let actions = stage_actions(&sample_opp(Some(true), Some(true), "lost"));
        assert!(find(&actions, "reopen").ready);
    }

    #[test]
    fn manager_non_owner_can_reopen() {
        let actions = stage_actions(&sample_opp(Some(false), Some(true), "lost"));
        assert!(find(&actions, "reopen").ready);
        let actions = stage_actions(&sample_opp(None, Some(true), "lost"));
        assert!(find(&actions, "reopen").ready);
        let actions = stage_actions(&sample_opp(Some(false), Some(false), "lost"));
        let reopen = find(&actions, "reopen");
        assert!(!reopen.ready);
        assert_eq!(reopen.blocked, "Reopening needs manager approval access.");
    }

    #[test]
    fn negotiate_requires_linked_quote() {
        let mut opp = sample_opp(Some(true), None, "discovery");
        opp.quote_id = None;
        opp.quote_version = None;
        let actions = stage_actions(&opp);
        let negotiate = find(&actions, "negotiate");
        assert!(!negotiate.ready);
        assert!(negotiate.blocked.contains("Link an approved quote first"));
    }

    #[test]
    fn link_quote_offers_approved_quotations_without_attached_quote() {
        let mut opp = sample_opp(Some(true), None, "discovery");
        opp.quote_id = None;
        opp.quote_version = None;
        opp.quotes = vec![LinkedQuote {
            id: "q9".to_owned(),
            number: "QT-9".to_owned(),
            version: 4,
            state: "approved".to_owned(),
        }];
        let actions = stage_actions(&opp);
        assert!(find(&actions, "link-quote").ready);
        assert!(!find(&actions, "negotiate").ready);
        let built = build_quote_link_change(&opp, "q9", "Customer approved the quotation")
            .expect("link picked quotation");
        assert_eq!(built.quote_id.as_deref(), Some("q9"));
        assert_eq!(built.quote_version, Some(4));
        assert_eq!(built.expected_version, 3);
        assert_eq!(built.lead_version, 2);
        assert!(
            build_quote_link_change(&opp, "", "Customer approved the quotation").is_err()
        );
        assert!(
            build_quote_link_change(&opp, "q-unknown", "Customer approved the quotation")
                .is_err()
        );
        assert!(build_quote_link_change(&opp, "q9", "no").is_err());
        assert_eq!(linkable_quotes(&opp).len(), 1);
        assert_eq!(quote_label(&opp.quotes[0]), "QT-9 · approved · version 4");
    }

    #[test]
    fn link_quote_without_approved_quotation_is_blocked() {
        let mut opp = sample_opp(Some(true), None, "discovery");
        opp.quote_id = None;
        opp.quote_version = None;
        let actions = stage_actions(&opp);
        let link = find(&actions, "link-quote");
        assert!(!link.ready);
        assert!(link.blocked.contains("approved quotation"));
        assert!(
            build_quote_link_change(&opp, "q9", "Customer approved the quotation").is_err()
        );
    }

    #[test]
    fn link_quote_uses_attached_quotation_when_nothing_picked() {
        let opp = sample_opp(Some(true), None, "discovery");
        let built = build_quote_link_change(&opp, "", "Customer approved the quotation")
            .expect("link attached quotation");
        assert_eq!(built.quote_id.as_deref(), Some("q1"));
        assert_eq!(built.quote_version, Some(1));
    }

    #[test]
    fn link_quote_relinks_in_proposal_and_negotiation() {
        for stage in ["proposal", "negotiation"] {
            let mut opp = sample_opp(Some(true), None, stage);
            opp.quotes = vec![LinkedQuote {
                id: "q9".to_owned(),
                number: "QT-9".to_owned(),
                version: 4,
                state: "approved".to_owned(),
            }];
            assert!(find(&stage_actions(&opp), "link-quote").ready);
        }
    }

    #[test]
    fn close_win_rejects_version_contradicting_known_sale() {
        let mut linked_opp = sample_opp(Some(true), None, "discovery");
        linked_opp.linked_sales = vec![LinkedSales {
            id: "s1".to_owned(),
            number: "SO-9".to_owned(),
            version: 5,
            state: "confirmed".to_owned(),
        }];
        let win = |opp: &Opportunity, reference: &str, version: Option<i64>| {
            build_close_change(
                opp,
                "win",
                reference,
                version,
                "",
                true,
                "Confirmed with customer",
                None,
            )
        };
        assert_eq!(
            win(&linked_opp, "s1", Some(4)).expect_err("stale entered version"),
            "Enter the current version of that sales order."
        );
        let current = win(&linked_opp, "s1", Some(5)).expect("current entered version");
        assert_eq!(current.sales_id.as_deref(), Some("s1"));
        assert_eq!(current.sales_version, Some(5));
        let resolved = win(&linked_opp, "s1", None).expect("resolved linked version");
        assert_eq!(resolved.sales_version, Some(5));
        let mut versionless = linked_opp.clone();
        versionless.linked_sales[0].version = 0;
        assert_eq!(
            win(&versionless, "s1", Some(1)).expect_err("versionless linked sale"),
            "Enter the current version of that sales order."
        );
        let mut attached = sample_opp(Some(true), None, "discovery");
        attached.sales_id = Some("s9".to_owned());
        attached.sales_version = Some(3);
        assert_eq!(
            win(&attached, "", Some(9)).expect_err("contradicting attached version"),
            "Enter the current version of that sales order."
        );
        let attached_current = win(&attached, "", Some(3)).expect("current attached version");
        assert_eq!(attached_current.sales_id.as_deref(), Some("s9"));
        assert_eq!(attached_current.sales_version, Some(3));
        let mut manual = sample_opp(Some(true), None, "discovery");
        manual.sales_id = None;
        manual.sales_version = None;
        let entered = win(&manual, "s7", Some(7)).expect("manual reference entry");
        assert_eq!(entered.sales_id.as_deref(), Some("s7"));
        assert_eq!(entered.sales_version, Some(7));
    }

    #[test]
    fn close_actions_require_qualified_status() {
        let mut opp = sample_opp(Some(true), None, "discovery");
        opp.status = "open".to_owned();
        assert_eq!(close_block(&opp).as_deref(), Some(CLOSE_STATUS_BLOCKED));
        let actions = stage_actions(&opp);
        assert!(!find(&actions, "win").ready);
        assert_eq!(find(&actions, "win").blocked, CLOSE_STATUS_BLOCKED);
        assert!(!find(&actions, "lose").ready);
        assert_eq!(find(&actions, "lose").blocked, CLOSE_STATUS_BLOCKED);
        assert_eq!(
            build_close_change(
                &opp,
                "lose",
                "",
                None,
                "",
                true,
                "customer declined",
                Some("price"),
            )
            .expect_err("unqualified close must fail closed"),
            CLOSE_STATUS_BLOCKED
        );
        assert_eq!(
            build_pms_win_change(&opp, "r1", "p1", true, "Confirmed reservation")
                .expect_err("unqualified PMS win must fail closed"),
            CLOSE_STATUS_BLOCKED
        );
        opp.status = "qualified".to_owned();
        assert!(close_block(&opp).is_none());
        let actions = stage_actions(&opp);
        assert!(find(&actions, "win").ready);
        assert!(find(&actions, "lose").ready);
    }

    #[test]
    fn opportunity_source_tracks_linked_sale_and_quote_versions() {
        let mut opp = sample_opp(Some(true), None, "discovery");
        opp.linked_sales = vec![LinkedSales {
            id: "s1".to_owned(),
            number: "SO-9".to_owned(),
            version: 5,
            state: "confirmed".to_owned(),
        }];
        opp.quotes = vec![LinkedQuote {
            id: "q9".to_owned(),
            number: "QT-9".to_owned(),
            version: 4,
            state: "approved".to_owned(),
        }];
        opp.linked_sales.push(LinkedSales {
            id: "s2".to_owned(),
            number: "SO-10".to_owned(),
            version: 7,
            state: "confirmed".to_owned(),
        });
        opp.quotes.push(LinkedQuote {
            id: "q10".to_owned(),
            number: "QT-10".to_owned(),
            version: 2,
            state: "approved".to_owned(),
        });
        let held = opportunity_source(&opp);
        let mut stale_sale = opp.clone();
        stale_sale.linked_sales[0].version = 6;
        assert!(draft_stale(Some(&held), &opportunity_source(&stale_sale)));
        let mut stale_quote = opp.clone();
        stale_quote.quotes[0].version = 5;
        assert!(draft_stale(Some(&held), &opportunity_source(&stale_quote)));
        assert!(!draft_stale(Some(&held), &opportunity_source(&opp)));
        let mut reordered = opp.clone();
        reordered.linked_sales.reverse();
        reordered.quotes.reverse();
        assert!(!draft_stale(Some(&held), &opportunity_source(&reordered)));
    }

    #[test]
    fn close_builder_rejects_unknown_owner() {
        let opp = sample_opp(None, None, "discovery");
        let err = build_close_change(
            &opp,
            "lose",
            "",
            None,
            "",
            true,
            "customer declined",
            Some("price"),
        )
        .expect_err("unknown owner must fail closed");
        assert_eq!(err, OWNER_UNKNOWN);
    }

    #[test]
    fn change_context_mismatched_id_is_unavailable_not_blank() {
        let matched = Ok(Some(ctx(Some(true), Some(true), Some(true))));
        let (context, error, missing) = change_context_state(Some(&matched), "act-1");
        assert_eq!(context.map(|found| found.activity_id), Some("act-1".to_owned()));
        assert_eq!(error, None);
        assert!(!missing);
        let mismatched = Ok(Some(ctx(Some(true), Some(true), Some(true))));
        let (context, error, missing) = change_context_state(Some(&mismatched), "act-2");
        assert_eq!(context, None);
        assert_eq!(
            error,
            Some(CrmError::Unavailable(
                "The activity response did not match this activity. Reload the activity."
                    .to_owned()
            ))
        );
        assert!(!missing);
        let absent = Ok(None);
        let (context, error, missing) = change_context_state(Some(&absent), "act-1");
        assert_eq!(context, None);
        assert_eq!(error, None);
        assert!(missing);
        let failed = Err(CrmError::Unavailable("down".to_owned()));
        let (context, error, missing) = change_context_state(Some(&failed), "act-1");
        assert_eq!(context, None);
        assert_eq!(error, Some(CrmError::Unavailable("down".to_owned())));
        assert!(!missing);
        let (context, error, missing) = change_context_state(None, "act-1");
        assert_eq!(context, None);
        assert_eq!(error, None);
        assert!(!missing);
    }

    fn identities(can_create: Option<bool>) -> Identities {
        Identities {
            accounts: vec![
                IdentityAccount {
                    id: "account-1".to_owned(),
                    kind: "business".to_owned(),
                    name: "Acme Pty Ltd".to_owned(),
                    finance_party_id: None,
                    review_evidence: None,
                    version: Some(2),
                    finance_customer_name: None,
                },
                IdentityAccount {
                    id: "account-2".to_owned(),
                    kind: "individual".to_owned(),
                    name: "Linked Person".to_owned(),
                    finance_party_id: Some("customer-1".to_owned()),
                    review_evidence: Some("Reviewed customer".to_owned()),
                    version: Some(3),
                    finance_customer_name: Some("Acme Customer".to_owned()),
                },
            ],
            contacts: vec![IdentityContact {
                id: "contact-1".to_owned(),
                account_id: "account-1".to_owned(),
                name: "Ada Lovelace".to_owned(),
                detail: Some("ada@example.com".to_owned()),
                version: Some(1),
            }],
            customers: vec![QualifyCustomer {
                id: "customer-1".to_owned(),
                name: "Acme Customer".to_owned(),
            }],
            guest_links: vec![IdentityGuestLink {
                id: "guest-link-1".to_owned(),
                contact_id: "contact-1".to_owned(),
                guest_id: "guest-1".to_owned(),
                property_id: "property-1".to_owned(),
                sharing_state: "granted".to_owned(),
                sharing_evidence: Some("Guest consented".to_owned()),
                version: Some(3),
                property_name: Some("Hotel One".to_owned()),
            }],
            can_review: Some(true),
            can_create,
            can_guest_review: Some(true),
        }
    }

    fn capture_ctx() -> CaptureContext {
        CaptureContext {
            can_create: Some(true),
            branches: vec![CaptureBranch {
                id: "branch-1".to_owned(),
                name: "Head Office".to_owned(),
            }],
            campaigns: vec![CaptureCampaign {
                id: "camp-1".to_owned(),
                code: "SPR26".to_owned(),
                name: "Spring".to_owned(),
            }],
        }
    }

    #[test]
    fn linked_capture_binds_existing_account_and_contact_only() {
        let ctx = capture_ctx();
        let ids = identities(Some(true));
        let built = |ids: Option<&Identities>, account: &str, contact: &str| {
            build_lead_create_linked(
                &ctx,
                ids,
                "branch-1",
                "Acme expansion",
                "Niran",
                "Call Niran about expansion",
                "Referral from partner",
                "",
                "",
                account,
                contact,
                "Needs more stock",
                "2026-12-20",
            )
        };
        let fresh = built(Some(&ids), "", "").expect("new individual capture");
        assert_eq!(fresh.account_id, None);
        assert_eq!(fresh.contact_id, None);
        let linked = built(Some(&ids), " account-1 ", "").expect("existing account capture");
        assert_eq!(linked.account_id.as_deref(), Some("account-1"));
        assert_eq!(linked.contact_id, None);
        let contacted = built(Some(&ids), "account-1", "contact-1").expect("existing contact");
        assert_eq!(contacted.account_id.as_deref(), Some("account-1"));
        assert_eq!(contacted.contact_id.as_deref(), Some("contact-1"));
        assert!(built(Some(&ids), "", "contact-1").is_err());
        assert!(built(Some(&ids), "account-9", "").is_err());
        assert!(built(Some(&ids), "account-2", "contact-1").is_err());
        assert!(built(None, "account-1", "").is_err());
        assert_eq!(capture_accounts(&ids).len(), 2);
        assert_eq!(capture_contacts(&ids, "account-1").len(), 1);
        assert!(capture_contacts(&ids, "account-2").is_empty());
        assert_ne!(
            capture_link_source(&ctx, Some(&ids)),
            capture_link_source(&ctx, None)
        );
        assert_eq!(
            capture_link_source(&ctx, Some(&ids)),
            capture_link_source(&ctx, Some(&ids))
        );
    }

    #[test]
    fn identity_blocks_fail_closed_for_unknown_and_denied_roles() {
        let denied = identities(Some(false));
        assert_eq!(
            identity_create_block(&denied).as_deref(),
            Some(IDENTITY_CREATE_ROLE_BLOCKED)
        );
        assert_eq!(
            build_identity_account(&denied, "business", "Acme Pty Ltd").expect_err("denied"),
            IDENTITY_CREATE_ROLE_BLOCKED
        );
        let mut unknown = identities(Some(true));
        unknown.can_create = None;
        unknown.can_review = None;
        unknown.can_guest_review = None;
        assert_eq!(
            identity_create_block(&unknown).as_deref(),
            Some(IDENTITY_CREATE_UNKNOWN_BLOCKED)
        );
        assert_eq!(
            identity_review_block(&unknown).as_deref(),
            Some(IDENTITY_REVIEW_UNKNOWN_BLOCKED)
        );
        assert_eq!(
            identity_guest_block(&unknown).as_deref(),
            Some(IDENTITY_GUEST_UNKNOWN_BLOCKED)
        );
        let mut no_review = identities(Some(true));
        no_review.can_review = Some(false);
        assert_eq!(
            identity_review_block(&no_review).as_deref(),
            Some(IDENTITY_REVIEW_ROLE_BLOCKED)
        );
        let mut no_guest = identities(Some(true));
        no_guest.can_guest_review = Some(false);
        assert_eq!(
            identity_guest_block(&no_guest).as_deref(),
            Some(IDENTITY_GUEST_ROLE_BLOCKED)
        );
        let ready = identities(Some(true));
        assert!(identity_create_block(&ready).is_none());
        assert!(identity_review_block(&ready).is_none());
        assert!(identity_guest_block(&ready).is_none());
        assert_eq!(unlinked_accounts(&ready).len(), 1);
        assert_eq!(unlinked_accounts(&ready)[0].id, "account-1");
    }

    #[test]
    fn identity_builders_carry_expected_versions_and_reject_bad_fields() {
        let found = identities(Some(true));
        let account = build_identity_account(&found, "business", "  Acme Pty Ltd  ")
            .expect("account");
        assert_eq!(account.name, "Acme Pty Ltd");
        assert_eq!(account.kind, "business");
        assert!(build_identity_account(&found, "organization", "Acme Pty Ltd").is_err());
        assert!(build_identity_account(&found, "business", "A").is_err());
        let contact = build_identity_contact(
            &found,
            "account-1",
            "Ada Lovelace",
            "ada@example.com",
        )
        .expect("contact");
        assert_eq!(contact.account_id, "account-1");
        assert!(build_identity_contact(&found, "account-9", "Ada Lovelace", "ada@example.com").is_err());
        let link = build_identity_link_finance(
            &found,
            "account-1",
            "customer-1",
            "Reviewed customer",
        )
        .expect("link");
        assert_eq!(link.expected_version, 2);
        assert!(build_identity_link_finance(&found, "account-2", "customer-1", "Reviewed customer").is_err());
        assert!(build_identity_link_finance(&found, "account-1", "customer-9", "Reviewed customer").is_err());
        assert!(build_identity_link_finance(&found, "account-1", "customer-1", "no").is_err());
        let guest = build_identity_guest_link(
            &found,
            "contact-1",
            "guest-1",
            "property-1",
            "Confirmed stay",
            "  ",
        )
        .expect("guest link");
        assert_eq!(guest.sharing_evidence, None);
        let granted = build_identity_guest_link(
            &found,
            "contact-1",
            "guest-1",
            "property-1",
            "Confirmed stay",
            "Guest consented",
        )
        .expect("granted guest link");
        assert_eq!(granted.sharing_evidence.as_deref(), Some("Guest consented"));
        assert!(build_identity_guest_link(&found, "contact-9", "guest-1", "property-1", "Confirmed stay", "").is_err());
        assert!(build_identity_guest_link(&found, "contact-1", "", "property-1", "Confirmed stay", "").is_err());
        let sharing = build_identity_guest_sharing(
            &found,
            "guest-link-1",
            "revoked",
            "Review completed",
        )
        .expect("sharing");
        assert_eq!(sharing.expected_version, 3);
        assert!(build_identity_guest_sharing(&found, "guest-link-1", "pending", "Review completed").is_err());
        assert!(build_identity_guest_sharing(&found, "guest-link-9", "revoked", "Review completed").is_err());
    }

    fn sample_report_view(crm: bool) -> ReportView {
        ReportView {
            from: "2026-01-01".to_owned(),
            to: "2026-01-31".to_owned(),
            branch_id: Some("br1".to_owned()),
            property_id: None,
            campaign_id: None,
            owner_id: Some("u1".to_owned()),
            access: ReportAccess {
                crm,
                marketing: false,
                hotel: false,
                sales_revenue: true,
                hotel_revenue: false,
                costs: false,
                revision: "rev-1".to_owned(),
            },
            metrics: vec![
                ReportMetric {
                    id: "received".to_owned(),
                    label: "Leads received".to_owned(),
                    value: ReportValue::Int(3),
                    unit: "count".to_owned(),
                    formula: "Distinct leads created in the selected dates".to_owned(),
                    source: "crm_leads".to_owned(),
                    drilldown: vec!["l1".to_owned(), "l2".to_owned(), "l3".to_owned()],
                },
                ReportMetric {
                    id: "conversion".to_owned(),
                    label: "Lead to won conversion".to_owned(),
                    value: ReportValue::Float(0.5),
                    unit: "ratio".to_owned(),
                    formula: "Won cohort leads / received cohort leads".to_owned(),
                    source: "crm_case_events + crm_leads".to_owned(),
                    drilldown: Vec::new(),
                },
                ReportMetric {
                    id: "booked".to_owned(),
                    label: "Confirmed booked value".to_owned(),
                    value: ReportValue::Int(125000),
                    unit: "minor THB".to_owned(),
                    formula: "Sum confirmed THB values".to_owned(),
                    source: "commerce_orders".to_owned(),
                    drilldown: vec!["l1".to_owned()],
                },
                ReportMetric {
                    id: "repeat".to_owned(),
                    label: "Repeat customers".to_owned(),
                    value: ReportValue::None,
                    unit: "count".to_owned(),
                    formula: "Restricted".to_owned(),
                    source: "crm_accounts".to_owned(),
                    drilldown: Vec::new(),
                },
            ],
            definitions: vec![ReportDefinition {
                id: "transitions".to_owned(),
                unit: "count".to_owned(),
                formula: "One opportunity event per stage change".to_owned(),
                source: "crm_case_events".to_owned(),
            }],
            transitions: vec![ReportBreak {
                name: "qualify".to_owned(),
                count: 2,
                lead_ids: vec!["l1".to_owned(), "l2".to_owned()],
            }],
            loss_reasons: vec![ReportBreak {
                name: "price".to_owned(),
                count: 1,
                lead_ids: vec!["l3".to_owned()],
            }],
            outcomes: vec![ReportOutcome {
                lead_id: "l1".to_owned(),
                source: "sales".to_owned(),
                source_id: "o1".to_owned(),
                state: "confirmed".to_owned(),
                available: true,
            }],
            branches: vec![ReportOption {
                id: "br1".to_owned(),
                name: "Bangkok".to_owned(),
            }],
            properties: Vec::new(),
            campaigns: Vec::new(),
            owners: vec![ReportOption {
                id: "u1".to_owned(),
                name: "Ada".to_owned(),
            }],
        }
    }

    #[test]
    fn report_helpers_format_values_and_gate_on_crm_access() {
        let view = sample_report_view(true);
        let rows = report_rows(&view);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].title, "Leads received");
        assert_eq!(rows[0].amount, "3");
        assert!(rows[0].sub.contains("3 records"), "row sub: {}", rows[0].sub);
        assert_eq!(rows[1].amount, "50.0%");
        assert_eq!(rows[2].amount, "1,250.00 THB");
        assert_eq!(rows[3].amount, "—");
        assert_eq!(report_count_text(125000), "125,000");
        assert_eq!(report_count_text(-5), "-5");
        let break_row = report_break_row(&view.transitions[0]);
        assert_eq!(break_row.title, "qualify");
        assert_eq!(break_row.amount, "2");
        assert_eq!(break_row.sub, "2 leads · l1 · l2");
        let outcome_row = report_outcome_row(&view.outcomes[0]);
        assert_eq!(outcome_row.title, "l1");
        assert_eq!(outcome_row.amount, "Available");
        assert!(outcome_row.sub.contains("confirmed"), "outcome sub: {}", outcome_row.sub);
        let restricted = ReportOutcome {
            available: false,
            ..view.outcomes[0].clone()
        };
        assert_eq!(report_outcome_row(&restricted).amount, "Restricted");
        assert_eq!(report_access_text(&view.access), "Available sources: CRM · Sales revenue");
        assert_eq!(
            report_access_text(&ReportAccess {
                crm: false,
                marketing: false,
                hotel: false,
                sales_revenue: false,
                hotel_revenue: false,
                costs: false,
                revision: String::new(),
            }),
            "No report sources are available in this workspace."
        );
        assert_eq!(report_block(&view), None);
        assert!(report_block(&sample_report_view(false)).is_some());
    }

    #[test]
    fn report_builder_trims_dates_and_rejects_bad_range_and_ids() {
        let built = build_report_filters("2026-01-01", "2026-01-31", " br1 ", "", "", "u1")
            .expect("report filters");
        assert_eq!(built.branch_id.as_deref(), Some("br1"));
        assert_eq!(built.owner_id.as_deref(), Some("u1"));
        assert_eq!(built.property_id, None);
        assert!(build_report_filters("2026-02-30", "", "", "", "", "").is_err());
        assert!(build_report_filters("2026-02-01", "2026-01-01", "", "", "", "").is_err());
        assert!(build_report_filters("", "", &"x".repeat(201), "", "", "").is_err());
        assert!(build_report_filters("", "", "", "", "", "u\u{0001}").is_err());
    }

    #[test]
    fn marketing_entry_filters_preserve_legacy_query() {
        let built = marketing_report_filters_from_search(
            "?kind=marketing&from=2026-01-01&to=2026-01-31&branchId=br1&propertyId=pr1&campaignId=ca1&ownerId=u1",
        )
        .expect("marketing entry filters");
        assert_eq!(built.from.as_deref(), Some("2026-01-01"));
        assert_eq!(built.to.as_deref(), Some("2026-01-31"));
        assert_eq!(built.branch_id.as_deref(), Some("br1"));
        assert_eq!(built.property_id.as_deref(), Some("pr1"));
        assert_eq!(built.campaign_id.as_deref(), Some("ca1"));
        assert_eq!(built.owner_id.as_deref(), Some("u1"));
        assert_eq!(
            marketing_report_filters_from_search("").expect("empty entry"),
            ReportFilters::default()
        );
        assert_eq!(
            marketing_report_filters_from_search("?from=2026-01-01")
                .expect("dates only")
                .from
                .as_deref(),
            Some("2026-01-01")
        );
        assert_eq!(
            marketing_report_filters_from_search("?branchId=br%201")
                .expect("decoded branch")
                .branch_id
                .as_deref(),
            Some("br 1")
        );
        assert_eq!(
            marketing_report_filters_from_search("?branchId=br%C3%A91")
                .expect("decoded utf8 branch")
                .branch_id
                .as_deref(),
            Some("bré1")
        );
        let with_asset = marketing_report_filters_from_search(
            "?kind=marketing&assetId=a%201&branchId=br1&campaignId=ca1",
        )
        .expect("legacy asset coexists");
        assert_eq!(with_asset.branch_id.as_deref(), Some("br1"));
        assert_eq!(with_asset.campaign_id.as_deref(), Some("ca1"));
        assert_eq!(with_asset.property_id, None);
        assert_eq!(with_asset.owner_id, None);
        assert_eq!(
            marketing_report_filters_from_search("?assetId=a1").expect("asset only entry"),
            ReportFilters::default()
        );
    }

    #[test]
    fn marketing_entry_filters_fail_closed() {
        for search in [
            "?kind=crm",
            "?kind=other",
            "?companyId=co1",
            "?holdingId=ho1",
            "?unknown=1",
            "?from=2026-01-01&from=2026-01-02",
            "?from=2026-02-30",
            "?from=2026-02-01&to=2026-01-01",
            "?branchId=%zz",
            "?branchId=%ff",
            "?branchId=%",
            "?branchId=%2",
            "?branchId=a\u{0001}b",
            "?assetId=",
            "?assetId=a%01b",
            "?assetId=a1&assetId=a2",
            "?kind=marketing&assetId=a1&kind=crm",
        ] {
            assert!(
                marketing_report_filters_from_search(search).is_err(),
                "must reject {search:?}"
            );
        }
        let oversized = format!("?branchId={}", "x".repeat(2100));
        assert!(marketing_report_filters_from_search(&oversized).is_err());
        let oversized_asset = format!("?assetId={}", "x".repeat(201));
        assert!(marketing_report_filters_from_search(&oversized_asset).is_err());
    }

    fn case_event(action: &str, reason: &str, version: i64, created_at: i64) -> CaseEvent {
        CaseEvent {
            id: "event-1".to_owned(),
            lead_id: "lead-1".to_owned(),
            opportunity_id: None,
            version,
            action: action.to_owned(),
            actor_id: "user-1".to_owned(),
            reason: reason.to_owned(),
            snapshot: serde_json::json!({"title": "Lead"}),
            created_at,
        }
    }

    #[test]
    fn case_event_row_shows_label_reason_version_and_date() {
        let row = case_event_row(&case_event("win", "Confirmed with customer", 3, 1_700_000_000_000));
        assert_eq!(row.id, "event-1");
        assert_eq!(row.title, "Opportunity won");
        assert_eq!(row.sub, "Confirmed with customer · version 3");
        assert_eq!(row.amount, "2023-11-14");
        let bare = case_event_row(&case_event("create", "", 1, 0));
        assert_eq!(bare.sub, "version 1");
        assert_eq!(bare.amount, "1970-01-01");
        assert!(case_event_rows(&[]).is_empty());
    }

    #[test]
    fn case_event_date_covers_epoch_leap_and_negative_days() {
        assert_eq!(case_event_date(0), "1970-01-01");
        assert_eq!(case_event_date(86_400_000), "1970-01-02");
        assert_eq!(case_event_date(951_782_400_000), "2000-02-29");
        assert_eq!(case_event_date(1_700_000_000_000), "2023-11-14");
        assert_eq!(case_event_date(-1), "1969-12-31");
    }

    #[test]
    fn case_event_label_maps_server_actions_and_keeps_unknown() {
        assert_eq!(case_event_label("win-pms"), "PMS win recorded");
        assert_eq!(case_event_label("link-quote"), "Quote linked");
        assert_eq!(case_event_label("qualify"), "Lead qualified");
        assert_eq!(case_event_label("custom-action"), "custom-action");
    }

    fn held_change() -> OpportunityChange {
        OpportunityChange {
            action: "win".to_owned(),
            expected_version: 3,
            lead_version: 2,
            quote_id: Some("q1".to_owned()),
            quote_version: Some(1),
            loss_reason: None,
            sales_id: Some("s1".to_owned()),
            sales_version: Some(1),
            reservation_id: None,
            property_id: None,
            reason: "Confirmed".to_owned(),
            intent: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
        }
    }

    #[test]
    fn opp_matches_held_ignores_intent_and_versions_only() {
        let prev = held_change();
        let mut rebuilt = prev.clone();
        rebuilt.intent = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned();
        rebuilt.expected_version = 9;
        rebuilt.lead_version = 8;
        assert!(opp_matches_held(&rebuilt, &prev));
        let mut changed_reason = rebuilt.clone();
        changed_reason.reason = "Changed".to_owned();
        assert!(!opp_matches_held(&changed_reason, &prev));
        let mut changed_sales = rebuilt.clone();
        changed_sales.sales_id = Some("s2".to_owned());
        assert!(!opp_matches_held(&changed_sales, &prev));
        let mut changed_loss = rebuilt.clone();
        changed_loss.loss_reason = Some("price".to_owned());
        assert!(!opp_matches_held(&changed_loss, &prev));
        let mut changed_reservation = rebuilt.clone();
        changed_reservation.reservation_id = Some("r1".to_owned());
        assert!(!opp_matches_held(&changed_reservation, &prev));
    }

    #[test]
    fn opp_receipt_matches_held_accepts_lead_receipt_and_rejects_mismatch() {
        let prev = held_change();
        let done = OpportunityReceipt {
            id: "lead-1".to_owned(),
            version: 4,
            lead_version: 3,
            stage: "won".to_owned(),
        };
        assert!(opp_receipt_matches_held(&done, "lead-1", &prev));
        let mut wrong_id = done.clone();
        wrong_id.id = "opp-1".to_owned();
        assert!(!opp_receipt_matches_held(&wrong_id, "lead-1", &prev));
        let mut wrong_stage = done.clone();
        wrong_stage.stage = "negotiation".to_owned();
        assert!(!opp_receipt_matches_held(&wrong_stage, "lead-1", &prev));
        let mut wrong_version = done.clone();
        wrong_version.version = 3;
        assert!(!opp_receipt_matches_held(&wrong_version, "lead-1", &prev));
        let mut wrong_lead_version = done.clone();
        wrong_lead_version.lead_version = 2;
        assert!(!opp_receipt_matches_held(&wrong_lead_version, "lead-1", &prev));
    }

    #[test]
    fn opening_qualified_opportunity_binds_row_and_current_access() {
        let mut row = sample_opp(Some(false), Some(true), "discovery");
        let receipt = LeadQualifyReceipt {
            id: row.lead_id.clone(),
            version: 2,
            opportunity_id: "opp-1".into(),
        };
        assert!(super::qualified_target(&receipt, "lead-1", &row));
        assert!(!super::qualified_target(&receipt, "lead-2", &row));
        row.opportunity_id = Some("other".into());
        assert!(!super::qualified_target(&receipt, "lead-1", &row));
        row.opportunity_id = Some("opp-1".into());
        row.can_act = None;
        assert!(!super::qualified_target(&receipt, "lead-1", &row));
        row.can_act = Some(true);
        row.owner_id = None;
        assert!(!super::qualified_target(&receipt, "lead-1", &row));
    }

    #[test]
    fn qualify_receipt_matches_held_binds_opportunity_and_next_version() {
        let prev = LeadQualify {
            customer_id: "customer-1".to_owned(),
            expected_value: "1200.50".to_owned(),
            close_date: "2026-03-01".to_owned(),
            expected_version: 1,
            reason: "Ready".to_owned(),
            intent: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
        };
        let done = LeadQualifyReceipt {
            id: "lead-1".to_owned(),
            version: 2,
            opportunity_id: format!("opportunity-{}", qualify_key("lead-1", &prev)),
        };
        assert!(qualify_receipt_matches_held(&done, "lead-1", &prev));
        let mut wrong_opportunity = done.clone();
        wrong_opportunity.opportunity_id = "opportunity-other".to_owned();
        assert!(!qualify_receipt_matches_held(&wrong_opportunity, "lead-1", &prev));
        let mut wrong_version = done.clone();
        wrong_version.version = 1;
        assert!(!qualify_receipt_matches_held(&wrong_version, "lead-1", &prev));
        let mut foreign = done.clone();
        foreign.id = "lead-2".to_owned();
        assert!(!qualify_receipt_matches_held(&foreign, "lead-1", &prev));
    }

    #[test]
    fn intent_binding_and_restore_rules_cover_stale_and_definitive() {
        assert!(intent_bound(Some("lead-1"), "lead-1"));
        assert!(!intent_bound(Some("lead-1"), "lead-2"));
        assert!(!intent_bound(None, "lead-1"));
        assert!(restore_intent(None));
        assert!(restore_intent(Some(&CrmError::Unavailable("down".to_owned()))));
        assert!(restore_intent(Some(&CrmError::Invalid("bad".to_owned()))));
        assert!(!restore_intent(Some(&CrmError::Denied("no".to_owned()))));
        assert!(!restore_intent(Some(&CrmError::Conflict("changed".to_owned()))));
        assert!(definitive_error(Some(&CrmError::Denied("no".to_owned()))));
        assert!(definitive_error(Some(&CrmError::Conflict("changed".to_owned()))));
        assert!(!definitive_error(Some(&CrmError::Unavailable("down".to_owned()))));
        assert!(!definitive_error(None));
    }

    #[test]
    fn pick_for_stamp_retains_only_within_same_stamp() {
        let picked = Some("lead-1".to_owned());
        assert_eq!(pick_for_stamp(&picked, "stamp-a", "stamp-a"), picked);
        assert_eq!(pick_for_stamp(&picked, "stamp-a", "stamp-b"), None);
        assert_eq!(pick_for_stamp(&None, "stamp-a", "stamp-a"), None);
        assert_eq!(pick_for_stamp(&None, "stamp-a", "stamp-b"), None);
    }

    #[test]
    fn held_lock_covers_submitting_and_uncertain_only() {
        assert!(held_locked(true, None));
        assert!(held_locked(
            false,
            Some(&CrmError::Unavailable("down".to_owned()))
        ));
        assert!(!held_locked(false, None));
        assert!(!held_locked(
            false,
            Some(&CrmError::Denied("no".to_owned()))
        ));
        assert!(!held_locked(
            false,
            Some(&CrmError::Conflict("changed".to_owned()))
        ));
    }

    #[test]
    fn intent_store_reuses_same_fingerprint_until_forgotten() {
        let scope = "crm-test-intent-store";
        forget_intent(scope);
        assert_eq!(stored_intent(scope, "fp-1"), None);
        remember_intent(scope, "fp-1", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(
            stored_intent(scope, "fp-1").as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(stored_intent(scope, "fp-2"), None);
        forget_intent(scope);
        assert_eq!(stored_intent(scope, "fp-1"), None);
    }

    #[test]
    fn remounted_create_restores_held_intent_for_same_payload() {
        let found = identities(Some(true));
        let first =
            build_identity_account(&found, "business", "Acme Pty Ltd").expect("first build");
        let second =
            build_identity_account(&found, "business", "Acme Pty Ltd").expect("second build");
        let mut plain_first = first.clone();
        plain_first.intent = String::new();
        let mut plain_second = second.clone();
        plain_second.intent = String::new();
        let fingerprint = crate::port::identity_account_key(&plain_first);
        assert_eq!(fingerprint, crate::port::identity_account_key(&plain_second));
        forget_intent("crm-identity-account");
        remember_intent("crm-identity-account", &fingerprint, &first.intent);
        assert_eq!(
            stored_intent("crm-identity-account", &fingerprint).as_deref(),
            Some(first.intent.as_str())
        );
        let mut changed =
            build_identity_account(&found, "business", "Other Pty Ltd").expect("changed build");
        changed.intent = String::new();
        assert_ne!(fingerprint, crate::port::identity_account_key(&changed));
        forget_intent("crm-identity-account");
    }

    #[test]
    fn success_reload_forgets_stored_intents_for_activity_and_guest_link() {
        let scopes = [
            "crm-activity-change:activity-1",
            "crm-activity-reassign:activity-1",
            "crm-lead-guest-link:lead-1",
            "crm-activity-create:lead-1",
        ];
        for scope in scopes {
            forget_intent(scope);
            remember_intent(scope, "fp-1", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
            assert_eq!(
                stored_intent(scope, "fp-1").as_deref(),
                Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
            );
            forget_intent(scope);
            assert_eq!(stored_intent(scope, "fp-1"), None);
        }
    }

    #[test]
    fn activity_create_scopes_keep_held_intents_per_lead() {
        let first = "crm-activity-create:lead-1";
        let second = "crm-activity-create:lead-2";
        forget_intent(first);
        forget_intent(second);
        remember_intent(first, "fp-1", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        remember_intent(second, "fp-1", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        assert_eq!(
            stored_intent(first, "fp-1").as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(
            stored_intent(second, "fp-1").as_deref(),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
        forget_intent(first);
        assert_eq!(stored_intent(first, "fp-1"), None);
        assert_eq!(
            stored_intent(second, "fp-1").as_deref(),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
        forget_intent(second);
    }

    #[test]
    fn identity_link_builders_reject_versionless_records() {
        let mut found = identities(Some(true));
        found.accounts[0].version = None;
        assert_eq!(
            build_identity_link_finance(&found, "account-1", "customer-1", "Reviewed customer")
                .expect_err("versionless account"),
            IDENTITY_VERSIONS_BLOCKED
        );
        found.guest_links[0].version = Some(0);
        assert_eq!(
            build_identity_guest_sharing(&found, "guest-link-1", "revoked", "Review completed")
                .expect_err("versionless link"),
            IDENTITY_VERSIONS_BLOCKED
        );
    }

    fn stay(property_id: &str) -> GuestStay {
        GuestStay {
            guest_id: "guest-1".to_owned(),
            reservation_id: "reservation-1".to_owned(),
            reservation_state: Some("confirmed".to_owned()),
            stay_id: Some("stay-1".to_owned()),
            stay_state: Some("checked_out".to_owned()),
            arrival: Some("2026-11-01".to_owned()),
            departure: Some("2026-11-03".to_owned()),
            property_id: property_id.to_owned(),
        }
    }

    #[test]
    fn guest_history_block_gates_ungranted_and_unusable_links() {
        let found = identities(Some(true));
        let granted = &found.guest_links[0];
        assert_eq!(guest_history_block(granted), None);
        let mut revoked = granted.clone();
        revoked.sharing_state = "revoked".to_owned();
        assert_eq!(
            guest_history_block(&revoked).as_deref(),
            Some(HISTORY_SHARING_BLOCKED)
        );
        let mut unusable = granted.clone();
        unusable.contact_id = String::new();
        assert_eq!(
            guest_history_block(&unusable).as_deref(),
            Some(HISTORY_CONTACT_BLOCKED)
        );
        let mut both = granted.clone();
        both.sharing_state = "pending".to_owned();
        both.contact_id = "a\u{0001}b".to_owned();
        assert_eq!(
            guest_history_block(&both).as_deref(),
            Some(HISTORY_SHARING_BLOCKED)
        );
    }

    #[test]
    fn stay_rows_show_property_name_state_and_dates() {
        let found = identities(Some(true));
        let row = stay_row(&found, &stay("property-1"));
        assert_eq!(row.title, "Hotel One");
        assert_eq!(row.sub, "checked_out · Departure 2026-11-03");
        assert_eq!(row.amount, "2026-11-01");
        let unknown = stay_row(&found, &stay("property-9"));
        assert_eq!(unknown.title, "Hotel property");
        let mut bare = stay("property-1");
        bare.stay_state = None;
        bare.arrival = None;
        bare.departure = None;
        let bare_row = stay_row(&found, &bare);
        assert_eq!(bare_row.title, "Hotel One");
        assert_eq!(bare_row.sub, "confirmed");
        assert_eq!(bare_row.amount, "");
        let history = GuestHistory {
            contact_id: "contact-1".to_owned(),
            contact_name: "Ada Lovelace".to_owned(),
            account_id: "account-1".to_owned(),
            stays: vec![stay("property-1"), stay("property-9")],
            has_more: false,
        };
        let rows = guest_stay_rows(&found, &history);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].title, "Hotel property");
    }

    #[test]
    fn guest_history_state_matches_only_the_requested_contact() {
        let found = GuestHistory {
            contact_id: "contact-1".to_owned(),
            contact_name: "Ada Lovelace".to_owned(),
            account_id: "account-1".to_owned(),
            stays: Vec::new(),
            has_more: false,
        };
        let ready = Ok(Some(found.clone()));
        let (history, error) = guest_history_state(Some(&ready), "contact-1");
        assert_eq!(history, Some(found));
        assert_eq!(error, None);
        let (history, error) = guest_history_state(Some(&ready), "contact-2");
        assert_eq!(history, None);
        assert!(matches!(error, Some(CrmError::Unavailable(_))));
        let absent = Ok(None);
        let (history, error) = guest_history_state(Some(&absent), "contact-1");
        assert_eq!(history, None);
        assert_eq!(error, None);
        let failed = Err(CrmError::Denied("denied".to_owned()));
        let (history, error) = guest_history_state(Some(&failed), "contact-1");
        assert_eq!(history, None);
        assert_eq!(error, Some(CrmError::Denied("denied".to_owned())));
        let (history, error) = guest_history_state(None, "contact-1");
        assert_eq!(history, None);
        assert_eq!(error, None);
    }

    fn work_entry() -> WorkEntry {
        WorkEntry {
            id: "lead-1".to_owned(),
            kind: "crm_lead".to_owned(),
            title: "Lead · Deal".to_owned(),
            detail: "Brief".to_owned(),
            href: "/crm/lead-1".to_owned(),
            status: "open".to_owned(),
            updated_at: 100,
            queue: "todo".to_owned(),
            can_act: Some(true),
            action_kind: None,
            responsible_queue: "Owner Name".to_owned(),
            next_action: "Qualify customer needs or record disqualification".to_owned(),
            due_at: 1_700_000_000_000,
            blocker: None,
            relationships: vec!["assigned".to_owned()],
        }
    }

    #[test]
    fn work_labels_cover_queues_kinds_and_unknowns() {
        assert_eq!(work_queue_label("todo"), "To do");
        assert_eq!(work_queue_label("waiting"), "Waiting");
        assert_eq!(work_queue_label("completed"), "Completed");
        assert_eq!(work_queue_label("other"), "other");
        assert_eq!(work_kind_label("crm_lead"), "Lead");
        assert_eq!(work_kind_label("crm_activity"), "Activity");
        assert_eq!(work_kind_label("other"), "other");
    }

    #[test]
    fn work_rows_show_kind_status_queue_owner_next_blocker_and_due() {
        let mut blocked = work_entry();
        blocked.queue = "waiting".to_owned();
        blocked.blocker = Some("Assigned owner is no longer eligible".to_owned());
        let mut activity = work_entry();
        activity.id = "act-1".to_owned();
        activity.kind = "crm_activity".to_owned();
        activity.href = "/crm/lead-1#crm-activities".to_owned();
        activity.title = "CRM activity · Call".to_owned();
        activity.can_act = None;
        let rows = work_rows(&[work_entry(), blocked, activity]);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].id, "lead-1");
        assert_eq!(rows[0].title, "Lead · Deal");
        assert_eq!(
            rows[0].sub,
            "Brief · Lead · open · To do · Owner Name · Qualify customer needs or record disqualification"
        );
        assert_eq!(rows[0].amount, "2023-11-14");
        assert!(rows[1].sub.contains("Waiting"));
        assert!(rows[1].sub.ends_with("Assigned owner is no longer eligible"));
        assert_eq!(rows[2].title, "CRM activity · Call");
        assert!(rows[2].sub.contains("Activity"));
        let single = work_row(&work_entry());
        assert_eq!(single.amount, case_event_date(1_700_000_000_000));
    }

    #[test]
    fn activity_work_counts_split_queues() {
        let mut second = work_entry();
        second.id = "act-2".to_owned();
        second.kind = "crm_activity".to_owned();
        let mut waiting = work_entry();
        waiting.id = "act-3".to_owned();
        waiting.queue = "waiting".to_owned();
        let mut completed = work_entry();
        completed.id = "act-4".to_owned();
        completed.queue = "completed".to_owned();
        completed.status = "completed".to_owned();
        assert_eq!(
            activity_work_counts(&[work_entry(), second, waiting, completed]),
            (2, 1, 1)
        );
        assert_eq!(activity_work_counts(&[]), (0, 0, 0));
    }

    #[test]
    fn work_queue_filter_accepts_server_queues_only() {
        assert_eq!(build_work_queue_filter(" all ").unwrap(), "all");
        assert_eq!(build_work_queue_filter("todo").unwrap(), "todo");
        assert_eq!(build_work_queue_filter("waiting").unwrap(), "waiting");
        assert_eq!(build_work_queue_filter("completed").unwrap(), "completed");
        assert!(build_work_queue_filter("").is_err());
        assert!(build_work_queue_filter("open").is_err());
        assert!(build_work_queue_filter("TODO").is_err());
    }

    #[test]
    fn work_entries_for_queue_filters_without_reordering() {
        let mut waiting = work_entry();
        waiting.id = "lead-2".to_owned();
        waiting.queue = "waiting".to_owned();
        let mut activity = work_entry();
        activity.id = "act-1".to_owned();
        activity.kind = "crm_activity".to_owned();
        let entries = vec![work_entry(), waiting, activity];
        let todo = work_entries_for_queue(&entries, "todo");
        assert_eq!(todo.len(), 2);
        assert_eq!(todo[0].id, "lead-1");
        assert_eq!(todo[1].id, "act-1");
        assert_eq!(work_entries_for_queue(&entries, "all").len(), 3);
        assert_eq!(work_entries_for_queue(&entries, "completed").len(), 0);
    }

    #[test]
    fn work_can_review_matches_server_can_act_and_queue() {
        assert!(work_can_review(&work_entry()));
        let mut activity = work_entry();
        activity.kind = "crm_activity".to_owned();
        activity.can_act = None;
        assert!(work_can_review(&activity));
        let mut drained = work_entry();
        drained.can_act = Some(false);
        assert!(!work_can_review(&drained));
        let mut waiting = work_entry();
        waiting.queue = "waiting".to_owned();
        waiting.can_act = Some(false);
        assert!(!work_can_review(&waiting));
        let mut completed = work_entry();
        completed.queue = "completed".to_owned();
        completed.status = "won".to_owned();
        assert!(!work_can_review(&completed));
        let mut won = work_entry();
        won.status = "won".to_owned();
        assert!(!work_can_review(&won));
    }

    #[test]
    fn work_review_block_names_denied_completed_and_waiting() {
        assert_eq!(work_review_block(&work_entry()), None);
        let mut drained = work_entry();
        drained.can_act = Some(false);
        let block = work_review_block(&drained).unwrap();
        assert!(block.contains("cannot act"));
        assert!(block.contains("to do"));
        let mut completed = work_entry();
        completed.queue = "completed".to_owned();
        completed.status = "completed".to_owned();
        assert!(work_review_block(&completed)
            .unwrap()
            .contains("completed"));
        let mut waiting = work_entry();
        waiting.queue = "waiting".to_owned();
        waiting.can_act = None;
        assert!(work_review_block(&waiting).unwrap().contains("responsible owner"));
    }

    fn calendar_fact() -> CalendarLeadFact {
        CalendarLeadFact {
            id: "lead-1".to_owned(),
            title: "Deal".to_owned(),
            due_date: "2026-01-15".to_owned(),
            status: "discovery".to_owned(),
            version: 3,
            branch_id: "branch-9".to_owned(),
            department_id: None,
            owner_name: Some("Owner Name".to_owned()),
        }
    }

    #[test]
    fn calendar_builder_trims_and_caps_limit() {
        let scopes = vec![" company-1 ".to_owned()];
        let query = build_calendar_query(
            " company-1 ",
            " user-1 ",
            &scopes,
            " ",
            "",
            "",
            "2026-01-01",
            "2026-02-01",
            "mine",
            " lead ",
        )
        .expect("calendar query");
        assert_eq!(query.company_id, "company-1");
        assert_eq!(query.user_id, "user-1");
        assert_eq!(query.scope_ids, ["company-1"]);
        assert_eq!(query.branch_id, None);
        assert_eq!(query.department_id, None);
        assert_eq!(query.person_id, None);
        assert_eq!(query.search, "lead");
        assert_eq!(query.limit, CALENDAR_LIMIT);
        assert_eq!(CALENDAR_LIMIT, 200);
    }

    #[test]
    fn calendar_builder_gates_company_user_and_scopes() {
        let scopes = vec!["company-1".to_owned()];
        let no_company = build_calendar_query(
            " ",
            "user-1",
            &scopes,
            "",
            "",
            "",
            "2026-01-01",
            "2026-02-01",
            "mine",
            "",
        )
        .expect_err("company gate");
        assert!(no_company.contains("company scope"));
        let no_user = build_calendar_query(
            "company-1",
            "",
            &scopes,
            "",
            "",
            "",
            "2026-01-01",
            "2026-02-01",
            "mine",
            "",
        )
        .expect_err("user gate");
        assert!(no_user.contains("user is not known"));
        let no_scopes = build_calendar_query(
            "company-1",
            "user-1",
            &[],
            "",
            "",
            "",
            "2026-01-01",
            "2026-02-01",
            "mine",
            "",
        )
        .expect_err("scope gate");
        assert!(no_scopes.contains("No calendar scope"));
        let bad_scope = vec!["a\u{0001}".to_owned()];
        let control_scope = build_calendar_query(
            "company-1",
            "user-1",
            &bad_scope,
            "",
            "",
            "",
            "2026-01-01",
            "2026-02-01",
            "mine",
            "",
        )
        .expect_err("scope bound");
        assert!(control_scope.contains("No calendar scope"));
    }

    #[test]
    fn calendar_builder_gates_window_mode_and_filters() {
        let scopes = vec!["company-1".to_owned()];
        let bad_date = build_calendar_query(
            "company-1",
            "user-1",
            &scopes,
            "",
            "",
            "",
            "2026-02-30",
            "2026-03-01",
            "mine",
            "",
        )
        .expect_err("date gate");
        assert!(bad_date.contains("valid start and end date"));
        let reversed = build_calendar_query(
            "company-1",
            "user-1",
            &scopes,
            "",
            "",
            "",
            "2026-02-01",
            "2026-01-01",
            "mine",
            "",
        )
        .expect_err("window gate");
        assert!(reversed.contains("must follow the start"));
        let same_day = build_calendar_query(
            "company-1",
            "user-1",
            &scopes,
            "",
            "",
            "",
            "2026-01-01",
            "2026-01-01",
            "team",
            "",
        )
        .expect_err("same day gate");
        assert!(same_day.contains("must follow the start"));
        let bad_mode = build_calendar_query(
            "company-1",
            "user-1",
            &scopes,
            "",
            "",
            "",
            "2026-01-01",
            "2026-02-01",
            "all",
            "",
        )
        .expect_err("mode gate");
        assert!(bad_mode.contains("Mine or Team"));
        let bad_branch = build_calendar_query(
            "company-1",
            "user-1",
            &scopes,
            "a\u{0001}",
            "",
            "",
            "2026-01-01",
            "2026-02-01",
            "mine",
            "",
        )
        .expect_err("filter gate");
        assert!(bad_branch.contains("filters is not valid"));
        let long_search = "x".repeat(2_001);
        let bad_search = build_calendar_query(
            "company-1",
            "user-1",
            &scopes,
            "",
            "",
            "",
            "2026-01-01",
            "2026-02-01",
            "mine",
            &long_search,
        )
        .expect_err("search gate");
        assert!(bad_search.contains("2,000 characters"));
    }

    #[test]
    fn calendar_row_shows_status_owner_and_due_without_ids() {
        let row = calendar_row(&calendar_fact());
        assert_eq!(row.id, "lead-1");
        assert_eq!(row.title, "Deal");
        assert_eq!(row.sub, "Discovery · Owner Name");
        assert_eq!(row.amount, "2026-01-15");
        assert!(!row.sub.contains("branch-9"));
        let mut bare = calendar_fact();
        bare.status = "open".to_owned();
        bare.owner_name = None;
        let rows = calendar_rows(&[calendar_fact(), bare]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].sub, "open");
        assert_eq!(calendar_mode_label("mine"), "Mine");
        assert_eq!(calendar_mode_label("team"), "Team");
        assert_eq!(calendar_mode_label("all"), "all");
    }

    #[test]
    fn opportunity_counts_builder_parses_trims_dedupes_and_scopes() {
        let query = build_opportunity_counts_query(
            " company-1 ",
            " branch-1 ",
            "",
            "customer-1, customer-2 ,customer-1",
        )
        .expect("counts query");
        assert_eq!(query.company_id, "company-1");
        assert_eq!(query.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(query.department_id, None);
        assert_eq!(query.customer_ids, ["customer-1", "customer-2"]);
        let scoped = build_opportunity_counts_query("company-1", "", " dept-1 ", "customer-1")
            .expect("scoped counts query");
        assert_eq!(scoped.branch_id, None);
        assert_eq!(scoped.department_id.as_deref(), Some("dept-1"));
    }

    #[test]
    fn opportunity_counts_builder_rejects_bad_inputs() {
        let bad_company =
            build_opportunity_counts_query("", "", "", "customer-1").expect_err("company gate");
        assert!(bad_company.contains("company scope"));
        let empty = build_opportunity_counts_query("company-1", "", "", " ").expect_err("empty");
        assert!(empty.contains("at least one customer"));
        let gap =
            build_opportunity_counts_query("company-1", "", "", "customer-1,,customer-2")
                .expect_err("gap gate");
        assert!(gap.contains("empty entries"));
        let control =
            build_opportunity_counts_query("company-1", "", "", "a\u{0001}b").expect_err("control");
        assert!(control.contains("customer ids is not valid"));
        let bad_branch =
            build_opportunity_counts_query("company-1", "a\u{0001}", "", "customer-1")
                .expect_err("branch gate");
        assert!(bad_branch.contains("filters is not valid"));
        let many = (0..1_025)
            .map(|index| format!("customer-{index}"))
            .collect::<Vec<_>>()
            .join(",");
        let too_many =
            build_opportunity_counts_query("company-1", "", "", &many).expect_err("count gate");
        assert!(too_many.contains("1,024"));
        let long = (0..42)
            .map(|index| format!("{}-{index}", "x".repeat(195)))
            .collect::<Vec<_>>()
            .join(",");
        let too_long =
            build_opportunity_counts_query("company-1", "", "", &long).expect_err("length gate");
        assert!(too_long.contains("too long"));
    }

    #[test]
    fn open_opportunities_builder_gates_customer_scope_and_filters() {
        let query =
            build_open_opportunities_query("company-1", "", "dept-1", " customer-1 ").expect("open query");
        assert_eq!(query.company_id, "company-1");
        assert_eq!(query.branch_id, None);
        assert_eq!(query.department_id.as_deref(), Some("dept-1"));
        assert_eq!(query.customer_id, "customer-1");
        let bad_customer =
            build_open_opportunities_query("company-1", "", "", " ").expect_err("customer gate");
        assert!(bad_customer.contains("one valid customer"));
        let bad_company =
            build_open_opportunities_query("", "", "", "customer-1").expect_err("company gate");
        assert!(bad_company.contains("company scope"));
        let bad_department =
            build_open_opportunities_query("company-1", "", "a\nb", "customer-1")
                .expect_err("department gate");
        assert!(bad_department.contains("filters is not valid"));
    }

    #[test]
    fn opportunity_count_rows_zero_fill_in_requested_order() {
        let query =
            build_opportunity_counts_query("company-1", "", "", "customer-1,customer-2,customer-3")
                .expect("counts query");
        let rows = opportunity_count_rows(
            &query,
            &[OpportunityCount {
                customer_id: "customer-2".to_owned(),
                count: 3,
            }],
        );
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].id, "customer-1");
        assert_eq!(rows[0].title, "Open opportunities");
        assert_eq!(rows[0].sub, "Customer 1");
        assert_eq!(rows[0].amount, "0");
        assert_eq!(rows[1].sub, "Customer 2");
        assert_eq!(rows[1].amount, "3");
        assert_eq!(rows[2].amount, "0");
        let single = opportunity_count_row(&OpportunityCount {
            customer_id: "customer-9".to_owned(),
            count: 7,
        });
        assert_eq!(single.id, "customer-9");
        assert_eq!(single.amount, "7");
    }

    #[test]
    fn opportunities_tab_and_stages_cover_progression() {
        assert_eq!(
            build_home_tab("opportunities").expect("opportunities tab"),
            "opportunities"
        );
        assert_eq!(home_tab_label("opportunities"), "Opportunities");
        assert_eq!(
            OPPORTUNITY_STAGES,
            ["discovery", "proposal", "negotiation", "won", "lost"]
        );
    }

    #[test]
    fn forecast_totals_group_by_currency_sorted_and_skip_missing() {
        let mut second = sample_lead("lead-2");
        second.expected_minor = Some(50_000);
        let mut usd = sample_lead("lead-3");
        usd.currency = "USD".to_owned();
        usd.expected_minor = Some(10_000);
        let mut unpriced = sample_lead("lead-4");
        unpriced.expected_minor = None;
        let leads = vec![sample_lead("lead-1"), second, usd, unpriced];
        assert_eq!(
            forecast_totals(&leads),
            vec![
                ("THB".to_owned(), 300_000),
                ("USD".to_owned(), 10_000)
            ]
        );
        assert_eq!(forecast_line(&leads), "3,000.00 THB · 100.00 USD");
        assert_eq!(forecast_line(&[]), "No expected value yet");
    }

    #[test]
    fn forecast_totals_keep_i64_boundary_sums_lossless_and_signed() {
        let mut max_first = sample_lead("lead-max-1");
        max_first.expected_minor = Some(i64::MAX);
        let mut max_second = sample_lead("lead-max-2");
        max_second.expected_minor = Some(i64::MAX);
        let mut min_first = sample_lead("lead-min-1");
        min_first.expected_minor = Some(i64::MIN);
        let mut min_second = sample_lead("lead-min-2");
        min_second.expected_minor = Some(i64::MIN);
        assert_eq!(
            forecast_totals(&[max_first.clone(), max_second.clone()]),
            vec![("THB".to_owned(), 18_446_744_073_709_551_614_i128)]
        );
        assert_eq!(
            forecast_line(&[max_first, max_second]),
            "184,467,440,737,095,516.14 THB"
        );
        assert_eq!(
            forecast_totals(&[min_first.clone(), min_second.clone()]),
            vec![("THB".to_owned(), -18_446_744_073_709_551_616_i128)]
        );
        assert_eq!(
            forecast_line(&[min_first, min_second]),
            "-184,467,440,737,095,516.16 THB"
        );
    }

    #[test]
    fn opportunity_stage_leads_keep_only_the_named_stage() {
        let mut proposal = sample_lead("lead-2");
        proposal.state = "proposal".to_owned();
        let page = LeadPage {
            items: vec![sample_lead("lead-1"), proposal],
            next_cursor: None,
        };
        let found = opportunity_stage_leads(&page, "proposal");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "lead-2");
        assert!(opportunity_stage_leads(&page, "won").is_empty());
    }

    fn open_opportunity() -> OpenOpportunity {
        OpenOpportunity {
            id: "lead-1".to_owned(),
            title: "Deal".to_owned(),
            due_date: "2026-01-15".to_owned(),
            stage: "negotiation".to_owned(),
            close_date: "2026-02-01".to_owned(),
            expected_minor: 125_000,
            currency: "THB".to_owned(),
        }
    }

    #[test]
    fn open_opportunity_rows_show_stage_due_and_money() {
        let row = open_opportunity_row(&open_opportunity());
        assert_eq!(row.id, "lead-1");
        assert_eq!(row.title, "Deal");
        assert_eq!(row.sub, "Negotiation · 2026-01-15");
        assert_eq!(row.amount, "1,250.00 THB");
        let mut bare = open_opportunity();
        bare.stage = "custom_stage".to_owned();
        let rows = open_opportunity_rows(&[open_opportunity(), bare]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].sub, "custom_stage · 2026-01-15");
    }

    fn marketing_touch() -> MarketingTouch {
        MarketingTouch {
            campaign_id: Some("camp-1".to_owned()),
            source: "form".to_owned(),
            leads: 2,
            wins: 1,
            cost_minor: Some(100_000),
            recognized_minor: 150_000,
            roi: Some(0.5),
            roi_reason: None,
            candidate_ids: vec!["cand-1".to_owned(), "cand-2".to_owned()],
            lead_ids: vec!["lead-1".to_owned(), "lead-2".to_owned()],
        }
    }

    fn marketing_view(unattributed: Option<i64>) -> MarketingReportView {
        MarketingReportView {
            from: "2026-01-01".to_owned(),
            to: "2026-01-31".to_owned(),
            branch_id: None,
            property_id: None,
            campaign_id: None,
            owner_id: None,
            metrics: Vec::new(),
            definitions: Vec::new(),
            first_touch: vec![marketing_touch()],
            last_touch: Vec::new(),
            unattributed,
            unattributed_candidate_ids: Vec::new(),
        }
    }

    #[test]
    fn marketing_touch_rows_show_source_counts_cost_roi_and_money() {
        let row = marketing_touch_row(&marketing_touch());
        assert_eq!(row.id, "camp-1");
        assert_eq!(row.title, "camp-1");
        assert_eq!(
            row.sub,
            "form · 2 leads · 1 won · Cost 1,000.00 THB · ROI 50.0%"
        );
        assert_eq!(row.amount, "1,500.00 THB");
        assert_eq!(marketing_touch_title(&marketing_touch()), "camp-1");
        let mut bare = marketing_touch();
        bare.campaign_id = None;
        bare.source = "No evidence".to_owned();
        bare.cost_minor = None;
        bare.roi = None;
        bare.roi_reason = Some("No campaign touch evidence.".to_owned());
        bare.recognized_minor = 0;
        let rows = marketing_touch_rows(&[marketing_touch(), bare]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].id, "");
        assert_eq!(rows[1].title, "No campaign touch");
        assert_eq!(
            rows[1].sub,
            "No evidence · 2 leads · 1 won · No campaign touch evidence."
        );
        assert_eq!(rows[1].amount, "0.00 THB");
    }

    #[test]
    fn marketing_unattributed_text_covers_count_and_restricted() {
        assert_eq!(
            marketing_unattributed_text(&marketing_view(Some(3))),
            "3 unattributed leads"
        );
        assert_eq!(
            marketing_unattributed_text(&marketing_view(None)),
            "Unattributed leads unavailable"
        );
        let view = marketing_view(Some(3));
        assert!(marketing_report_rows(&view).is_empty());
        assert_eq!(marketing_touch_rows(&view.first_touch).len(), 1);
    }

    #[test]
    fn marketing_touch_drilldown_caps_leads_and_candidates_at_first_hundred() {
        let touch = marketing_touch();
        assert_eq!(
            marketing_touch_lead_ids(&touch),
            vec!["lead-1".to_owned(), "lead-2".to_owned()]
        );
        assert_eq!(
            marketing_touch_candidate_ids(&touch),
            vec!["cand-1".to_owned(), "cand-2".to_owned()]
        );
        let mut many = marketing_touch();
        many.lead_ids = (0..101).map(|index| format!("lead-{index}")).collect();
        many.candidate_ids = (0..101).map(|index| format!("cand-{index}")).collect();
        let leads = marketing_touch_lead_ids(&many);
        assert_eq!(leads.len(), REPORT_DRILLDOWN_LIMIT);
        assert_eq!(leads[0], "lead-0");
        assert_eq!(leads[99], "lead-99");
        let candidates = marketing_touch_candidate_ids(&many);
        assert_eq!(candidates.len(), REPORT_DRILLDOWN_LIMIT);
        assert_eq!(candidates[99], "cand-99");
    }

    #[test]
    fn marketing_unattributed_ids_cap_at_first_hundred() {
        let mut view = marketing_view(Some(101));
        view.unattributed_candidate_ids = (0..101)
            .map(|index| format!("cand-{index}"))
            .collect();
        let ids = marketing_unattributed_ids(&view);
        assert_eq!(ids.len(), REPORT_DRILLDOWN_LIMIT);
        assert_eq!(ids[99], "cand-99");
        assert!(marketing_unattributed_ids(&marketing_view(Some(0))).is_empty());
    }

    #[test]
    fn marketing_candidate_href_is_canonical_and_encodes_the_segment() {
        assert_eq!(
            marketing_candidate_href("acme", "cand-1"),
            "/holdings/acme/customers-sales/sales/pipeline/cand-1"
        );
        assert_eq!(
            marketing_candidate_href("acme", "cand 1/x?y"),
            "/holdings/acme/customers-sales/sales/pipeline/cand%201%2Fx%3Fy"
        );
        assert_eq!(
            marketing_candidate_href("acme", "café"),
            "/holdings/acme/customers-sales/sales/pipeline/caf%C3%A9"
        );
    }

    #[test]
    fn marketing_report_candidate_href_jumps_to_scoped_engagement_record() {
        assert_eq!(
            marketing_report_candidate_href("acme", "cand-1").as_deref(),
            Some("/holdings/acme/customers-sales/sales/pipeline/cand-1")
        );
        assert_eq!(marketing_report_candidate_href("Acme", "cand-1"), None);
        assert_eq!(marketing_report_candidate_href("", "cand-1"), None);
        assert_eq!(marketing_report_candidate_href("acme", ""), None);
        assert_eq!(marketing_report_candidate_href("acme", "cand\n1"), None);
        assert_eq!(marketing_report_candidate_href("acme", "cand 1"), None);
        assert_eq!(marketing_report_candidate_href("acme", "cand/1"), None);
        assert_eq!(marketing_report_candidate_href("acme", "cand%201"), None);
        assert_eq!(marketing_report_candidate_href("acme", ".."), None);
        assert_eq!(marketing_report_candidate_href("acme", "café"), None);
        assert_eq!(
            marketing_report_candidate_href("acme", &"c".repeat(100)).map(|href| href.len()),
            Some("/holdings/acme/customers-sales/sales/pipeline/".len() + 100)
        );
        assert_eq!(marketing_report_candidate_href("acme", &"c".repeat(101)), None);
    }

    fn attachment_account_policy() -> AttachmentAccountPolicy {
        AttachmentAccountPolicy {
            company_id: "company-1".to_owned(),
            version: 3,
        }
    }

    fn attachment_opportunity_policy(
        owner_id: &str,
        eligible: bool,
        department_id: Option<&str>,
    ) -> AttachmentOpportunityPolicy {
        AttachmentOpportunityPolicy {
            company_id: "company-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            department_id: department_id.map(str::to_owned),
            owner_id: owner_id.to_owned(),
            version: 2,
            owner_eligible: eligible,
        }
    }

    #[test]
    fn attachment_builders_gate_company_user_target_and_filters() {
        let query = build_attachment_account_query(
            " company-1 ",
            " user-1 ",
            " account-1 ",
            " branch-1 ",
            " ",
        )
        .expect("account query");
        assert_eq!(
            query,
            AttachmentAccountQuery {
                target_id: "account-1".to_owned(),
                company_id: "company-1".to_owned(),
                branch_id: Some("branch-1".to_owned()),
                user_id: "user-1".to_owned(),
                department_id: None,
            }
        );
        assert_eq!(
            build_attachment_account_query("", "user-1", "account-1", "", "").expect_err("company"),
            "Your company scope is not known yet — reload the workspace before checking file access."
        );
        assert_eq!(
            build_attachment_account_query("company-1", " ", "account-1", "", "")
                .expect_err("user"),
            "Your user is not known yet — sign in again before checking file access."
        );
        assert_eq!(
            build_attachment_account_query("company-1", "user-1", "", "", "").expect_err("target"),
            "Enter one valid CRM account to check its file access."
        );
        assert_eq!(
            build_attachment_opportunity_query("company-1", "opportunity\u{0001}", "", "")
                .expect_err("opportunity target"),
            "Enter one valid opportunity to check its file access."
        );
        assert_eq!(
            build_attachment_opportunity_query("company-1", "opportunity-1", "branch\u{0001}", "")
                .expect_err("branch filter"),
            "One of the file-access filters is not valid."
        );
        let opportunity = build_attachment_opportunity_query("company-1", "opportunity-1", "", "")
            .expect("opportunity query");
        assert_eq!(
            opportunity,
            AttachmentOpportunityQuery {
                target_id: "opportunity-1".to_owned(),
                company_id: "company-1".to_owned(),
                branch_id: None,
                department_id: None,
            }
        );
    }

    #[test]
    fn attachment_blocks_match_files_scope_rules() {
        assert_eq!(
            attachment_account_block(None).expect("account absent"),
            "CRM account not found in this Sales scope — files cannot be attached to it here."
        );
        assert_eq!(attachment_account_block(Some(&attachment_account_policy())), None);
        assert_eq!(
            attachment_opportunity_block(None, "user-1").expect("opportunity absent"),
            "Opportunity not found in this Sales scope — files cannot be attached to it here."
        );
        let eligible_owner = attachment_opportunity_policy("user-1", true, None);
        let unknown_user =
            "Your user is not known yet — sign in again before checking file access.";
        for user_id in ["", " ", "user\u{0001}"] {
            assert_eq!(
                attachment_opportunity_block(Some(&eligible_owner), user_id)
                    .expect("unknown user"),
                unknown_user
            );
        }
        assert_eq!(attachment_opportunity_block(Some(&eligible_owner), "user-1"), None);
        assert_eq!(
            attachment_opportunity_block(Some(&eligible_owner), " user-1 "), None
        );
        let read_only = "Only the current eligible salesperson can manage opportunity files — files for this opportunity are read-only here.";
        assert_eq!(
            attachment_opportunity_block(Some(&eligible_owner), "other-1").expect("other owner"),
            read_only
        );
        let ineligible_owner = attachment_opportunity_policy("user-1", false, None);
        assert_eq!(
            attachment_opportunity_block(Some(&ineligible_owner), "user-1")
                .expect("ineligible owner"),
            read_only
        );
    }

    #[test]
    fn attachment_rows_show_scope_and_owner_state() {
        let account_query = build_attachment_account_query(
            "company-1",
            "user-1",
            "account-1",
            "branch-1",
            "dept-1",
        )
        .expect("account query");
        let row = attachment_account_row(&account_query, &attachment_account_policy());
        assert_eq!(row.id, "account-1");
        assert_eq!(row.title, "Account file access");
        assert_eq!(row.sub, "In your Sales scope · version 3");
        assert_eq!(row.amount, "");
        let opportunity_query =
            build_attachment_opportunity_query("company-1", "opportunity-1", "branch-1", "dept-1")
                .expect("opportunity query");
        let eligible = attachment_opportunity_policy("owner-1", true, Some("dept-1"));
        let row = attachment_opportunity_row(&opportunity_query, &eligible);
        assert_eq!(row.id, "opportunity-1");
        assert_eq!(row.title, "Opportunity file access");
        assert_eq!(
            row.sub,
            "branch-1 · dept-1 · Owner eligible · version 2"
        );
        let ineligible = attachment_opportunity_policy("owner-1", false, None);
        let row = attachment_opportunity_row(&opportunity_query, &ineligible);
        assert_eq!(row.sub, "branch-1 · Owner not eligible · version 2");
    }

    fn lead_guest_ctx(
        can_manage: Option<bool>,
        contact_id: Option<&str>,
        candidates: Vec<LeadGuestCandidate>,
    ) -> LeadGuestContext {
        LeadGuestContext {
            lead_id: "lead-1".to_owned(),
            contact_id: contact_id.map(str::to_owned),
            can_manage,
            candidates,
        }
    }

    fn guest_candidate() -> LeadGuestCandidate {
        LeadGuestCandidate {
            id: "guest-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            property_id: "property-1".to_owned(),
            property_name: "Hotel One".to_owned(),
        }
    }

    #[test]
    fn lead_guest_link_block_gates_role_contact_and_candidates() {
        let ready = lead_guest_ctx(Some(true), Some("contact-1"), vec![guest_candidate()]);
        assert_eq!(lead_guest_link_block(&ready), None);
        let denied = lead_guest_ctx(Some(false), Some("contact-1"), vec![guest_candidate()]);
        assert_eq!(
            lead_guest_link_block(&denied).as_deref(),
            Some(LEAD_GUEST_MANAGER_BLOCKED)
        );
        let unknown = lead_guest_ctx(None, Some("contact-1"), vec![guest_candidate()]);
        assert_eq!(
            lead_guest_link_block(&unknown).as_deref(),
            Some(LEAD_GUEST_UNKNOWN_BLOCKED)
        );
        let no_contact = lead_guest_ctx(Some(true), None, vec![guest_candidate()]);
        assert_eq!(
            lead_guest_link_block(&no_contact).as_deref(),
            Some(LEAD_GUEST_CONTACT_BLOCKED)
        );
        let no_candidates = lead_guest_ctx(Some(true), Some("contact-1"), vec![]);
        assert_eq!(
            lead_guest_link_block(&no_candidates).as_deref(),
            Some(LEAD_GUEST_CANDIDATES_BLOCKED)
        );
    }

    #[test]
    fn lead_guest_link_builder_uses_candidate_property_and_gates_fields() {
        let ready = lead_guest_ctx(Some(true), Some("contact-1"), vec![guest_candidate()]);
        let link = build_lead_guest_link(&ready, " guest-1 ", "Confirmed stay reviewed", "")
            .expect("guest link");
        assert_eq!(link.contact_id, "contact-1");
        assert_eq!(link.guest_id, "guest-1");
        assert_eq!(link.property_id, "property-1");
        assert_eq!(link.evidence, "Confirmed stay reviewed");
        assert_eq!(link.sharing_evidence, None);
        assert_eq!(link.intent.len(), 32);
        let shared =
            build_lead_guest_link(&ready, "guest-1", "Confirmed stay reviewed", "Guest consented")
                .expect("shared guest link");
        assert_eq!(shared.sharing_evidence.as_deref(), Some("Guest consented"));
        assert_eq!(
            build_lead_guest_link(&ready, "guest-9", "Confirmed stay reviewed", ""),
            Err("Choose a PMS guest from the list.".to_owned())
        );
        assert!(build_lead_guest_link(&ready, "guest-1", "ab", "").is_err());
        assert!(build_lead_guest_link(&ready, "guest-1", "Confirmed stay reviewed", "ab").is_err());
        let denied = lead_guest_ctx(Some(false), Some("contact-1"), vec![guest_candidate()]);
        assert_eq!(
            build_lead_guest_link(&denied, "guest-1", "Confirmed stay reviewed", ""),
            Err(LEAD_GUEST_MANAGER_BLOCKED.to_owned())
        );
    }

    #[test]
    fn guest_candidate_label_shows_name_and_property() {
        assert_eq!(guest_candidate_label(&guest_candidate()), "Ada Lovelace · Hotel One");
        let unnamed = LeadGuestCandidate {
            id: "guest-2".to_owned(),
            name: String::new(),
            property_id: "property-2".to_owned(),
            property_name: String::new(),
        };
        assert_eq!(guest_candidate_label(&unnamed), "guest-2");
    }

    #[test]
    fn crm_redirect_routes_to_pipeline_without_dates() {
        assert_eq!(crm_redirect_view("", ""), CRM_PIPELINE_VIEW);
        assert_eq!(crm_redirect_view("  ", ""), CRM_PIPELINE_VIEW);
        assert_eq!(crm_redirect_label(CRM_PIPELINE_VIEW), "Pipeline");
        assert_eq!(
            crm_redirect_href("/holdings/acme", &[]),
            "/holdings/acme/sales?view=pipeline"
        );
        assert_eq!(
            crm_redirect_href("/holdings/acme/", &[("q".to_owned(), "som chai".to_owned())]),
            "/holdings/acme/sales?q=som+chai&view=pipeline"
        );
    }

    #[test]
    fn crm_redirect_routes_to_reports_with_dates_and_preserves_query() {
        assert_eq!(crm_redirect_view("2026-01-01", ""), CRM_REPORTS_VIEW);
        assert_eq!(crm_redirect_view("", "2026-01-31"), CRM_REPORTS_VIEW);
        assert_eq!(crm_redirect_label(CRM_REPORTS_VIEW), "Reports");
        assert_eq!(
            crm_redirect_href(
                "/holdings/acme",
                &[
                    ("from".to_owned(), "2026-01-01".to_owned()),
                    ("to".to_owned(), "2026-01-31".to_owned()),
                ],
            ),
            "/holdings/acme/sales?from=2026-01-01&to=2026-01-31&view=reports"
        );
        assert_eq!(
            crm_redirect_href(
                "/holdings/acme",
                &[("view".to_owned(), "today".to_owned()), ("stage".to_owned(), "a&b".to_owned())],
            ),
            "/holdings/acme/sales?view=pipeline&stage=a%26b"
        );
    }

    #[test]
    fn report_drilldown_caps_at_first_hundred_ids() {
        let mut metric = ReportMetric {
            id: "leads".to_owned(),
            label: "Leads received".to_owned(),
            value: ReportValue::Int(150),
            unit: "count".to_owned(),
            formula: "count leads".to_owned(),
            source: "crm".to_owned(),
            drilldown: Vec::new(),
        };
        metric.drilldown = (0..150).map(|index| format!("lead-{index}")).collect();
        let ids = report_drilldown_ids(&metric);
        assert_eq!(ids.len(), 100);
        assert_eq!(ids[0], "lead-0");
        assert_eq!(ids[99], "lead-99");
        let row = report_row(&metric);
        assert!(row.sub.contains("150 records"), "row sub: {}", row.sub);
        assert!(row.sub.contains("lead-99"), "row sub: {}", row.sub);
        assert!(!row.sub.contains("lead-100"), "row sub: {}", row.sub);
        let mut item = ReportBreak {
            name: "qualify".to_owned(),
            count: 3,
            lead_ids: vec!["lead-1".to_owned()],
        };
        assert_eq!(break_drilldown_ids(&item), vec!["lead-1".to_owned()]);
        item.lead_ids = (0..101).map(|index| format!("lead-{index}")).collect();
        assert_eq!(break_drilldown_ids(&item).len(), 100);
        assert!(report_break_row(&item).sub.contains("101 leads"));
    }

    #[test]
    fn purchase_helpers_mirror_legacy_purpose_table() {
        let open = PurchaseContext::default();
        assert_eq!(capture_purchase_block(None, true), None);
        assert_eq!(capture_purchase_block(Some(&open), true), None);
        assert_eq!(lead_purchase_block(Some(&open), "qualify"), None);
        assert_eq!(lead_purchase_block(Some(&open), "disqualify"), None);
        assert_eq!(opportunity_purchase_block(Some(&open), "win-pms"), None);
        assert_eq!(identity_purchase_block(Some(&open), "link-guest"), None);
        assert_eq!(guest_sharing_purchase_block(Some(&open), true), None);
        assert_eq!(guest_link_purchase_block(Some(&open)), None);
        let no_new = PurchaseContext {
            controls: Some(PurchaseControls {
                new_work: false,
                settle_existing: true,
                history: true,
                revision: "r".to_owned(),
            }),
            references: None,
        };
        assert_eq!(
            capture_purchase_block(Some(&no_new), false).as_deref(),
            Some(PURCHASE_BLOCKED_TEXT)
        );
        assert_eq!(
            lead_purchase_block(Some(&no_new), "qualify").as_deref(),
            Some(PURCHASE_BLOCKED_TEXT)
        );
        assert_eq!(lead_purchase_block(Some(&no_new), "disqualify"), None);
        assert_eq!(opportunity_purchase_block(Some(&no_new), "reopen"), Some(PURCHASE_BLOCKED_TEXT.to_owned()));
        assert_eq!(opportunity_purchase_block(Some(&no_new), "win"), None);
        assert_eq!(identity_purchase_block(Some(&no_new), "link-finance"), None);
        assert_eq!(
            identity_purchase_block(Some(&no_new), "create-account").as_deref(),
            Some(PURCHASE_BLOCKED_TEXT)
        );
        let no_settle = PurchaseContext {
            controls: Some(PurchaseControls {
                new_work: true,
                settle_existing: false,
                history: true,
                revision: "r".to_owned(),
            }),
            references: None,
        };
        assert_eq!(lead_purchase_block(Some(&no_settle), "qualify"), None);
        assert!(lead_purchase_block(Some(&no_settle), "disqualify").is_some());
        assert!(activity_purchase_block(Some(&no_settle), "complete").is_some());
        assert_eq!(activity_purchase_block(Some(&no_settle), "create"), None);
        assert!(opportunity_purchase_block(Some(&no_settle), "lose").is_some());
        assert_eq!(opportunity_purchase_block(Some(&no_settle), "reopen"), None);
    }

    #[test]
    fn purchase_helpers_check_hotel_and_marketing_references() {
        let hotel_denied = PurchaseContext {
            controls: Some(PurchaseControls {
                new_work: true,
                settle_existing: true,
                history: true,
                revision: "r".to_owned(),
            }),
            references: Some(ReferencePurchases {
                marketing: PurchaseControls {
                    new_work: true,
                    settle_existing: true,
                    history: true,
                    revision: "m".to_owned(),
                },
                hotel: PurchaseControls {
                    new_work: false,
                    settle_existing: false,
                    history: false,
                    revision: "h".to_owned(),
                },
            }),
        };
        assert!(opportunity_purchase_block(Some(&hotel_denied), "win-pms").is_some());
        assert_eq!(opportunity_purchase_block(Some(&hotel_denied), "win"), None);
        assert!(identity_purchase_block(Some(&hotel_denied), "link-guest").is_some());
        assert!(guest_link_purchase_block(Some(&hotel_denied)).is_some());
        assert!(guest_sharing_purchase_block(Some(&hotel_denied), false).is_some());
        assert_eq!(capture_purchase_block(Some(&hotel_denied), true), None);
        let marketing_denied = PurchaseContext {
            controls: None,
            references: Some(ReferencePurchases {
                marketing: PurchaseControls {
                    new_work: false,
                    settle_existing: true,
                    history: true,
                    revision: "m".to_owned(),
                },
                hotel: PurchaseControls {
                    new_work: true,
                    settle_existing: true,
                    history: true,
                    revision: "h".to_owned(),
                },
            }),
        };
        assert!(capture_purchase_block(Some(&marketing_denied), true).is_some());
        assert_eq!(capture_purchase_block(Some(&marketing_denied), false), None);
        assert!(lead_purchase_block(Some(&open_ctx()), "mystery").is_some());
    }

    fn open_ctx() -> PurchaseContext {
        PurchaseContext::default()
    }

    #[test]
    fn draft_helpers_cover_stale_allowed_and_dirty() {
        assert!(!draft_stale(None, "v1"));
        assert!(!draft_stale(Some("v1"), "v1"));
        assert!(draft_stale(Some("v1"), "v2"));
        assert_eq!(draft_block(true, true).as_deref(), Some(SOURCE_CHANGED_TEXT));
        assert_eq!(draft_block(true, false).as_deref(), Some(SOURCE_CHANGED_TEXT));
        assert_eq!(draft_block(false, false).as_deref(), Some(PURCHASE_BLOCKED_TEXT));
        assert_eq!(draft_block(false, true), None);
        assert!(draft_dirty("typed", "saved"));
        assert!(!draft_dirty("saved", "saved"));
        assert_eq!(
            source_fingerprint(&["a".to_owned(), "b".to_owned()]),
            "a\u{1f}b"
        );
    }

    #[test]
    fn home_overview_error_covers_wait_ready_and_failures() {
        let ready = LeadPage {
            items: Vec::new(),
            next_cursor: None,
        };
        assert_eq!(home_overview_error(None), None);
        assert_eq!(home_overview_error(Some(&Ok(ready))), None);
        assert_eq!(
            home_overview_error(Some(&Err(CrmError::Unauthorized))),
            Some(CrmError::Unauthorized)
        );
        assert_eq!(
            home_overview_error(Some(&Err(CrmError::Denied(
                "CRM access is denied for your role".to_owned()
            )))),
            Some(CrmError::Denied(
                "CRM access is denied for your role".to_owned()
            ))
        );
    }

    #[test]
    fn branch_pick_step_wraps_and_jumps() {
        use dioxus::prelude::{Key, NamedKey};
        let down = Key::Named(NamedKey::ArrowDown);
        let up = Key::Named(NamedKey::ArrowUp);
        assert_eq!(pick_step(0, 3, &down), Some(1));
        assert_eq!(pick_step(2, 3, &down), Some(0));
        assert_eq!(pick_step(0, 3, &up), Some(2));
        assert_eq!(pick_step(1, 3, &Key::Named(NamedKey::Home)), Some(0));
        assert_eq!(pick_step(1, 3, &Key::Named(NamedKey::End)), Some(2));
        assert_eq!(pick_step(1, 0, &down), None);
        assert_eq!(pick_step(1, 3, &Key::Named(NamedKey::Enter)), None);
    }

    #[test]
    fn branch_pick_index_value_and_label() {
        let branches = vec![
            CaptureBranch {
                id: "b1".to_owned(),
                name: "Bangkok".to_owned(),
            },
            CaptureBranch {
                id: "b2".to_owned(),
                name: String::new(),
            },
        ];
        assert_eq!(pick_index(&branches, "b1"), 1);
        assert_eq!(pick_index(&branches, "b2"), 2);
        assert_eq!(pick_index(&branches, ""), 0);
        assert_eq!(pick_index(&branches, "missing"), 0);
        assert_eq!(pick_value(&branches, 0), "");
        assert_eq!(pick_value(&branches, 1), "b1");
        assert_eq!(pick_value(&branches, 2), "b2");
        assert_eq!(pick_value(&branches, 9), "");
        assert_eq!(branch_label(&branches[0]), "Bangkok");
        assert_eq!(branch_label(&branches[1]), "b2");
    }

    #[test]
    fn branch_pick_announce_descendant_and_class() {
        assert_eq!(pick_announce("Bangkok"), "Branch: Bangkok");
        assert_eq!(pick_announce("Choose branch"), "Branch: Choose branch");
        assert_eq!(pick_descendant(false, 2), None);
        assert_eq!(pick_descendant(true, 2), Some("crm-lead-branch-opt-2".to_owned()));
        assert_eq!(pick_descendant(true, 0), Some("crm-lead-branch-opt-0".to_owned()));
        assert_eq!(pick_class(1, 1, 1), "crm-picker-opt crm-picker-opt-on crm-picker-opt-sel");
        assert_eq!(pick_class(1, 2, 1), "crm-picker-opt crm-picker-opt-sel");
        assert_eq!(pick_class(2, 2, 1), "crm-picker-opt crm-picker-opt-on");
        assert_eq!(pick_class(0, 2, 1), "crm-picker-opt");
        assert_eq!(pick_class(0, 0, 0), "crm-picker-opt crm-picker-opt-on crm-picker-opt-sel");
    }

    #[test]
    fn branch_trigger_takes_focus_on_activation() {
        let src = include_str!("screens.rs");
        let start = src.find("fn BranchField").expect("BranchField");
        let rest = &src[start..];
        let end = rest
            .find("#[cfg(not(feature = \"blitz\"))]")
            .expect("blitz branch end");
        let field = &rest[..end];
        assert!(field.contains("onmounted"));
        assert!(field.contains("set_focus(true)"));
        #[cfg(feature = "blitz")]
        assert!(super::CSS.contains(".crm-root button:focus,.crm-root input:focus"));
    }

    fn candidate_detail(status: &str, can_handoff: Option<bool>) -> super::MarketingCandidateDetail {
        use crate::port::{MarketingCandidate, MarketingCandidateDetail};
        MarketingCandidateDetail {
            candidate: MarketingCandidate {
                id: "cand-1".to_owned(),
                company_id: "co1".to_owned(),
                branch_id: "br1".to_owned(),
                department_id: None,
                form_id: "form-1".to_owned(),
                form_version: 1,
                form_name: "Spring form".to_owned(),
                contact_name: "Ada".to_owned(),
                contact_detail: "ada@example.com".to_owned(),
                consent_evidence: "Signed consent".to_owned(),
                attribution_json: "{}".to_owned(),
                brief: "Needs follow-up".to_owned(),
                status: status.to_owned(),
                crm_lead_id: None,
                created_by: "creator-1".to_owned(),
                reviewed_by: None,
                version: 1,
                created_at: 10,
                updated_at: 20,
            },
            history: Vec::new(),
            can_write: Some(true),
            can_handoff,
        }
    }

    #[test]
    fn candidate_qualify_and_handoff_blocks_follow_pending_and_independent_review() {
        let pending = candidate_detail("pending", Some(true));
        assert!(super::candidate_qualify_block(&pending).is_none());
        assert!(super::candidate_handoff_block(&pending).is_none());
        let done = candidate_detail("handed_off", Some(true));
        assert!(super::candidate_qualify_block(&done).is_some());
        assert!(super::candidate_handoff_block(&done).is_some());
        let own = candidate_detail("pending", Some(false));
        assert!(super::candidate_qualify_block(&own).is_none());
        assert_eq!(super::candidate_handoff_block(&own).as_deref(), Some(super::CANDIDATE_HANDOFF_BLOCKED));
        let mut absent = candidate_detail("pending", None);
        absent.can_write = None;
        assert_eq!(super::candidate_qualify_block(&absent).as_deref(), Some(super::CANDIDATE_WRITE_BLOCKED));
        assert_eq!(super::candidate_handoff_block(&absent).as_deref(), Some(super::CANDIDATE_WRITE_BLOCKED));
        let mut no_handoff_flag = candidate_detail("pending", None);
        assert!(super::candidate_qualify_block(&no_handoff_flag).is_none());
        no_handoff_flag.can_write = Some(true);
        assert_eq!(super::candidate_handoff_block(&no_handoff_flag).as_deref(), Some(super::CANDIDATE_HANDOFF_BLOCKED));
        let mut no_write_flag = candidate_detail("pending", Some(true));
        no_write_flag.can_write = None;
        assert_eq!(super::candidate_handoff_block(&no_write_flag).as_deref(), Some(super::CANDIDATE_WRITE_BLOCKED));
    }

    #[test]
    fn candidate_builders_validate_fields_and_version() {
        let pending = candidate_detail("pending", Some(true));
        let built = super::build_candidate_engagement(&pending, "call", "phone", "Called the lead").expect("engagement");
        assert_eq!(built.expected_version, 1);
        assert!(super::build_candidate_engagement(&pending, "c", "phone", "Called the lead").is_err());
        assert!(super::build_candidate_engagement(&pending, "call", "phone", "no").is_err());
        let handoff = super::build_candidate_handoff(&pending, "Consent reviewed", "2026-03-08").expect("handoff");
        assert_eq!(handoff.due_date.as_deref(), Some("2026-03-08"));
        let no_due = super::build_candidate_handoff(&pending, "Consent reviewed", "").expect("handoff no due");
        assert!(no_due.due_date.is_none());
        assert!(super::build_candidate_handoff(&pending, "Consent reviewed", "2026-13-01").is_err());
    }

    #[test]
    fn candidate_handoff_outcome_binds_receipt_and_persisted_detail() {
        let pending = candidate_detail("pending", Some(true));
        let handoff = super::build_candidate_handoff(&pending, "Consent reviewed", "2026-03-08").expect("handoff");
        let receipt = super::MarketingCandidateReceipt {
            id: "cand-1".to_owned(),
            status: "handed_off".to_owned(),
            version: 2,
            crm_lead_id: Some("lead-9".to_owned()),
        };
        let mut persisted = candidate_detail("handed_off", Some(true));
        persisted.candidate.version = 2;
        persisted.candidate.crm_lead_id = Some("lead-9".to_owned());
        assert!(super::candidate_handoff_persisted(Some(&receipt), Some(&handoff), "cand-1", Some(&persisted)));
        assert!(!super::candidate_handoff_persisted(Some(&receipt), Some(&handoff), "cand-2", Some(&persisted)));
        let mut foreign = persisted.clone();
        foreign.candidate.crm_lead_id = Some("lead-2".to_owned());
        assert!(!super::candidate_handoff_persisted(Some(&receipt), Some(&handoff), "cand-1", Some(&foreign)));
        assert!(!super::candidate_handoff_persisted(Some(&receipt), Some(&handoff), "cand-1", Some(&pending)));
        let mut wrong_receipt = receipt.clone();
        wrong_receipt.version = 3;
        assert!(!super::candidate_handoff_persisted(Some(&wrong_receipt), Some(&handoff), "cand-1", Some(&persisted)));
        let mut edited = handoff.clone();
        edited.expected_version = 2;
        assert!(!super::candidate_handoff_persisted(Some(&receipt), Some(&edited), "cand-1", Some(&persisted)));
        assert!(!super::candidate_handoff_persisted(Some(&receipt), None, "cand-1", Some(&persisted)));
        assert!(!super::candidate_handoff_persisted(None, Some(&handoff), "cand-1", Some(&persisted)));
    }

    #[test]
    fn candidate_handoff_result_lead_uses_actual_persisted_detail() {
        let pending = candidate_detail("pending", Some(true));
        let handoff = super::build_candidate_handoff(&pending, "Consent reviewed", "2026-03-08").expect("handoff");
        let receipt = super::MarketingCandidateReceipt {
            id: "cand-1".to_owned(),
            status: "handed_off".to_owned(),
            version: 2,
            crm_lead_id: Some("lead-9".to_owned()),
        };
        let mut persisted = candidate_detail("handed_off", Some(true));
        persisted.candidate.version = 2;
        persisted.candidate.crm_lead_id = Some("lead-9".to_owned());
        assert_eq!(
            super::candidate_handoff_result_lead(Some(&receipt), Some(&handoff), "cand-1", Some(&persisted)).as_deref(),
            Some("lead-9")
        );
        assert_eq!(
            super::candidate_handoff_result_lead(None, None, "cand-1", Some(&persisted)).as_deref(),
            Some("lead-9")
        );
        let mut foreign = persisted.clone();
        foreign.candidate.crm_lead_id = Some("lead-2".to_owned());
        assert!(super::candidate_handoff_result_lead(Some(&receipt), Some(&handoff), "cand-1", Some(&foreign)).is_none());
        assert!(super::candidate_handoff_result_lead(None, Some(&handoff), "cand-1", Some(&persisted)).is_none());
        assert!(super::candidate_handoff_result_lead(Some(&receipt), Some(&handoff), "cand-2", Some(&persisted)).is_none());
        assert!(super::candidate_handoff_result_lead(None, None, "cand-1", Some(&pending)).is_none());
        let mut no_lead = persisted.clone();
        no_lead.candidate.crm_lead_id = None;
        assert!(super::candidate_handoff_result_lead(None, None, "cand-1", Some(&no_lead)).is_none());
        let mut blank_lead = persisted.clone();
        blank_lead.candidate.crm_lead_id = Some(String::new());
        assert!(super::candidate_handoff_result_lead(None, None, "cand-1", Some(&blank_lead)).is_none());
        assert!(super::candidate_handoff_result_lead(None, None, "cand-1", None).is_none());
    }

    #[test]
    fn candidate_handoff_tracked_reload_respects_permission_revocation() {
        use crate::port::CrmError;
        let mut persisted = candidate_detail("handed_off", Some(true));
        persisted.candidate.version = 2;
        persisted.candidate.crm_lead_id = Some("lead-9".to_owned());
        assert_eq!(
            super::candidate_handoff_tracked_result_lead(None, None, "cand-1", Some(&persisted), None).as_deref(),
            Some("lead-9")
        );
        for error in [
            CrmError::Denied("no".to_owned()),
            CrmError::Unauthorized,
            CrmError::NotFound,
        ] {
            assert!(super::candidate_handoff_tracked_result_lead(None, None, "cand-1", Some(&persisted), Some(&error)).is_none());
        }
        assert_eq!(
            super::candidate_handoff_tracked_result_lead(None, None, "cand-1", Some(&persisted), Some(&CrmError::Unavailable("down".to_owned()))).as_deref(),
            Some("lead-9")
        );
        assert!(super::candidate_handoff_tracked_result_lead(None, None, "cand-1", None, Some(&CrmError::Denied("no".to_owned()))).is_none());
    }

    #[test]
    fn candidate_handoff_blocks_stale_detail_after_engagement() {
        let pending = candidate_detail("pending", Some(true));
        assert!(super::candidate_handoff_engaged_block(&pending, Some(2)).is_some());
        assert!(super::candidate_handoff_engaged_block(&pending, Some(1)).is_none());
        assert!(super::candidate_handoff_engaged_block(&pending, None).is_none());
        let mut reloaded = pending.clone();
        reloaded.candidate.version = 2;
        assert!(super::candidate_handoff_engaged_block(&reloaded, Some(2)).is_none());
    }

    #[test]
    fn candidate_engagement_access_uses_crm_readback_and_clears_on_denial() {
        use crate::port::CrmError;
        let writable = candidate_detail("pending", Some(true));
        let granted = super::candidate_engagement_access("co1".to_owned(), Some(&writable), None);
        assert!(granted.can_read);
        assert!(granted.can_write);
        assert!(!super::candidate_engagement_revoked(None));
        assert_eq!(
            erpx_marketing_product_ui::engagement_entry_state(&granted, false),
            erpx_marketing_product_ui::EngagementEntryState::Ready
        );
        let mut read_only = candidate_detail("pending", Some(true));
        read_only.can_write = Some(false);
        let limited = super::candidate_engagement_access("co1".to_owned(), Some(&read_only), None);
        assert!(limited.can_read);
        assert!(!limited.can_write);
        let mut absent_flag = candidate_detail("pending", Some(true));
        absent_flag.can_write = None;
        assert!(!super::candidate_engagement_access("co1".to_owned(), Some(&absent_flag), None).can_write);
        for error in [
            CrmError::Denied("no".to_owned()),
            CrmError::Unauthorized,
            CrmError::NotFound,
        ] {
            let cleared = super::candidate_engagement_access("co1".to_owned(), None, Some(&error));
            assert!(super::candidate_engagement_revoked(Some(&error)));
            assert!(!cleared.can_write);
            assert_eq!(
                erpx_marketing_product_ui::engagement_entry_state(&cleared, true),
                erpx_marketing_product_ui::EngagementEntryState::Cleared
            );
        }
        let transient = super::candidate_engagement_access(
            "co1".to_owned(),
            None,
            Some(&CrmError::Unavailable("down".to_owned())),
        );
        assert!(!transient.can_read);
        assert!(!transient.can_write);
        assert!(!super::candidate_engagement_revoked(Some(&CrmError::Unavailable("down".to_owned()))));
        assert_eq!(
            erpx_marketing_product_ui::engagement_entry_state(&transient, false),
            erpx_marketing_product_ui::EngagementEntryState::Hidden
        );
    }

    #[test]
    fn candidate_cost_link_forwards_only_a_validated_pair() {
        use std::sync::Arc;

        struct StubCostPort;

        impl erpx_marketing_product_ui::MarketingCampaignCostPort for StubCostPort {
            fn link_campaign_cost<'a>(
                &'a self,
                input: &'a erpx_marketing_product_ui::LinkCampaignCost,
            ) -> erpx_marketing_product_ui::Fut<'a, erpx_marketing_product_ui::CampaignCostReceipt>
            {
                let _ = input;
                Box::pin(async {
                    Ok(erpx_marketing_product_ui::CampaignCostReceipt {
                        id: "cost-1".to_owned(),
                        version: 1,
                    })
                })
            }
        }

        let port = || {
            Some(erpx_marketing_product_ui::CostPort(Arc::new(
                StubCostPort,
            )))
        };
        let (fwd_port, fwd_id) = super::candidate_cost_link(port(), Some("camp-1".to_owned()));
        assert!(fwd_port.is_some());
        assert_eq!(fwd_id.as_deref(), Some("camp-1"));
        for (held_port, held_id) in [
            super::candidate_cost_link(None, Some("camp-1".to_owned())),
            super::candidate_cost_link(port(), None),
            super::candidate_cost_link(port(), Some(" camp-1".to_owned())),
            super::candidate_cost_link(port(), Some("camp\n1".to_owned())),
            super::candidate_cost_link(port(), Some("c".repeat(201))),
            super::candidate_cost_link(None, None),
        ] {
            assert!(held_port.is_none());
            assert!(held_id.is_none());
        }
    }

}

#[cfg(test)]
mod provider_readiness_screen_tests {
    use super::*;

    #[test]
    fn provider_rows_show_stored_status_without_external_state() {
        let view = ProviderReadinessView {
            items: vec![
                ProviderReadiness {
                    id: "provider-1".into(),
                    name: "Mail".into(),
                    status: "active".into(),
                    version: 2,
                    ready: true,
                    blockers: vec![],
                },
                ProviderReadiness {
                    id: "provider-2".into(),
                    name: "Sms".into(),
                    status: "draft".into(),
                    version: 1,
                    ready: false,
                    blockers: vec!["provider_not_active".into()],
                },
            ],
        };
        let rows = provider_readiness_rows(&view);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].amount, "Ready");
        assert!(rows[0].sub.contains("Status active"));
        assert_eq!(rows[1].amount, "Not ready");
        assert!(rows[1].sub.contains("provider_not_active"));
        assert_eq!(provider_readiness_ready_count(&view), 1);
    }
}
