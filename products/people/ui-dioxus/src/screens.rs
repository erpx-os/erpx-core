use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    ADVANCE_DECIDE_ACTIONS, AdvanceDecision, AdvanceItem, AdvanceOption, AdvanceRequest,
    AdvanceWorkspace, BatchMoveInput, BatchMoveItem, BatchMovePreview,
    EVALUATION_EVIDENCE_SOURCES, EVALUATION_TRANSITIONS, EXPLORER_KINDS, EvaluationCreate,
    EvaluationDetail, EvaluationEvidenceAdd, EvaluationRow, EvaluationTransition,
    EvaluationWorkspace, ExplorerDetail, HR_TOPICS, HrTopicData, HrTopicRow, LEAVE_DECIDE_ACTIONS,
    LeaveCancel, LeaveCommand, LeaveCreate, LeaveDetail, LeaveItem, LeavePreview,
    LeavePreviewRequest, LeaveSummary, LifecycleData, LifecycleTask, NamedRow, ORG_DRAFT_SAVE_ACTIONS,
    OrgDraft, OrgDraftContinue, OrgDraftItem, OrgDraftPreview, OrgDraftPreviewRequest,
    OrgDraftRequest, OrgDraftSave, OrgDraftSubmit, OrgDraftView, OrgMove, OrgMoveCancel,
    OrgMoveInput, OrgMoveManager, OrgMovePreview, OrgMoveSubmit, OrgRecentDraft, OvertimeCommand,
    OvertimeDetails, OvertimeItem, OvertimePage, OvertimePreview, OvertimePreviewRequest,
    AccountMappingApprove, AccountMappingSave, CostAssignmentRow, CostAssignmentVerify,
    MAPPING_ACCOUNT_FIELDS, MappingAccount, MappingWorkspace, PayrollMappingRow,
    PERSON_CURRENCIES, PERSON_EMPLOYMENT_TYPES, PERSON_STATUSES, PayrollSummary, PeopleError,
    PeoplePort, Person, PersonDirectoryFacts, PersonPage, PersonProfile, PersonSave, PersonSaved,
    PersonStatusCommand, PersonStatusSaved, PersonUpdate, PostingAccountCreate, PostingChartCreate,
    PostingPeriodCreate, PostingRateCreate, PostingView, ProfileFields,
    RECOVERY_CONSENT_ACTIONS, RECOVERY_REVIEW_ACTIONS, RELATIONSHIP_OPERATIONS,
    RELATIONSHIP_ORG_KINDS, RELATIONSHIP_SUBJECT_STATUSES, ROSTER_DECISIONS, ROSTER_REQUEST_KINDS,
    RecoveryConsent, RecoveryItem, RecoveryRecognize, RecoveryRequest, RecoveryReview,
    RecoveryWorkspace, RelationshipApply, RelationshipChange, RelationshipOrganization,
    RelationshipPreview, RelationshipSubject, RelationshipTeam, RelationshipsSnapshot,
    RosterAssignment, RosterCommand, RosterData, RosterPurchase, RosterRequest, RosterShift,
    RosterTemplate, RosterWeek, Run, RunApprove, RunApproved, RunCalculate, RunCalculated,
    RunCancel, RunCancelled, RunCreate, RunDetail, RunPage, RunPost, RunPosted,
    RunSubmitReview, RunSubmitted,
    BenefitCommand, BenefitDependent, BenefitDependentCreate, BenefitDetail, BenefitElection,
    BenefitElectionCreate, BenefitPlan, BenefitPurchase, BenefitWindow, BenefitWorkspace,
    HIRE_PAY_GROUP_FREQUENCIES, HIRE_PRORATION_METHODS, HireConsume, HireHandoffQueueRow,
    HirePayGroupCreate, HirePayGroupOption, HirePersonMatch, HirePurchase, HireWorkspace,
    CountryPack, CountryPackCreate, CountryPackTransition, PAYMENT_FORMATS, PaymentApprove,
    PaymentBatch, PaymentBatchView, PaymentConfirm, PaymentConfirmRow, PaymentCreate,
    PaymentExport, PaymentItem, PaymentRetry, PayslipDetail, PayslipItem,
    TimeEntryApprove, TimeEntryCreate, TimeEntryReview, TimeEntryUpdate,
    PayslipPage, ThaiConfiguration, ThaiEmployeeRow, ThaiProfileCreate, ThaiProfileDecision,
    ThaiProfileRow, clock_ok, country_pack_allowed_transition, date_span, key_ok,
    mapping_required_category, org_definition_ok, run_digest_ok,
    person_email_ok, record_id_ok, segment_ok, valid_date, valid_local_time, valid_monday,
};

const CSS: &str = include_str!("people.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a PeopleError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, PeopleError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn money(minor: i64, currency: &str) -> String {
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

fn grouped(value: u64) -> String {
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

pub fn error_line(error: &PeopleError) -> String {
    match error {
        PeopleError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        PeopleError::NotFound => "That record was not found.".to_owned(),
        PeopleError::Unavailable(message) => message.clone(),
        PeopleError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &PeopleError) -> bool {
    matches!(
        error,
        PeopleError::Unauthorized | PeopleError::Unavailable(_)
    )
}

pub fn person_row(person: &Person) -> Row {
    Row {
        id: person.id.clone(),
        title: person.name.clone(),
        sub: join_bits(&[&person.job_title, &person.branch, &person.state]),
        amount: person.email.clone(),
    }
}

pub fn run_range(run: &Run) -> String {
    if run.period_start.is_empty() {
        String::new()
    } else if run.period_end.is_empty() || run.period_end == run.period_start {
        run.period_start.clone()
    } else {
        format!("{} – {}", run.period_start, run.period_end)
    }
}

pub fn run_title(run: &Run) -> String {
    if !run.pay_date.trim().is_empty() {
        run.pay_date.clone()
    } else {
        let range = run_range(run);
        if range.is_empty() {
            run.id.clone()
        } else {
            range
        }
    }
}

pub fn net_text(run: &Run) -> String {
    run.net_minor
        .map(|value| money(value, &run.currency))
        .unwrap_or_default()
}

pub fn run_row(run: &Run) -> Row {
    let title = run_title(run);
    let range = run_range(run);
    let sub = if range.is_empty() || range == title {
        run.state.clone()
    } else {
        join_bits(&[&run.state, &range])
    };
    Row {
        id: run.id.clone(),
        title,
        sub,
        amount: net_text(run),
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

pub fn person_rows(page: &PersonPage) -> Vec<Row> {
    page.items.iter().map(person_row).collect()
}

pub fn run_rows(page: &RunPage) -> Vec<Row> {
    page.items.iter().map(run_row).collect()
}

pub fn is_restricted(person: &Person) -> bool {
    person.name.trim().is_empty()
        && person.email.trim().is_empty()
        && person.job_title.trim().is_empty()
        && person.branch.trim().is_empty()
        && person.state.trim().is_empty()
}

pub fn selected_person(person: &Person, id: &str) -> bool {
    person.id == id
}

pub fn selected_run(run: &Run, id: &str) -> bool {
    run.id == id
}

fn distinct(values: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let value = value.trim().to_owned();
        if !value.is_empty() && !out.contains(&value) {
            out.push(value);
        }
    }
    out.sort();
    out
}

pub fn branches_of(page: &PersonPage) -> Vec<String> {
    distinct(page.items.iter().map(|person| person.branch.clone()))
}

pub fn states_of(page: &PersonPage) -> Vec<String> {
    distinct(page.items.iter().map(|person| person.state.clone()))
}

pub fn filter_people(page: &PersonPage, query: &str, branch: &str, state: &str) -> Vec<Person> {
    let needle = query.trim().to_lowercase();
    let branch = branch.trim();
    let state = state.trim();
    page.items
        .iter()
        .filter(|person| branch.is_empty() || person.branch == branch)
        .filter(|person| state.is_empty() || person.state.eq_ignore_ascii_case(state))
        .filter(|person| {
            needle.is_empty()
                || [
                    person.id.as_str(),
                    person.name.as_str(),
                    person.email.as_str(),
                    person.job_title.as_str(),
                    person.branch.as_str(),
                    person.state.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn run_states_of(page: &RunPage) -> Vec<String> {
    distinct(page.items.iter().map(|run| run.state.clone()))
}

pub fn filter_runs(page: &RunPage, query: &str, state: &str) -> Vec<Run> {
    let needle = query.trim().to_lowercase();
    let state = state.trim();
    page.items
        .iter()
        .filter(|run| state.is_empty() || run.state.eq_ignore_ascii_case(state))
        .filter(|run| {
            needle.is_empty()
                || [
                    run.id.as_str(),
                    run.period_start.as_str(),
                    run.period_end.as_str(),
                    run.pay_date.as_str(),
                    run.currency.as_str(),
                    run.state.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub const PAGE_SIZE: usize = 20;

pub fn page_count(total: usize) -> usize {
    if total == 0 {
        0
    } else {
        total.div_ceil(PAGE_SIZE)
    }
}

pub fn clamp_page(total: usize, page: usize) -> usize {
    let count = page_count(total);
    if count == 0 { 0 } else { page.min(count - 1) }
}

pub fn page_slice<T: Clone>(items: &[T], page: usize) -> Vec<T> {
    let page = clamp_page(items.len(), page);
    let start = page * PAGE_SIZE;
    if start >= items.len() {
        return Vec::new();
    }
    let end = (start + PAGE_SIZE).min(items.len());
    items[start..end].to_vec()
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (of(page).to_string(), "First page".to_owned()),
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "ppl-head",
            p { class: "ppl-eyebrow", "People · {slug}" }
            h1 { class: "ppl-title", "{title}" }
        }
    }
}

fn fail_block(error: &PeopleError, retry: Callback<()>) -> Element {
    if *error == PeopleError::Unauthorized {
        rsx! {
            div { class: "ppl-signin", role: "alert",
                p { class: "ppl-signin-title", "Sign-in required" }
                p { class: "ppl-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "ppl-load-error",
                p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn person_detail(person: &Person) -> Element {
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Name" } dd { "{person.name}" } }
            div { class: "ppl-field", dt { "Email" } dd { "{person.email}" } }
            div { class: "ppl-field", dt { "Job title" } dd { "{person.job_title}" } }
            div { class: "ppl-field", dt { "Branch" } dd { "{person.branch}" } }
            div { class: "ppl-field", dt { "State" } dd { "{person.state}" } }
        }
    }
}

fn run_detail(run: &Run) -> Element {
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Period" } dd { "{run_range(run)}" } }
            div { class: "ppl-field", dt { "Pay date" } dd { "{run.pay_date}" } }
            div { class: "ppl-field", dt { "Net pay" } dd { "{net_text(run)}" } }
            div { class: "ppl-field", dt { "State" } dd { "{run.state}" } }
        }
    }
}

fn restricted_notice() -> Element {
    rsx! {
        div { class: "ppl-notice", role: "note",
            p { class: "ppl-notice-title", "Restricted profile" }
            p { class: "ppl-muted", "The full personnel record is restricted for your access. Only the personnel reference is available." }
        }
    }
}

pub fn profile_rows(fields: &ProfileFields) -> Vec<(String, String)> {
    [
        ("Name", &fields.name),
        ("Email", &fields.email),
        ("Work email", &fields.work_email),
        ("Phone", &fields.phone),
        ("Work phone", &fields.work_phone),
        ("Job title", &fields.job_title),
        ("Worker type", &fields.worker_type),
        ("Employment type", &fields.employment_type),
        ("Level", &fields.level_name),
        ("Start date", &fields.start_date),
        ("End date", &fields.end_date),
        ("Engagement status", &fields.engagement_status),
    ]
    .into_iter()
    .filter(|(_, value)| !value.trim().is_empty())
    .map(|(label, value)| (label.to_owned(), value.clone()))
    .collect()
}

fn profile_view(profile: &PersonProfile) -> Element {
    let tabs = profile.tabs.join(" · ");
    match &profile.fields {
        Some(fields) => rsx! {
            div {
                p { class: "ppl-label ppl-section-label", "Full profile" }
                dl { class: "ppl-fields",
                    for (label, value) in profile_rows(fields) {
                        div { class: "ppl-field", key: "{label}", dt { "{label}" } dd { "{value}" } }
                    }
                }
                p { class: "ppl-muted", "Sections: {tabs}" }
            }
        },
        None => rsx! {
            div {
                {restricted_notice()}
                p { class: "ppl-muted", "Sections: {tabs}" }
            }
        },
    }
}

fn profile_block(
    id: &str,
    asked: &Option<String>,
    paired: &Option<(String, Result<PersonProfile, PeopleError>)>,
    ready: bool,
    open: Callback<String>,
    retry: Callback<()>,
) -> Element {
    if !ready {
        return rsx! {};
    }
    match (asked.as_deref(), paired) {
        (Some(asked_id), Some((pid, Ok(profile)))) if asked_id == id && pid.as_str() == id => {
            profile_view(profile)
        }
        (Some(asked_id), Some((pid, Err(error)))) if asked_id == id && pid.as_str() == id => {
            fail_block(error, retry)
        }
        (Some(asked_id), None) if asked_id == id => {
            rsx! { p { class: "ppl-muted", "Loading full profile…" } }
        }
        _ => {
            let owned = id.to_owned();
            rsx! {
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        onclick: move |_| open.call(owned.clone()),
                        "View full profile"
                    }
                }
            }
        }
    }
}

fn pager(total: usize, page: usize, prev: Callback<()>, next: Callback<()>) -> Element {
    let count = page_count(total);
    let page = clamp_page(total, page);
    let label = page + 1;
    rsx! {
        if count > 1 {
            div { class: "ppl-pager",
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    disabled: page == 0,
                    onclick: move |_| prev.call(()),
                    "Previous"
                }
                span { class: "ppl-pager-label", aria_live: "polite", "Page {label} of {count}" }
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    disabled: page + 1 >= count,
                    onclick: move |_| next.call(()),
                    "Next"
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "ppl-empty",
            p { class: "ppl-empty-title", "{title}" }
            p { class: "ppl-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn PeopleHome(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let people = use_resource(move || {
        let p = first.clone();
        async move { p.list_people().await }
    });
    let second = port.clone();
    let runs = use_resource(move || {
        let p = second.clone();
        async move { p.list_runs().await }
    });
    let got_people = people.read();
    let (people_value, people_caption) = tile(view((*got_people).as_ref()), |page: &PersonPage| {
        page.items.len()
    });
    let got_runs = runs.read();
    let (run_value, run_caption) = tile(view((*got_runs).as_ref()), |page: &RunPage| {
        page.items.len()
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("People home", &holding_slug)}
            section { class: "ppl-tiles", aria_label: "People summary",
                div { class: "ppl-tile",
                    span { class: "ppl-tile-label", "People" }
                    span { class: "ppl-tile-value", "{people_value}" }
                    span { class: "ppl-tile-caption", "{people_caption}" }
                }
                div { class: "ppl-tile",
                    span { class: "ppl-tile-label", "Payroll runs" }
                    span { class: "ppl-tile-value", "{run_value}" }
                    span { class: "ppl-tile-caption", "{run_caption}" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PersonList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_people().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(String::new);
    let mut branch_pick = use_signal(String::new);
    let mut state_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_person(&id).await,
                None => Ok(None),
            }
        }
    });
    let mut profile_for = use_signal(|| None::<String>);
    let third = port.clone();
    let profile = use_resource(move || {
        let p = third.clone();
        async move {
            match profile_for.read().clone() {
                Some(pid) => Some((pid.clone(), p.get_person_profile(&pid).await)),
                None => None,
            }
        }
    });
    let got = list.read();
    let query_text = query.read().clone();
    let branch_text = branch_pick.read().clone();
    let state_text = state_pick.read().clone();
    let filtered_active = !query_text.trim().is_empty()
        || !branch_text.trim().is_empty()
        || !state_text.trim().is_empty();
    let (page_people, branches, states) = match view((*got).as_ref()) {
        View::Ready(page) => (
            filter_people(page, &query_text, &branch_text, &state_text),
            branches_of(page),
            states_of(page),
        ),
        _ => (Vec::new(), Vec::new(), Vec::new()),
    };
    let total = match view((*got).as_ref()) {
        View::Ready(page) => page.items.len(),
        _ => 0,
    };
    let filtered_total = page_people.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(_) => (
            page_slice(&page_people, page_now)
                .iter()
                .map(person_row)
                .collect::<Vec<Row>>(),
            None,
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        branch_pick.set(String::new());
        state_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let asked = profile_for.read().clone();
    let got_profile = profile.read();
    let profile_paired = (*got_profile).clone().flatten();
    let profile_ready = match (&want, view((*got_record).as_ref())) {
        (Some(pid), View::Ready(Some(person))) => selected_person(person, pid),
        _ => false,
    };
    let refresh_list = {
        let mut list = list;
        Callback::new(move |_: ()| {
            let mut r = list;
            r.restart();
        })
    };
    let view_profile = {
        let prof = profile;
        Callback::new(move |pid: String| {
            profile_for.set(Some(pid));
            let mut r = prof;
            r.restart();
        })
    };
    let retry_profile = Callback::new(move |_: ()| {
        let mut r = profile;
        r.restart();
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("People", &holding_slug)}
            section { class: "ppl-card", aria_label: "People",
                h2 { class: "ppl-h2", "People" }
                if waiting {
                    p { class: "ppl-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && total > 0 {
                    div { class: "ppl-filters", role: "search",
                        div { class: "ppl-filter",
                            label { class: "ppl-label", r#for: "ppl-search", "Search people" }
                            input {
                                id: "ppl-search",
                                class: "ppl-input",
                                r#type: "search",
                                placeholder: "Name, email, job, branch or state",
                                value: "{query_text}",
                                oninput: move |event| {
                                    query.set(event.value());
                                    page_no.set(0);
                                },
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Escape) {
                                        query.set(String::new());
                                        page_no.set(0);
                                    }
                                },
                            }
                        }
                        if branches.len() > 1 {
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-branch", "Branch" }
                                select {
                                    id: "ppl-branch",
                                    class: "ppl-input",
                                    value: "{branch_text}",
                                    onchange: move |event| {
                                        branch_pick.set(event.value());
                                        page_no.set(0);
                                    },
                                    option { value: "", "All branches" }
                                    for branch in branches.clone() {
                                        option { key: "{branch}", value: "{branch}", "{branch}" }
                                    }
                                }
                            }
                        }
                        if states.len() > 1 {
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-state", "State" }
                                select {
                                    id: "ppl-state",
                                    class: "ppl-input",
                                    value: "{state_text}",
                                    onchange: move |event| {
                                        state_pick.set(event.value());
                                        page_no.set(0);
                                    },
                                    option { value: "", "All states" }
                                    for state in states.clone() {
                                        option { key: "{state}", value: "{state}", "{state}" }
                                    }
                                }
                            }
                        }
                        if filtered_active {
                            button {
                                class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                onclick: move |_| clear_filters.call(()),
                                "Clear search"
                            }
                        }
                    }
                    p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} people" }
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No people yet" }
                        p { class: "ppl-muted", "People will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && rows.is_empty() {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No people match" }
                        p { class: "ppl-muted", "Try a different search or clear the filters." }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| clear_filters.call(()),
                            "Clear search"
                        }
                    }
                }
                div { class: "ppl-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ppl-row ppl-row-active" } else { "ppl-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "ppl-row-title", "{row.title}" }
                                span { class: "ppl-row-sub", "{row.sub}" }
                            }
                            span { class: "ppl-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() {
                    {pager(filtered_total, page_now, prev_page, next_page)}
                }
            }
            {PersonCreate(port.clone(), refresh_list)}
            if let Some(id) = &want {
                section { class: "ppl-card ppl-detail", aria_label: "Person record",
                    div { class: "ppl-detail-head",
                        h2 { class: "ppl-h2", "Person {id}" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| picked.set(None),
                            "Close"
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(person)) => {
                            if !selected_person(person, id) {
                                rsx! { p { class: "ppl-muted", "Loading…" } }
                            } else if is_restricted(person) {
                                rsx! {
                                    {restricted_notice()}
                                    dl { class: "ppl-fields",
                                        div { class: "ppl-field", dt { "Person ID" } dd { "{person.id}" } }
                                    }
                                }
                            } else {
                                person_detail(person)
                            }
                        }
                        View::Ready(None) => not_found("Person not found"),
                    }
                    {profile_block(id, &asked, &profile_paired, profile_ready, view_profile, retry_profile)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PersonRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_person(&want).await }
    });
    let mut profile_for = use_signal(|| None::<String>);
    let second = port.clone();
    let want_profile = id.clone();
    let profile = use_resource(move || {
        let p = second.clone();
        let want_profile = want_profile.clone();
        async move {
            match profile_for.read().clone() {
                Some(pid) if pid == want_profile => {
                    Some((pid.clone(), p.get_person_profile(&pid).await))
                }
                _ => None,
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let asked = profile_for.read().clone();
    let got_profile = profile.read();
    let profile_paired = (*got_profile).clone().flatten();
    let profile_ready = match view((*got).as_ref()) {
        View::Ready(Some(person)) => selected_person(person, &id),
        _ => false,
    };
    let view_profile = {
        let prof = profile;
        let target = id.clone();
        Callback::new(move |pid: String| {
            if pid == target {
                profile_for.set(Some(pid));
                let mut r = prof;
                r.restart();
            }
        })
    };
    let retry_profile = Callback::new(move |_: ()| {
        let mut r = profile;
        r.restart();
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Person", &holding_slug)}
            section { class: "ppl-card", aria_label: "Person record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(person)) => {
                        if !selected_person(person, &id) {
                            rsx! { p { class: "ppl-muted", "Loading…" } }
                        } else if is_restricted(person) {
                            rsx! {
                                {restricted_notice()}
                                dl { class: "ppl-fields",
                                    div { class: "ppl-field", dt { "Person ID" } dd { "{person.id}" } }
                                }
                            }
                        } else {
                            person_detail(person)
                        }
                    }
                    View::Ready(None) => not_found("Person not found"),
                }
                {profile_block(&id, &asked, &profile_paired, profile_ready, view_profile, retry_profile)}
            }
            {PersonManageForm(port.clone(), id.clone())}
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PersonForm {
    pub legal_name: String,
    pub preferred_name: String,
    pub email: String,
    pub phone: String,
    pub work_email: String,
    pub work_phone: String,
    pub country_code: String,
    pub branch_id: String,
    pub department_id: String,
    pub job_title: String,
    pub worker_type: String,
    pub employment_type: String,
    pub start_date: String,
    pub currency: String,
    pub manager_person_id: String,
    pub level_id: String,
    pub position_id: String,
    pub reason: String,
}

impl PersonForm {
    pub fn new() -> Self {
        Self {
            worker_type: "employee".to_owned(),
            employment_type: "salaried".to_owned(),
            currency: "THB".to_owned(),
            ..Self::default()
        }
    }

    pub fn from_facts(facts: &PersonDirectoryFacts) -> Self {
        Self {
            legal_name: facts.legal_name.clone(),
            preferred_name: facts.preferred_name.clone().unwrap_or_default(),
            email: facts.email.clone(),
            phone: facts.phone.clone().unwrap_or_default(),
            work_email: facts.work_email.clone().unwrap_or_default(),
            work_phone: facts.work_phone.clone().unwrap_or_default(),
            country_code: facts.country_code.clone(),
            branch_id: facts.branch_id.clone(),
            department_id: facts.department_id.clone().unwrap_or_default(),
            job_title: facts.job_title.clone(),
            worker_type: facts.worker_type.clone(),
            employment_type: facts.employment_type.clone(),
            start_date: facts.start_date.clone(),
            currency: facts.currency.clone(),
            manager_person_id: facts.manager_person_id.clone().unwrap_or_default(),
            level_id: facts.level_id.clone().unwrap_or_default(),
            position_id: facts.position_id.clone().unwrap_or_default(),
            reason: String::new(),
        }
    }

    pub fn error(&self) -> Option<String> {
        if !(2..=200).contains(&self.legal_name.trim().chars().count()) {
            return Some("Enter a legal name between 2 and 200 characters.".to_owned());
        }
        if self.preferred_name.trim().chars().count() > 160 {
            return Some("Keep the preferred name up to 160 characters.".to_owned());
        }
        if !person_email_ok(self.email.trim()) {
            return Some("Enter a valid email address.".to_owned());
        }
        if self.phone.trim().chars().count() > 60 {
            return Some("Keep the phone up to 60 characters.".to_owned());
        }
        if !self.work_email.trim().is_empty() && !person_email_ok(self.work_email.trim()) {
            return Some("Enter a valid work email address.".to_owned());
        }
        if self.work_phone.trim().chars().count() > 60 {
            return Some("Keep the work phone up to 60 characters.".to_owned());
        }
        let country = self.country_code.trim();
        if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return Some("Use a two-letter country code.".to_owned());
        }
        if !record_id_ok(self.branch_id.trim()) {
            return Some("Choose a valid branch.".to_owned());
        }
        for value in [
            &self.department_id,
            &self.manager_person_id,
            &self.level_id,
            &self.position_id,
        ] {
            if !value.trim().is_empty() && !record_id_ok(value.trim()) {
                return Some("Choose a valid placement.".to_owned());
            }
        }
        if !(2..=160).contains(&self.job_title.trim().chars().count()) {
            return Some("Enter a job title between 2 and 160 characters.".to_owned());
        }
        if self.worker_type.trim() != "employee" {
            return Some("Manage external users in People and Access.".to_owned());
        }
        if !PERSON_EMPLOYMENT_TYPES.contains(&self.employment_type.trim()) {
            return Some("Choose a valid employment type.".to_owned());
        }
        if !valid_date(self.start_date.trim()) {
            return Some("Choose a valid start date.".to_owned());
        }
        if !PERSON_CURRENCIES.contains(&self.currency.trim().to_ascii_uppercase().as_str()) {
            return Some("Choose a valid currency.".to_owned());
        }
        let reason = self.reason.trim().chars().count();
        if !self.reason.trim().is_empty() && !(3..=1000).contains(&reason) {
            return Some("Enter a reason between 3 and 1000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self) -> PersonSave {
        let opt = |value: &str| -> Option<String> {
            let trimmed = value.trim().to_owned();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        };
        PersonSave {
            legal_name: self.legal_name.trim().to_owned(),
            preferred_name: opt(&self.preferred_name),
            email: self.email.trim().to_lowercase(),
            phone: opt(&self.phone),
            work_email: opt(&self.work_email),
            work_phone: opt(&self.work_phone),
            country_code: self.country_code.trim().to_ascii_uppercase(),
            branch_id: self.branch_id.trim().to_owned(),
            department_id: opt(&self.department_id),
            job_title: self.job_title.trim().to_owned(),
            worker_type: self.worker_type.trim().to_owned(),
            employment_type: self.employment_type.trim().to_owned(),
            start_date: self.start_date.trim().to_owned(),
            currency: self.currency.trim().to_ascii_uppercase(),
            manager_person_id: opt(&self.manager_person_id),
            level_id: opt(&self.level_id),
            position_id: opt(&self.position_id),
            reason: opt(&self.reason),
        }
    }
}

pub fn can_manage_person_directory(facts: &PersonDirectoryFacts) -> bool {
    facts.version >= 1
        && !facts.person_id.trim().is_empty()
        && !facts.branch_id.trim().is_empty()
        && !facts.status.trim().is_empty()
}

pub fn can_set_person_status(facts: &PersonDirectoryFacts, target: &str) -> bool {
    if !can_manage_person_directory(facts) || !PERSON_STATUSES.contains(&target) {
        return false;
    }
    if target == facts.status {
        return false;
    }
    match target {
        "inactive" => false,
        "archived" => facts.engagement_status.as_deref() == Some("ended"),
        "active" => matches!(facts.status.as_str(), "inactive" | "archived"),
        _ => false,
    }
}

pub fn person_status_actions(facts: &PersonDirectoryFacts) -> Vec<&'static str> {
    PERSON_STATUSES
        .iter()
        .filter(|target| can_set_person_status(facts, target))
        .copied()
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonCreateDraft {
    pub req: PersonSave,
    pub key: String,
}

pub fn plan_person_create(
    current: &Option<PersonCreateDraft>,
    form: &PersonForm,
) -> Option<PersonCreateDraft> {
    if !form.ok() {
        return None;
    }
    let req = form.request();
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-person-create")?;
    Some(PersonCreateDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonUpdateDraft {
    pub req: PersonUpdate,
    pub key: String,
}

pub fn plan_person_update(
    current: &Option<PersonUpdateDraft>,
    facts: &PersonDirectoryFacts,
    form: &PersonForm,
    asked_id: &str,
) -> Option<PersonUpdateDraft> {
    if facts.person_id != asked_id || !can_manage_person_directory(facts) || !form.ok() {
        return None;
    }
    if form.manager_person_id.trim() == asked_id {
        return None;
    }
    if facts.engagement_status.as_deref() == Some("active")
        && form.level_id.trim().is_empty()
        && facts.level_id.is_none()
    {
        return None;
    }
    let req = PersonUpdate {
        id: facts.person_id.clone(),
        profile: form.request(),
        expected_version: facts.version,
        engagement_id: facts.engagement_id.clone(),
        expected_engagement_version: facts.engagement_version,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-person-update")?;
    Some(PersonUpdateDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonStatusDraft {
    pub req: PersonStatusCommand,
    pub key: String,
}

pub fn plan_person_status(
    current: &Option<PersonStatusDraft>,
    facts: &PersonDirectoryFacts,
    target: &str,
    asked_id: &str,
) -> Option<PersonStatusDraft> {
    if facts.person_id != asked_id || !can_set_person_status(facts, target) {
        return None;
    }
    let req = PersonStatusCommand {
        id: facts.person_id.clone(),
        status: target.to_owned(),
        expected_version: facts.version,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-person-status")?;
    Some(PersonStatusDraft { req, key })
}

fn person_select_field(
    label: &str,
    id: &str,
    value: &str,
    options: &[&str],
    on: Callback<String>,
) -> Element {
    rsx! {
        div { class: "ppl-field",
            label { class: "ppl-label", r#for: "{id}", "{label}" }
            select {
                id: "{id}",
                class: "ppl-input",
                value: "{value}",
                onchange: move |event| on.call(event.value()),
                for option in options.iter() {
                    option { key: "{option}", value: "{option}", "{option}" }
                }
            }
        }
    }
}

fn person_form_fields(
    form: &PersonForm,
    prefix: &str,
    set_legal: Callback<String>,
    set_preferred: Callback<String>,
    set_email: Callback<String>,
    set_phone: Callback<String>,
    set_work_email: Callback<String>,
    set_work_phone: Callback<String>,
    set_country: Callback<String>,
    set_branch: Callback<String>,
    set_department: Callback<String>,
    set_job: Callback<String>,
    set_employment: Callback<String>,
    set_start: Callback<String>,
    set_currency: Callback<String>,
    set_manager: Callback<String>,
    set_level: Callback<String>,
    set_position: Callback<String>,
    set_reason: Callback<String>,
) -> Element {
    let legal_id = format!("{prefix}-legal");
    let preferred_id = format!("{prefix}-preferred");
    let email_id = format!("{prefix}-email");
    let phone_id = format!("{prefix}-phone");
    let work_email_id = format!("{prefix}-work-email");
    let work_phone_id = format!("{prefix}-work-phone");
    let country_id = format!("{prefix}-country");
    let branch_id = format!("{prefix}-branch");
    let department_id = format!("{prefix}-department");
    let job_id = format!("{prefix}-job");
    let employment_id = format!("{prefix}-employment");
    let start_id = format!("{prefix}-start");
    let currency_id = format!("{prefix}-currency");
    let manager_id = format!("{prefix}-manager");
    let level_id = format!("{prefix}-level");
    let position_id = format!("{prefix}-position");
    let reason_id = format!("{prefix}-reason");
    rsx! {
        {roster_text_field("Legal name", &legal_id, &form.legal_name, "text", "", set_legal)}
        {roster_text_field("Preferred name (optional)", &preferred_id, &form.preferred_name, "text", "", set_preferred)}
        {roster_text_field("Email", &email_id, &form.email, "email", "", set_email)}
        {roster_text_field("Phone (optional)", &phone_id, &form.phone, "text", "", set_phone)}
        {roster_text_field("Work email (optional)", &work_email_id, &form.work_email, "email", "", set_work_email)}
        {roster_text_field("Work phone (optional)", &work_phone_id, &form.work_phone, "text", "", set_work_phone)}
        {roster_text_field("Country code", &country_id, &form.country_code, "text", "TH", set_country)}
        {roster_text_field("Branch ID", &branch_id, &form.branch_id, "text", "", set_branch)}
        {roster_text_field("Department ID (optional)", &department_id, &form.department_id, "text", "", set_department)}
        {roster_text_field("Job title", &job_id, &form.job_title, "text", "", set_job)}
        {person_select_field("Employment type", &employment_id, &form.employment_type, &PERSON_EMPLOYMENT_TYPES, set_employment)}
        {roster_text_field("Start date", &start_id, &form.start_date, "text", "YYYY-MM-DD", set_start)}
        {person_select_field("Currency", &currency_id, &form.currency, &PERSON_CURRENCIES, set_currency)}
        {roster_text_field("Manager person ID (optional)", &manager_id, &form.manager_person_id, "text", "", set_manager)}
        {roster_text_field("Level ID (optional)", &level_id, &form.level_id, "text", "", set_level)}
        {roster_text_field("Position ID (optional)", &position_id, &form.position_id, "text", "", set_position)}
        {roster_text_field("Reason (optional)", &reason_id, &form.reason, "text", "", set_reason)}
    }
}

#[allow(non_snake_case)]
pub fn PersonCreate(port: Arc<dyn PeoplePort>, on_created: Callback<()>) -> Element {
    let mut form = use_signal(|| PersonForm::new());
    let mut touched = use_signal(|| false);
    let mut held = use_signal(|| None::<PersonCreateDraft>);
    let first = port.clone();
    let created = use_resource(move || {
        let p = first.clone();
        async move {
            match held.read().clone() {
                Some(draft) => {
                    let result = p.create_person(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let held_now = held.read().clone();
    let got_created = created.read();
    let created_paired = (*got_created).clone().flatten();
    let create_result = match (&created_paired, &held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let saved_new: Option<PersonSaved> = match &create_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let create_error: Option<PeopleError> = match &create_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let creating = held_now.is_some() && create_result.is_none();
    let form_now = form.read().clone();
    let hint = if touched.read().clone() {
        form_now.error()
    } else {
        None
    };
    let submit = {
        let mut held = held;
        let mut created = created;
        Callback::new(move |_: ()| {
            let form_now = form.read().clone();
            let held_now = held.read().clone();
            match plan_person_create(&held_now, &form_now) {
                Some(draft) => {
                    held.set(Some(draft));
                    let mut r = created;
                    r.restart();
                }
                None => {}
            }
        })
    };
    let retry = {
        let mut created = created;
        Callback::new(move |_: ()| {
            let mut r = created;
            r.restart();
        })
    };
    let reset = {
        let mut held = held;
        Callback::new(move |_: ()| {
            form.set(PersonForm::new());
            touched.set(false);
            held.set(None);
        })
    };
    let refresh = {
        let on_created = on_created;
        Callback::new(move |_: ()| on_created.call(()))
    };
    rsx! {
        section { class: "ppl-card", aria_label: "Add person",
            h2 { class: "ppl-h2", "Add person" }
            div { class: "ppl-fields",
                {person_form_fields(
                    &form_now,
                    "ppl-person-new",
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.legal_name = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.preferred_name = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.email = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.phone = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.work_email = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.work_phone = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.country_code = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.branch_id = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.department_id = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.job_title = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.employment_type = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.start_date = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.currency = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.manager_person_id = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.level_id = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.position_id = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                    {
                        let mut form = form;
                        let mut touched = touched;
                        Callback::new(move |v: String| {
                            let mut f = form.read().clone();
                            f.reason = v;
                            form.set(f);
                            touched.set(true);
                        })
                    },
                )}
            }
            if let Some(text) = &hint {
                p { class: "ppl-muted", aria_live: "polite", "{text}" }
            }
            div { class: "ppl-form-actions",
                button {
                    class: "ppl-btn",
                    disabled: creating || !form_now.ok(),
                    onclick: move |_| submit.call(()),
                    "Create person"
                }
            }
            if let Some(done) = &saved_new {
                p {
                    class: "ppl-muted",
                    aria_live: "polite",
                    "Created — {done.id} (version {done.version})"
                }
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        onclick: move |_| refresh.call(()),
                        "Refresh people list"
                    }
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        onclick: move |_| reset.call(()),
                        "Add another person"
                    }
                }
            }
            if let Some(error) = &create_error {
                {fail_block(error, retry)}
            }
        }
    }
}

fn person_field_setter(
    mut edit: Signal<Option<PersonForm>>,
    base: PersonForm,
    apply: fn(&mut PersonForm, String),
) -> Callback<String> {
    Callback::new(move |value: String| {
        let mut form = base.clone();
        apply(&mut form, value);
        edit.set(Some(form));
    })
}

#[allow(non_snake_case)]
pub fn PersonManageForm(port: Arc<dyn PeoplePort>, id: String) -> Element {
    let mut edit = use_signal(|| None::<PersonForm>);
    let mut update_held = use_signal(|| None::<PersonUpdateDraft>);
    let mut status_held = use_signal(|| None::<PersonStatusDraft>);
    let first = port.clone();
    let want = id.clone();
    let facts = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_person_directory(&want).await }
    });
    let second = port.clone();
    let updated = use_resource(move || {
        let p = second.clone();
        async move {
            match update_held.read().clone() {
                Some(draft) => {
                    let result = p.update_person(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let third = port.clone();
    let statused = use_resource(move || {
        let p = third.clone();
        async move {
            match status_held.read().clone() {
                Some(draft) => {
                    let result = p.set_person_status(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got_facts = facts.read();
    let facts_view = view((*got_facts).as_ref());
    let facts_now: Option<PersonDirectoryFacts> = match &facts_view {
        View::Ready(facts) if facts.person_id == id => Some((*facts).clone()),
        _ => None,
    };
    let form_now = match (edit.read().clone(), &facts_now) {
        (Some(form), _) => form,
        (None, Some(facts)) => PersonForm::from_facts(facts),
        (None, None) => PersonForm::new(),
    };
    let hint = if edit.read().is_some() {
        form_now.error()
    } else {
        None
    };
    let update_held_now = update_held.read().clone();
    let got_updated = updated.read();
    let updated_paired = (*got_updated).clone().flatten();
    let update_result = match (&updated_paired, &update_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let saved: Option<PersonSaved> = match &update_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let update_error: Option<PeopleError> = match &update_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let updating = update_held_now.is_some() && update_result.is_none();
    let status_held_now = status_held.read().clone();
    let got_status = statused.read();
    let status_paired = (*got_status).clone().flatten();
    let status_result = match (&status_paired, &status_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let status_saved: Option<PersonStatusSaved> = match &status_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let status_error: Option<PeopleError> = match &status_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let status_busy = status_held_now.is_some() && status_result.is_none();
    let actions: Vec<&'static str> = match &facts_now {
        Some(facts) => person_status_actions(facts),
        None => Vec::new(),
    };
    let retry_facts = {
        let mut facts = facts;
        Callback::new(move |_: ()| {
            let mut r = facts;
            r.restart();
        })
    };
    let retry_update = {
        let mut updated = updated;
        Callback::new(move |_: ()| {
            let mut r = updated;
            r.restart();
        })
    };
    let retry_status = {
        let mut statused = statused;
        Callback::new(move |_: ()| {
            let mut r = statused;
            r.restart();
        })
    };
    let submit_update = {
        let mut update_held = update_held;
        let mut updated = updated;
        let facts_now = facts_now.clone();
        let form_now = form_now.clone();
        let asked = id.clone();
        Callback::new(move |_: ()| {
            let Some(facts) = &facts_now else { return };
            let held_now = update_held.read().clone();
            match plan_person_update(&held_now, facts, &form_now, &asked) {
                Some(draft) => {
                    update_held.set(Some(draft));
                    let mut r = updated;
                    r.restart();
                }
                None => {}
            }
        })
    };
    let submit_status = {
        let mut status_held = status_held;
        let mut statused = statused;
        let facts_now = facts_now.clone();
        let asked = id.clone();
        Callback::new(move |target: String| {
            let Some(facts) = &facts_now else { return };
            let held_now = status_held.read().clone();
            match plan_person_status(&held_now, facts, &target, &asked) {
                Some(draft) => {
                    status_held.set(Some(draft));
                    let mut r = statused;
                    r.restart();
                }
                None => {}
            }
        })
    };
    let reload = {
        let mut facts = facts;
        Callback::new(move |_: ()| {
            edit.set(None);
            update_held.set(None);
            status_held.set(None);
            let mut r = facts;
            r.restart();
        })
    };
    rsx! {
        section { class: "ppl-card", aria_label: "Manage person",
            div { class: "ppl-detail-head",
                h2 { class: "ppl-h2", "Manage person" }
                button {
                    class: "ppl-btn ppl-btn-ghost",
                    onclick: move |_| reload.call(()),
                    "Reload person"
                }
            }
            match &facts_view {
                View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry_facts),
                View::Ready(facts) => {
                    if facts.person_id != id {
                        rsx! { p { class: "ppl-muted", "Loading…" } }
                    } else {
                        rsx! {
                            p {
                                class: "ppl-muted",
                                aria_live: "polite",
                                "{facts.legal_name} · {facts.status} · version {facts.version}"
                            }
                            div { class: "ppl-fields",
                                {person_form_fields(
                                    &form_now,
                                    "ppl-person-edit",
                                    person_field_setter(edit, form_now.clone(), |f, v| f.legal_name = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.preferred_name = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.email = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.phone = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.work_email = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.work_phone = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.country_code = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.branch_id = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.department_id = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.job_title = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.employment_type = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.start_date = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.currency = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.manager_person_id = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.level_id = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.position_id = v),
                                    person_field_setter(edit, form_now.clone(), |f, v| f.reason = v),
                                )}
                            }
                            if let Some(text) = &hint {
                                p { class: "ppl-muted", aria_live: "polite", "{text}" }
                            }
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn",
                                    disabled: updating || !form_now.ok() || !can_manage_person_directory(facts),
                                    onclick: move |_| submit_update.call(()),
                                    "Save person"
                                }
                            }
                            if let Some(done) = &saved {
                                p {
                                    class: "ppl-muted",
                                    aria_live: "polite",
                                    "Saved — version {done.version}. Reload the person to continue editing."
                                }
                            }
                            if let Some(error) = &update_error {
                                {fail_block(error, retry_update)}
                            }
                            if !actions.is_empty() {
                                h3 { class: "ppl-h2", "Person status" }
                                div { class: "ppl-form-actions",
                                    for target in actions.clone() {
                                        button {
                                            key: "{target}",
                                            class: "ppl-btn",
                                            disabled: status_busy,
                                            onclick: move |_| submit_status.call(target.to_owned()),
                                            "Set {target}"
                                        }
                                    }
                                }
                            }
                            if let Some(done) = &status_saved {
                                p {
                                    class: "ppl-muted",
                                    aria_live: "polite",
                                    "Status {done.status} — version {done.version}. Reload the person to continue."
                                }
                            }
                            if let Some(error) = &status_error {
                                {fail_block(error, retry_status)}
                            }
                        }
                    }
                }
            }
        }
    }
}

fn mint_key_for(prefix: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("{prefix}:{nonce}");
    if key_ok(&key) { Some(key) } else { None }
}

pub fn pay_groups_of(page: &RunPage) -> Vec<String> {
    distinct(page.items.iter().map(|run| run.pay_group_id.clone()))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunForm {
    pub pay_group_id: String,
    pub country_pack_id: String,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub currency: String,
    pub mode: String,
}

impl RunForm {
    pub fn new() -> Self {
        Self {
            currency: "THB".to_owned(),
            mode: "preview".to_owned(),
            ..Self::default()
        }
    }

    pub fn error(&self) -> Option<String> {
        if self.pay_group_id.trim().is_empty() || self.pay_group_id.trim().len() > 180 {
            return Some("Choose a valid pay group.".to_owned());
        }
        if !self.country_pack_id.trim().is_empty() && self.country_pack_id.trim().len() > 180 {
            return Some("Choose a valid country pack.".to_owned());
        }
        if !valid_date(self.period_start.trim())
            || !valid_date(self.period_end.trim())
            || !valid_date(self.pay_date.trim())
        {
            return Some("Review the period and pay date.".to_owned());
        }
        if self.period_end.trim() < self.period_start.trim() {
            return Some("Review the period and pay date.".to_owned());
        }
        if self.pay_date.trim() < self.period_end.trim() {
            return Some("Review the period and pay date.".to_owned());
        }
        let currency = self.currency.trim();
        if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
            return Some("Use a three-letter currency code.".to_owned());
        }
        if !matches!(self.mode.trim(), "preview" | "production") {
            return Some("Choose a valid payroll mode.".to_owned());
        }
        None
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self) -> RunCreate {
        RunCreate {
            pay_group_id: self.pay_group_id.trim().to_owned(),
            country_pack_id: {
                let pack = self.country_pack_id.trim().to_owned();
                if pack.is_empty() { None } else { Some(pack) }
            },
            period_start: self.period_start.trim().to_owned(),
            period_end: self.period_end.trim().to_owned(),
            pay_date: self.pay_date.trim().to_owned(),
            currency: self.currency.trim().to_owned(),
            mode: self.mode.trim().to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCreateDraft {
    pub req: RunCreate,
    pub key: String,
}

pub fn plan_run_create(current: &Option<RunCreateDraft>, form: &RunForm) -> Option<RunCreateDraft> {
    if !form.ok() {
        return None;
    }
    let req = form.request();
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payroll-run")?;
    Some(RunCreateDraft { req, key })
}

pub fn can_approve_run(run: &Run) -> bool {
    run.state == "in_review" && run.version >= 1 && !run.id.trim().is_empty()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunApproveDraft {
    pub req: RunApprove,
    pub key: String,
}

pub fn plan_run_approve(
    current: &Option<RunApproveDraft>,
    run: &Run,
    asked_id: &str,
) -> Option<RunApproveDraft> {
    if run.id != asked_id || !can_approve_run(run) {
        return None;
    }
    let req = RunApprove {
        id: run.id.clone(),
        expected_version: run.version,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payroll-approve")?;
    Some(RunApproveDraft { req, key })
}

pub fn can_calculate_run(detail: &RunDetail) -> bool {
    matches!(
        detail.state.as_str(),
        "draft" | "calculating" | "preview" | "failed"
    ) && matches!(
        detail.mode.as_str(),
        "preview" | "final_pay" | "production"
    ) && detail.adjustment_of_run_id.is_none()
        && detail.version >= 1
        && !detail.id.trim().is_empty()
}

pub fn can_submit_run_review(detail: &RunDetail) -> bool {
    detail.state == "preview"
        && detail.version >= 1
        && !detail.id.trim().is_empty()
        && detail
            .input_digest
            .as_deref()
            .is_some_and(run_digest_ok)
}

pub fn can_post_run(detail: &RunDetail) -> bool {
    detail.state == "approved"
        && detail.version >= 1
        && !detail.id.trim().is_empty()
        && detail.input_digest.is_some()
        && detail.approved_by.is_some()
        && detail.submitted_by != detail.approved_by
}

pub fn can_cancel_run(detail: &RunDetail) -> bool {
    matches!(
        detail.state.as_str(),
        "draft" | "calculating" | "preview" | "failed"
    ) && detail.mode != "final_pay"
        && detail.submitted_by.is_none()
        && detail.approved_by.is_none()
        && detail.posted_by.is_none()
        && detail.version >= 1
        && !detail.id.trim().is_empty()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCalculateDraft {
    pub req: RunCalculate,
    pub key: String,
}

pub fn plan_run_calculate(
    current: &Option<RunCalculateDraft>,
    detail: &RunDetail,
    asked_id: &str,
) -> Option<RunCalculateDraft> {
    if detail.id != asked_id || !can_calculate_run(detail) {
        return None;
    }
    let req = RunCalculate {
        id: detail.id.clone(),
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payroll-calculate")?;
    Some(RunCalculateDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunSubmitReviewDraft {
    pub req: RunSubmitReview,
    pub key: String,
}

pub fn plan_run_submit_review(
    current: &Option<RunSubmitReviewDraft>,
    detail: &RunDetail,
    asked_id: &str,
) -> Option<RunSubmitReviewDraft> {
    if detail.id != asked_id || !can_submit_run_review(detail) {
        return None;
    }
    let req = RunSubmitReview {
        id: detail.id.clone(),
        expected_version: detail.version,
        input_digest: detail.input_digest.clone()?,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payroll-submit-review")?;
    Some(RunSubmitReviewDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCancelDraft {
    pub req: RunCancel,
    pub key: String,
}

pub fn plan_run_cancel(
    current: &Option<RunCancelDraft>,
    detail: &RunDetail,
    asked_id: &str,
    reason: &str,
) -> Option<RunCancelDraft> {
    if detail.id != asked_id || !can_cancel_run(detail) {
        return None;
    }
    let reason = reason.trim().to_owned();
    if reason.len() < 8 || reason.len() > 1000 {
        return None;
    }
    let req = RunCancel {
        id: detail.id.clone(),
        expected_version: detail.version,
        reason,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payroll-cancel")?;
    Some(RunCancelDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunPostDraft {
    pub req: RunPost,
    pub key: String,
}

pub fn plan_run_post(
    current: &Option<RunPostDraft>,
    detail: &RunDetail,
    asked_id: &str,
    entry_date: &str,
) -> Option<RunPostDraft> {
    if detail.id != asked_id || !can_post_run(detail) {
        return None;
    }
    let entry_date = entry_date.trim();
    let entry_date = if entry_date.is_empty() {
        None
    } else if valid_date(entry_date) {
        Some(entry_date.to_owned())
    } else {
        return None;
    };
    let req = RunPost {
        id: detail.id.clone(),
        expected_version: detail.version,
        entry_date,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payroll-post")?;
    Some(RunPostDraft { req, key })
}

fn run_approve_view(
    run: &Run,
    approved: Option<&RunApproved>,
    error: Option<&PeopleError>,
    busy: bool,
    approve: Callback<()>,
    retry: Callback<()>,
) -> Element {
    rsx! {
        if can_approve_run(run) {
            div { class: "ppl-form-actions",
                button {
                    class: "ppl-btn",
                    disabled: busy,
                    onclick: move |_| approve.call(()),
                    "Approve payroll run"
                }
            }
        }
        if let Some(done) = approved {
            p { class: "ppl-muted", aria_live: "polite", "Approved — {done.status} (version {done.version})" }
        }
        if let Some(error) = error {
            {fail_block(error, retry)}
        }
    }
}

fn run_calculate_view(
    show: bool,
    done: Option<&RunCalculated>,
    error: Option<&PeopleError>,
    busy: bool,
    act: Callback<()>,
    retry: Callback<()>,
) -> Element {
    rsx! {
        if show {
            div { class: "ppl-form-actions",
                button {
                    class: "ppl-btn",
                    disabled: busy,
                    onclick: move |_| act.call(()),
                    "Calculate preview"
                }
            }
        }
        if let Some(done) = done {
            p { class: "ppl-muted", aria_live: "polite", "Calculated — {done.status} (version {done.version}, {done.headcount} people)" }
        }
        if let Some(error) = error {
            {fail_block(error, retry)}
        }
    }
}

fn run_submit_view(
    show: bool,
    done: Option<&RunSubmitted>,
    error: Option<&PeopleError>,
    busy: bool,
    act: Callback<()>,
    retry: Callback<()>,
) -> Element {
    rsx! {
        if show {
            div { class: "ppl-form-actions",
                button {
                    class: "ppl-btn",
                    disabled: busy,
                    onclick: move |_| act.call(()),
                    "Submit for review"
                }
            }
        }
        if let Some(done) = done {
            p { class: "ppl-muted", aria_live: "polite", "Submitted for review — {done.status} (version {done.version})" }
        }
        if let Some(error) = error {
            {fail_block(error, retry)}
        }
    }
}

fn run_post_view(
    show: bool,
    done: Option<&RunPosted>,
    error: Option<&PeopleError>,
    busy: bool,
    act: Callback<()>,
    retry: Callback<()>,
) -> Element {
    rsx! {
        if show {
            div { class: "ppl-form-actions",
                button {
                    class: "ppl-btn",
                    disabled: busy,
                    onclick: move |_| act.call(()),
                    "Post payroll run"
                }
            }
        }
        if let Some(done) = done {
            p { class: "ppl-muted", aria_live: "polite", "Posted — {done.status} (version {done.version}, journal {done.journal_id})" }
        }
        if let Some(error) = error {
            {fail_block(error, retry)}
        }
    }
}

#[allow(non_snake_case)]
pub fn RunList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_runs().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(String::new);
    let mut state_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let mut pg_text = use_signal(String::new);
    let mut pack_text = use_signal(String::new);
    let mut pstart_text = use_signal(String::new);
    let mut pend_text = use_signal(String::new);
    let mut ppay_text = use_signal(String::new);
    let mut curr_text = use_signal(|| "THB".to_owned());
    let mut mode_pick = use_signal(|| "preview".to_owned());
    let mut run_held = use_signal(|| None::<RunCreateDraft>);
    let mut run_error = use_signal(String::new);
    let mut approve_held = use_signal(|| None::<RunApproveDraft>);
    let mut approve_error = use_signal(String::new);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_run(&id).await,
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let run_create = use_resource(move || {
        let p = third.clone();
        async move {
            match run_held.read().clone() {
                Some(draft) => {
                    let result = p.create_run(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let fourth = port.clone();
    let run_approve = use_resource(move || {
        let p = fourth.clone();
        async move {
            match approve_held.read().clone() {
                Some(draft) => {
                    let result = p.approve_run(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = list.read();
    let query_text = query.read().clone();
    let state_text = state_pick.read().clone();
    let filtered_active = !query_text.trim().is_empty() || !state_text.trim().is_empty();
    let (page_runs, state_options) = match view((*got).as_ref()) {
        View::Ready(page) => (
            filter_runs(page, &query_text, &state_text),
            run_states_of(page),
        ),
        _ => (Vec::new(), Vec::new()),
    };
    let total = match view((*got).as_ref()) {
        View::Ready(page) => page.items.len(),
        _ => 0,
    };
    let filtered_total = page_runs.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(_) => (
            page_slice(&page_runs, page_now)
                .iter()
                .map(run_row)
                .collect::<Vec<Row>>(),
            None,
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        state_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let pay_groups = match view((*got).as_ref()) {
        View::Ready(page) => pay_groups_of(page),
        _ => Vec::new(),
    };
    let run_form = RunForm {
        pay_group_id: pg_text.read().clone(),
        country_pack_id: pack_text.read().clone(),
        period_start: pstart_text.read().clone(),
        period_end: pend_text.read().clone(),
        pay_date: ppay_text.read().clone(),
        currency: curr_text.read().clone(),
        mode: mode_pick.read().clone(),
    };
    let run_held_now = run_held.read().clone();
    let got_run_create = run_create.read();
    let run_create_paired = (*got_run_create).clone().flatten();
    let run_create_result = match (&run_create_paired, &run_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let run_created = match &run_create_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let run_create_call_error = match &run_create_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let run_creating = run_held_now.is_some() && run_create_result.is_none();
    let run_note = run_error.read().clone();
    let approve_held_now = approve_held.read().clone();
    let got_approve = run_approve.read();
    let approve_paired = (*got_approve).clone().flatten();
    let approve_result = match (&approve_paired, &approve_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let approved_done = match &approve_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let approve_call_error = match &approve_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let approving = approve_held_now.is_some() && approve_result.is_none();
    let approve_note = approve_error.read().clone();
    let detail_run_now = match view((*got_record).as_ref()) {
        View::Ready(Some(run)) => Some(run.clone()),
        _ => None,
    };
    let submit_run_now = {
        let form_now = run_form.clone();
        let create_res = run_create;
        Callback::new(move |_: ()| {
            if run_held.read().is_some() && (*create_res.read()).is_none() {
                return;
            }
            run_error.set(String::new());
            let held_now = run_held.read().clone();
            match plan_run_create(&held_now, &form_now) {
                Some(draft) => {
                    run_held.set(Some(draft));
                    let mut r = create_res;
                    r.restart();
                }
                None => {
                    run_error.set("Review the payroll run details and try again.".to_owned());
                }
            }
        })
    };
    let approve_run_now = {
        let run_now = detail_run_now.clone();
        let want_now = want.clone();
        let approve_res = run_approve;
        Callback::new(move |_: ()| {
            if approve_held.read().is_some() && (*approve_res.read()).is_none() {
                return;
            }
            approve_error.set(String::new());
            let (Some(run_val), Some(want_id)) = (run_now.clone(), want_now.clone()) else {
                return;
            };
            let held_now = approve_held.read().clone();
            match plan_run_approve(&held_now, &run_val, &want_id) {
                Some(draft) => {
                    approve_held.set(Some(draft));
                    let mut r = approve_res;
                    r.restart();
                }
                None => {
                    approve_error.set("Reload the payroll run before approving it.".to_owned());
                }
            }
        })
    };
    let retry_approve = Callback::new(move |_: ()| {
        let mut r = run_approve;
        r.restart();
    });
    let retry_run_create = Callback::new(move |_: ()| {
        let mut r = run_create;
        r.restart();
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Payroll runs", &holding_slug)}
            section { class: "ppl-card", aria_label: "New payroll run",
                h2 { class: "ppl-h2", "New payroll run" }
                div { class: "ppl-fields",
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-run-pg", "Pay group" }
                        input {
                            id: "ppl-run-pg",
                            class: "ppl-input",
                            list: "ppl-run-pgs",
                            value: "{run_form.pay_group_id}",
                            oninput: move |event| pg_text.set(event.value()),
                        }
                        datalist { id: "ppl-run-pgs",
                            for group in pay_groups.clone() {
                                option { key: "{group}", value: "{group}" }
                            }
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-run-pack", "Country pack (optional)" }
                        input {
                            id: "ppl-run-pack",
                            class: "ppl-input",
                            value: "{run_form.country_pack_id}",
                            oninput: move |event| pack_text.set(event.value()),
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-run-start", "Period start" }
                        input {
                            id: "ppl-run-start",
                            class: "ppl-input",
                            r#type: "date",
                            value: "{run_form.period_start}",
                            oninput: move |event| pstart_text.set(event.value()),
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-run-end", "Period end" }
                        input {
                            id: "ppl-run-end",
                            class: "ppl-input",
                            r#type: "date",
                            value: "{run_form.period_end}",
                            oninput: move |event| pend_text.set(event.value()),
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-run-pay", "Pay date" }
                        input {
                            id: "ppl-run-pay",
                            class: "ppl-input",
                            r#type: "date",
                            value: "{run_form.pay_date}",
                            oninput: move |event| ppay_text.set(event.value()),
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-run-curr", "Currency" }
                        input {
                            id: "ppl-run-curr",
                            class: "ppl-input",
                            value: "{run_form.currency}",
                            oninput: move |event| curr_text.set(event.value()),
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-run-mode", "Mode" }
                        select {
                            id: "ppl-run-mode",
                            class: "ppl-input",
                            value: "{run_form.mode}",
                            onchange: move |event| mode_pick.set(event.value()),
                            option { value: "preview", "Preview" }
                            option { value: "production", "Production" }
                        }
                    }
                }
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn",
                        disabled: run_creating,
                        onclick: move |_| submit_run_now.call(()),
                        "Create payroll run"
                    }
                }
                if !run_note.is_empty() {
                    p { class: "ppl-error", role: "alert", "{run_note}" }
                }
                if let Some(done) = &run_created {
                    p { class: "ppl-muted", aria_live: "polite", "Created payroll run {done.id} — {done.status} (version {done.version})" }
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        onclick: move |_| retry_list.call(()),
                        "Reload runs"
                    }
                }
                if let Some(error) = &run_create_call_error {
                    {fail_block(error, retry_run_create)}
                }
            }
            section { class: "ppl-card", aria_label: "Payroll runs",
                h2 { class: "ppl-h2", "Payroll runs" }
                if waiting {
                    p { class: "ppl-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && total > 0 {
                    div { class: "ppl-filters", role: "search",
                        div { class: "ppl-filter",
                            label { class: "ppl-label", r#for: "ppl-run-search", "Search payroll runs" }
                            input {
                                id: "ppl-run-search",
                                class: "ppl-input",
                                r#type: "search",
                                placeholder: "Period, pay date, currency or state",
                                value: "{query_text}",
                                oninput: move |event| {
                                    query.set(event.value());
                                    page_no.set(0);
                                },
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Escape) {
                                        query.set(String::new());
                                        page_no.set(0);
                                    }
                                },
                            }
                        }
                        if state_options.len() > 1 {
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-run-state", "State" }
                                select {
                                    id: "ppl-run-state",
                                    class: "ppl-input",
                                    value: "{state_text}",
                                    onchange: move |event| {
                                        state_pick.set(event.value());
                                        page_no.set(0);
                                    },
                                    option { value: "", "All states" }
                                    for state in state_options.clone() {
                                        option { key: "{state}", value: "{state}", "{state}" }
                                    }
                                }
                            }
                        }
                        if filtered_active {
                            button {
                                class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                onclick: move |_| clear_filters.call(()),
                                "Clear search"
                            }
                        }
                    }
                    p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} payroll runs" }
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No payroll runs yet" }
                        p { class: "ppl-muted", "New payroll runs will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && rows.is_empty() {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No payroll runs match" }
                        p { class: "ppl-muted", "Try a different search or clear the filters." }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| clear_filters.call(()),
                            "Clear search"
                        }
                    }
                }
                div { class: "ppl-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ppl-row ppl-row-active" } else { "ppl-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "ppl-row-title", "{row.title}" }
                                span { class: "ppl-row-sub", "{row.sub}" }
                            }
                            span { class: "ppl-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() {
                    {pager(filtered_total, page_now, prev_page, next_page)}
                }
            }
            if let Some(id) = &want {
                section { class: "ppl-card ppl-detail", aria_label: "Payroll run record",
                    div { class: "ppl-detail-head",
                        h2 { class: "ppl-h2", "Payroll run {id}" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| picked.set(None),
                            "Close"
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(run)) => {
                            if !selected_run(run, id) {
                                rsx! { p { class: "ppl-muted", "Loading…" } }
                            } else {
                                rsx! {
                                    {run_detail(run)}
                                    if !approve_note.is_empty() {
                                        p { class: "ppl-error", role: "alert", "{approve_note}" }
                                    }
                                    {run_approve_view(
                                        run,
                                        approved_done.as_ref().filter(|done| done.id == run.id),
                                        approve_call_error.as_ref(),
                                        approving,
                                        approve_run_now,
                                        retry_approve,
                                    )}
                                }
                            }
                        }
                        View::Ready(None) => not_found("Payroll run not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RunRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_run(&want).await }
    });
    let mut approve_held = use_signal(|| None::<RunApproveDraft>);
    let mut approve_error = use_signal(String::new);
    let second = port.clone();
    let run_approve = use_resource(move || {
        let p = second.clone();
        async move {
            match approve_held.read().clone() {
                Some(draft) => {
                    let result = p.approve_run(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let third = port.clone();
    let want_detail = id.clone();
    let detail_res = use_resource(move || {
        let p = third.clone();
        let want = want_detail.clone();
        async move { p.get_run_detail(&want).await }
    });
    let mut calc_held = use_signal(|| None::<RunCalculateDraft>);
    let mut calc_error = use_signal(String::new);
    let fourth = port.clone();
    let run_calc = use_resource(move || {
        let p = fourth.clone();
        async move {
            match calc_held.read().clone() {
                Some(draft) => {
                    let result = p.calculate_run(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut submit_held = use_signal(|| None::<RunSubmitReviewDraft>);
    let mut submit_error = use_signal(String::new);
    let fifth = port.clone();
    let run_submit = use_resource(move || {
        let p = fifth.clone();
        async move {
            match submit_held.read().clone() {
                Some(draft) => {
                    let result = p.submit_run_review(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut cancel_held = use_signal(|| None::<RunCancelDraft>);
    let mut cancel_error = use_signal(String::new);
    let mut cancel_reason = use_signal(String::new);
    let sixth = port.clone();
    let run_cancel = use_resource(move || {
        let p = sixth.clone();
        async move {
            match cancel_held.read().clone() {
                Some(draft) => {
                    let result = p.cancel_run(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut post_held = use_signal(|| None::<RunPostDraft>);
    let mut post_error = use_signal(String::new);
    let mut post_entry = use_signal(String::new);
    let seventh = port.clone();
    let run_post = use_resource(move || {
        let p = seventh.clone();
        async move {
            match post_held.read().clone() {
                Some(draft) => {
                    let result = p.post_run(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = record.read();
    let got_detail = detail_res.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let approve_held_now = approve_held.read().clone();
    let got_approve = run_approve.read();
    let approve_paired = (*got_approve).clone().flatten();
    let approve_result = match (&approve_paired, &approve_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let approved_done = match &approve_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let approve_call_error = match &approve_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let approving = approve_held_now.is_some() && approve_result.is_none();
    let approve_note = approve_error.read().clone();
    let detail_run_now = match view((*got).as_ref()) {
        View::Ready(Some(run)) => Some(run.clone()),
        _ => None,
    };
    let approve_run_now = {
        let run_now = detail_run_now.clone();
        let want_now = id.clone();
        let approve_res = run_approve;
        Callback::new(move |_: ()| {
            if approve_held.read().is_some() && (*approve_res.read()).is_none() {
                return;
            }
            approve_error.set(String::new());
            let Some(run_val) = run_now.clone() else {
                return;
            };
            let held_now = approve_held.read().clone();
            match plan_run_approve(&held_now, &run_val, &want_now) {
                Some(draft) => {
                    approve_held.set(Some(draft));
                    let mut r = approve_res;
                    r.restart();
                }
                None => {
                    approve_error.set("Reload the payroll run before approving it.".to_owned());
                }
            }
        })
    };
    let retry_approve = Callback::new(move |_: ()| {
        let mut r = run_approve;
        r.restart();
    });
    let detail_now = match view((*got_detail).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let calc_held_now = calc_held.read().clone();
    let got_calc = run_calc.read();
    let calc_paired = (*got_calc).clone().flatten();
    let calc_result = match (&calc_paired, &calc_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let calc_done = match &calc_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let calc_call_error = match &calc_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let calculating = calc_held_now.is_some() && calc_result.is_none();
    let calc_note = calc_error.read().clone();
    let submit_held_now = submit_held.read().clone();
    let got_submit = run_submit.read();
    let submit_paired = (*got_submit).clone().flatten();
    let submit_result = match (&submit_paired, &submit_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let submit_done = match &submit_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let submit_call_error = match &submit_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let submitting = submit_held_now.is_some() && submit_result.is_none();
    let submit_note = submit_error.read().clone();
    let cancel_held_now = cancel_held.read().clone();
    let got_cancel = run_cancel.read();
    let cancel_paired = (*got_cancel).clone().flatten();
    let cancel_result = match (&cancel_paired, &cancel_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let cancel_done = match &cancel_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let cancel_call_error = match &cancel_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let cancelling = cancel_held_now.is_some() && cancel_result.is_none();
    let cancel_note = cancel_error.read().clone();
    let cancel_reason_text = cancel_reason.read().clone();
    let post_held_now = post_held.read().clone();
    let got_post = run_post.read();
    let post_paired = (*got_post).clone().flatten();
    let post_result = match (&post_paired, &post_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let post_done = match &post_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let post_call_error = match &post_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let posting = post_held_now.is_some() && post_result.is_none();
    let post_note = post_error.read().clone();
    let post_entry_text = post_entry.read().clone();
    let submit_calc_now = {
        let detail_now = detail_now.clone();
        let want_now = id.clone();
        let calc_res = run_calc;
        Callback::new(move |_: ()| {
            if calc_held.read().is_some() && (*calc_res.read()).is_none() {
                return;
            }
            calc_error.set(String::new());
            let Some(detail_val) = detail_now.clone() else {
                return;
            };
            let held_now = calc_held.read().clone();
            match plan_run_calculate(&held_now, &detail_val, &want_now) {
                Some(draft) => {
                    calc_held.set(Some(draft));
                    let mut r = calc_res;
                    r.restart();
                }
                None => {
                    calc_error.set("Reload the payroll run before calculating it.".to_owned());
                }
            }
        })
    };
    let submit_review_now = {
        let detail_now = detail_now.clone();
        let want_now = id.clone();
        let submit_res = run_submit;
        Callback::new(move |_: ()| {
            if submit_held.read().is_some() && (*submit_res.read()).is_none() {
                return;
            }
            submit_error.set(String::new());
            let Some(detail_val) = detail_now.clone() else {
                return;
            };
            let held_now = submit_held.read().clone();
            match plan_run_submit_review(&held_now, &detail_val, &want_now) {
                Some(draft) => {
                    submit_held.set(Some(draft));
                    let mut r = submit_res;
                    r.restart();
                }
                None => {
                    submit_error
                        .set("Refresh the payroll preview before submitting review.".to_owned());
                }
            }
        })
    };
    let submit_cancel_now = {
        let detail_now = detail_now.clone();
        let want_now = id.clone();
        let cancel_res = run_cancel;
        Callback::new(move |_: ()| {
            if cancel_held.read().is_some() && (*cancel_res.read()).is_none() {
                return;
            }
            cancel_error.set(String::new());
            let Some(detail_val) = detail_now.clone() else {
                return;
            };
            let reason_now = cancel_reason.read().clone();
            let held_now = cancel_held.read().clone();
            match plan_run_cancel(&held_now, &detail_val, &want_now, &reason_now) {
                Some(draft) => {
                    cancel_held.set(Some(draft));
                    let mut r = cancel_res;
                    r.restart();
                }
                None => {
                    cancel_error.set("Review the cancellation reason before continuing.".to_owned());
                }
            }
        })
    };
    let submit_post_now = {
        let detail_now = detail_now.clone();
        let want_now = id.clone();
        let post_res = run_post;
        Callback::new(move |_: ()| {
            if post_held.read().is_some() && (*post_res.read()).is_none() {
                return;
            }
            post_error.set(String::new());
            let Some(detail_val) = detail_now.clone() else {
                return;
            };
            let entry_now = post_entry.read().clone();
            let held_now = post_held.read().clone();
            match plan_run_post(&held_now, &detail_val, &want_now, &entry_now) {
                Some(draft) => {
                    post_held.set(Some(draft));
                    let mut r = post_res;
                    r.restart();
                }
                None => {
                    post_error.set("Reload the payroll run before posting it.".to_owned());
                }
            }
        })
    };
    let retry_calc = Callback::new(move |_: ()| {
        let mut r = run_calc;
        r.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut r = run_submit;
        r.restart();
    });
    let retry_cancel = Callback::new(move |_: ()| {
        let mut r = run_cancel;
        r.restart();
    });
    let retry_post = Callback::new(move |_: ()| {
        let mut r = run_post;
        r.restart();
    });
    let reload_run = Callback::new(move |_: ()| {
        approve_held.set(None);
        calc_held.set(None);
        submit_held.set(None);
        cancel_held.set(None);
        post_held.set(None);
        approve_error.set(String::new());
        calc_error.set(String::new());
        submit_error.set(String::new());
        cancel_error.set(String::new());
        post_error.set(String::new());
        let mut r = record;
        r.restart();
        let mut d = detail_res;
        d.restart();
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Payroll run", &holding_slug)}
            section { class: "ppl-card", aria_label: "Payroll run record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(run)) => {
                        if !selected_run(run, &id) {
                            rsx! { p { class: "ppl-muted", "Loading…" } }
                        } else {
                            rsx! {
                                {run_detail(run)}
                                div { class: "ppl-form-actions",
                                    button {
                                        class: "ppl-btn ppl-btn-ghost",
                                        onclick: move |_| reload_run.call(()),
                                        "Reload payroll run"
                                    }
                                }
                                if !approve_note.is_empty() {
                                    p { class: "ppl-error", role: "alert", "{approve_note}" }
                                }
                                {run_approve_view(
                                    run,
                                    approved_done.as_ref().filter(|done| done.id == run.id),
                                    approve_call_error.as_ref(),
                                    approving,
                                    approve_run_now,
                                    retry_approve,
                                )}
                                if let Some(detail) = &detail_now {
                                    if detail.id == run.id {
                                        p { class: "ppl-muted", "Mode: {detail.mode}" }
                                        if !calc_note.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{calc_note}" }
                                        }
                                        {run_calculate_view(
                                            can_calculate_run(detail),
                                            calc_done.as_ref().filter(|done| done.id == run.id),
                                            calc_call_error.as_ref(),
                                            calculating,
                                            submit_calc_now,
                                            retry_calc,
                                        )}
                                        if !submit_note.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{submit_note}" }
                                        }
                                        {run_submit_view(
                                            can_submit_run_review(detail),
                                            submit_done.as_ref().filter(|done| done.id == run.id),
                                            submit_call_error.as_ref(),
                                            submitting,
                                            submit_review_now,
                                            retry_submit,
                                        )}
                                        if can_cancel_run(detail) {
                                            div { class: "ppl-fields",
                                                div { class: "ppl-field",
                                                    label { class: "ppl-label", r#for: "ppl-run-cancel-reason", "Cancellation reason" }
                                                    textarea {
                                                        id: "ppl-run-cancel-reason",
                                                        class: "ppl-input ppl-textarea",
                                                        value: "{cancel_reason_text}",
                                                        placeholder: "Explain why this payroll run should be cancelled.",
                                                        oninput: move |event| cancel_reason.set(event.value()),
                                                    }
                                                }
                                            }
                                            div { class: "ppl-form-actions",
                                                button {
                                                    class: "ppl-btn",
                                                    disabled: cancelling,
                                                    onclick: move |_| submit_cancel_now.call(()),
                                                    "Cancel payroll run"
                                                }
                                            }
                                        }
                                        if !cancel_note.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{cancel_note}" }
                                        }
                                        if let Some(done) = &cancel_done {
                                            p { class: "ppl-muted", aria_live: "polite", "Cancelled — {done.status} (version {done.version})" }
                                        }
                                        if let Some(error) = &cancel_call_error {
                                            {fail_block(error, retry_cancel)}
                                        }
                                        if can_post_run(detail) {
                                            div { class: "ppl-fields",
                                                div { class: "ppl-field",
                                                    label { class: "ppl-label", r#for: "ppl-run-post-entry", "Posting entry date (optional)" }
                                                    input {
                                                        id: "ppl-run-post-entry",
                                                        class: "ppl-input",
                                                        r#type: "date",
                                                        value: "{post_entry_text}",
                                                        oninput: move |event| post_entry.set(event.value()),
                                                    }
                                                }
                                            }
                                        }
                                        if !post_note.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{post_note}" }
                                        }
                                        {run_post_view(
                                            can_post_run(detail),
                                            post_done.as_ref().filter(|done| done.id == run.id),
                                            post_call_error.as_ref(),
                                            posting,
                                            submit_post_now,
                                            retry_post,
                                        )}
                                        if detail.state == "posted" {
                                            {PaymentBatchPanel(port.clone(), run.id.clone())}
                                        }
                                    }
                                }
                            }
                        }
                    }
                    View::Ready(None) => not_found("Payroll run not found"),
                }
            }
        }
    }
}

pub const SEGMENTS: [&str; 3] = ["full", "first_half", "second_half"];

pub fn segment_label(segment: &str) -> String {
    match segment {
        "full" => "Full day".to_owned(),
        "first_half" => "First half".to_owned(),
        "second_half" => "Second half".to_owned(),
        other => other.to_owned(),
    }
}

pub fn units_text(units: f64) -> String {
    if units.fract() == 0.0 {
        format!("{}", units as i64)
    } else {
        format!("{units}")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeaveForm {
    pub leave_type_id: String,
    pub start_date: String,
    pub end_date: String,
    pub start_segment: String,
    pub end_segment: String,
    pub handover_note: String,
}

impl LeaveForm {
    pub fn new() -> Self {
        Self {
            leave_type_id: String::new(),
            start_date: String::new(),
            end_date: String::new(),
            start_segment: "full".to_owned(),
            end_segment: "full".to_owned(),
            handover_note: String::new(),
        }
    }

    pub fn request(&self) -> LeavePreviewRequest {
        LeavePreviewRequest {
            leave_type_id: self.leave_type_id.trim().to_owned(),
            start_date: self.start_date.trim().to_owned(),
            end_date: self.end_date.trim().to_owned(),
            start_segment: self.start_segment.trim().to_owned(),
            end_segment: self.end_segment.trim().to_owned(),
        }
    }

    pub fn error(&self, summary: &LeaveSummary) -> Option<String> {
        if summary.setup_required {
            return Some(summary.setup_message.clone().unwrap_or_else(|| {
                "Leave setup is required before you can request leave.".to_owned()
            }));
        }
        if self.leave_type_id.trim().is_empty() {
            return Some("Choose a leave type.".to_owned());
        }
        if !summary
            .balances
            .iter()
            .any(|balance| balance.id == self.leave_type_id.trim())
        {
            return Some("Choose a leave type that is available to you.".to_owned());
        }
        if !valid_date(self.start_date.trim()) || !valid_date(self.end_date.trim()) {
            return Some("Use valid first and last days.".to_owned());
        }
        if self.end_date.trim() < self.start_date.trim() {
            return Some("Last day must be on or after the first day.".to_owned());
        }
        match date_span(self.start_date.trim(), self.end_date.trim()) {
            Some(span) if span <= 365 => {}
            _ => {
                return Some("A request can cover at most 366 calendar dates.".to_owned());
            }
        }
        if !segment_ok(self.start_segment.trim()) || !segment_ok(self.end_segment.trim()) {
            return Some("Choose a valid day portion.".to_owned());
        }
        if self.handover_note.trim().chars().count() > 2048 {
            return Some("Handover note is too long.".to_owned());
        }
        None
    }

    pub fn ok(&self, summary: &LeaveSummary) -> bool {
        self.error(summary).is_none()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveDraft {
    pub create: LeaveCreate,
    pub key: String,
}

fn mint_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("people-leave:{nonce}");
    if key_ok(&key) { Some(key) } else { None }
}

pub fn evidence_before_submit(preview: &LeavePreview) -> bool {
    preview.evidence_required && preview.evidence_due_stage == "before_submit"
}

pub fn plan_leave(
    current: &Option<LeaveDraft>,
    form: &LeaveForm,
    preview: &LeavePreview,
    submit: bool,
) -> Option<LeaveDraft> {
    if !preview.can_submit {
        return None;
    }
    if submit && evidence_before_submit(preview) {
        return None;
    }
    if preview.leave_type_id != form.leave_type_id.trim() {
        return None;
    }
    let days = preview.days.len() as i64;
    if !(1..=365).contains(&days) {
        return None;
    }
    if !preview.units.is_finite() || preview.units <= 0.0 || preview.units > 365.0 {
        return None;
    }
    if preview.policy_id.trim().is_empty() || !preview.evidence.is_object() {
        return None;
    }
    let create = LeaveCreate {
        leave_type_id: form.leave_type_id.trim().to_owned(),
        start_date: form.start_date.trim().to_owned(),
        end_date: form.end_date.trim().to_owned(),
        start_segment: form.start_segment.trim().to_owned(),
        end_segment: form.end_segment.trim().to_owned(),
        handover_note: form.handover_note.trim().to_owned(),
        days,
        calculated_units: preview.units,
        policy_version_id: preview.policy_id.clone(),
        evidence: preview.evidence.clone(),
        submit,
    };
    if let Some(held) = current {
        if held.create == create && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key()?;
    Some(LeaveDraft { create, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCancelDraft {
    pub req: LeaveCancel,
    pub key: String,
}

fn mint_cancel_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("people-leave-cancel:{nonce}");
    if key_ok(&key) { Some(key) } else { None }
}

pub fn can_cancel(detail: &LeaveDetail) -> bool {
    detail
        .permitted_actions
        .iter()
        .any(|action| action == "cancel")
}

pub fn cancel_needs_reason(detail: &LeaveDetail) -> bool {
    detail.state == "approved"
}

pub fn plan_cancel(
    current: &Option<LeaveCancelDraft>,
    detail: &LeaveDetail,
    asked_id: &str,
    reason: &str,
) -> Option<LeaveCancelDraft> {
    if detail.id != asked_id || !can_cancel(detail) || detail.version < 1 {
        return None;
    }
    let reason = reason.trim().to_owned();
    if cancel_needs_reason(detail) && reason.is_empty() {
        return None;
    }
    if reason.encode_utf16().count() > 2048 {
        return None;
    }
    let req = LeaveCancel {
        id: detail.id.clone(),
        reason,
        expected_version: detail.version,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_cancel_key()?;
    Some(LeaveCancelDraft { req, key })
}

pub fn can_leave_decide(detail: &LeaveDetail, action: &str) -> bool {
    LEAVE_DECIDE_ACTIONS.contains(&action)
        && detail.permitted_actions.iter().any(|seen| seen == action)
}

pub fn leave_decide_actions(detail: &LeaveDetail) -> Vec<&'static str> {
    LEAVE_DECIDE_ACTIONS
        .iter()
        .copied()
        .filter(|action| can_leave_decide(detail, action))
        .collect()
}

fn leave_decide_label(action: &str) -> &'static str {
    match action {
        "approve" => "Approve",
        "reject" => "Reject",
        "override_approve" => "Override approve",
        "override_reject" => "Override reject",
        "approve_cancellation" => "Approve cancellation",
        "reject_cancellation" => "Reject cancellation",
        _ => "Update request",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveDecideDraft {
    pub req: LeaveCommand,
    pub key: String,
}

fn mint_decide_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("people-leave-decide:{nonce}");
    if key_ok(&key) { Some(key) } else { None }
}

pub fn plan_leave_decide(
    current: &Option<LeaveDecideDraft>,
    detail: &LeaveDetail,
    asked_id: &str,
    action: &str,
    note: &str,
) -> Option<LeaveDecideDraft> {
    if detail.id != asked_id || !can_leave_decide(detail, action) || detail.version < 1 {
        return None;
    }
    let note = note.trim().to_owned();
    if note.encode_utf16().count() > 2048 {
        return None;
    }
    let req = LeaveCommand {
        id: detail.id.clone(),
        action: action.to_owned(),
        expected_version: detail.version,
        note,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_decide_key()?;
    Some(LeaveDecideDraft { req, key })
}

fn leave_item_row(item: &LeaveItem) -> Row {
    let title = item
        .leave_type_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| item.number.clone());
    let end = item.end_date.as_deref().unwrap_or(&item.start_date);
    let range = if end == item.start_date {
        item.start_date.clone()
    } else {
        format!("{} – {end}", item.start_date)
    };
    Row {
        id: item.id.clone(),
        title,
        sub: join_bits(&[&item.state, &range]),
        amount: units_text(item.units.unwrap_or(item.days as f64)),
    }
}

#[allow(non_snake_case)]
pub fn LeaveList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.get_leave_summary().await }
    });
    let mut type_pick = use_signal(String::new);
    let mut first_day = use_signal(String::new);
    let mut last_day = use_signal(String::new);
    let mut first_part = use_signal(|| "full".to_owned());
    let mut last_part = use_signal(|| "full".to_owned());
    let mut note_text = use_signal(String::new);
    let mut preview_req = use_signal(|| None::<LeavePreviewRequest>);
    let mut held = use_signal(|| None::<LeaveDraft>);
    let mut action_error = use_signal(String::new);
    let second = port.clone();
    let preview = use_resource(move || {
        let p = second.clone();
        async move {
            match preview_req.read().clone() {
                Some(req) => Some((req.clone(), p.preview_leave(&req).await)),
                None => None,
            }
        }
    });
    let third = port.clone();
    let create = use_resource(move || {
        let p = third.clone();
        async move {
            match held.read().clone() {
                Some(draft) => {
                    let result = p.create_leave(&draft.create, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut manage_for = use_signal(|| None::<String>);
    let mut cancel_reason = use_signal(String::new);
    let mut cancel_held = use_signal(|| None::<LeaveCancelDraft>);
    let mut cancel_error = use_signal(String::new);
    let mut decide_note = use_signal(String::new);
    let mut decide_held = use_signal(|| None::<LeaveDecideDraft>);
    let mut decide_error = use_signal(String::new);
    let fourth = port.clone();
    let detail = use_resource(move || {
        let p = fourth.clone();
        async move {
            match manage_for.read().clone() {
                Some(mid) => Some((mid.clone(), p.get_leave(&mid).await)),
                None => None,
            }
        }
    });
    let fifth = port.clone();
    let cancel = use_resource(move || {
        let p = fifth.clone();
        async move {
            match cancel_held.read().clone() {
                Some(draft) => {
                    let result = p.cancel_leave(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let sixth = port.clone();
    let decide = use_resource(move || {
        let p = sixth.clone();
        async move {
            match decide_held.read().clone() {
                Some(draft) => {
                    let result = p.decide_leave(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = list.read();
    let (summary_val, summary_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let summary_waiting = (*got).is_none();
    let form = LeaveForm {
        leave_type_id: type_pick.read().clone(),
        start_date: first_day.read().clone(),
        end_date: last_day.read().clone(),
        start_segment: first_part.read().clone(),
        end_segment: last_part.read().clone(),
        handover_note: note_text.read().clone(),
    };
    let want_req = form.request();
    let got_preview = preview.read();
    let preview_value = (*got_preview).clone().flatten();
    let preview_match = match preview_value.as_ref() {
        Some((snap, result)) if *snap == want_req => Some(result.clone()),
        _ => None,
    };
    let preview_ready = match &preview_match {
        Some(Ok(preview_val)) if summary_val.is_some() => Some(preview_val.clone()),
        _ => None,
    };
    let preview_error = match &preview_match {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let preview_waiting = preview_req.read().is_some() && (*got_preview).is_none();
    let held_now = held.read().clone();
    let got_create = create.read();
    let create_paired = (*got_create).clone().flatten();
    let create_result = match (&create_paired, &held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let created = match &create_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let create_error = match &create_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let creating = held_now.is_some() && create_result.is_none();
    let busy = preview_waiting || creating;
    let form_ok = summary_val
        .as_ref()
        .map(|summary| form.ok(summary))
        .unwrap_or(false);
    let form_hint = match &summary_val {
        Some(summary)
            if !form.leave_type_id.trim().is_empty()
                || !form.start_date.trim().is_empty()
                || !form.end_date.trim().is_empty() =>
        {
            form.error(summary)
        }
        _ => None,
    };
    let action_text = action_error.read().clone();
    let retry_summary = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_preview = Callback::new(move |_: ()| {
        let mut r = preview;
        r.restart();
    });
    let retry_create = Callback::new(move |_: ()| {
        let mut r = create;
        r.restart();
    });
    let review_now = {
        let form_now = form.clone();
        let summary_now = summary_val.clone();
        let preview_res = preview;
        let create_res = create;
        Callback::new(move |_: ()| {
            action_error.set(String::new());
            let ready = summary_now
                .as_ref()
                .map(|summary| form_now.ok(summary))
                .unwrap_or(false);
            if !ready {
                return;
            }
            preview_req.set(Some(form_now.request()));
            held.set(None);
            let mut c = create_res;
            c.restart();
            let mut r = preview_res;
            r.restart();
        })
    };
    let edit_details = {
        let preview_res = preview;
        Callback::new(move |_: ()| {
            preview_req.set(None);
            let mut r = preview_res;
            r.restart();
        })
    };
    let submit_now = {
        let form_now = form.clone();
        let preview_now = preview_ready.clone();
        let create_res = create;
        Callback::new(move |_: ()| {
            if held.read().is_some() && (*create_res.read()).is_none() {
                return;
            }
            action_error.set(String::new());
            let Some(preview_val) = preview_now.clone() else {
                return;
            };
            let held_now = held.read().clone();
            match plan_leave(&held_now, &form_now, &preview_val, true) {
                Some(draft) => {
                    held.set(Some(draft));
                    let mut r = create_res;
                    r.restart();
                }
                None => {
                    action_error.set(
                        "This request cannot be sent yet. Review the calculation and try again."
                            .to_owned(),
                    );
                }
            }
        })
    };
    let save_now = {
        let form_now = form.clone();
        let preview_now = preview_ready.clone();
        let create_res = create;
        Callback::new(move |_: ()| {
            if held.read().is_some() && (*create_res.read()).is_none() {
                return;
            }
            action_error.set(String::new());
            let Some(preview_val) = preview_now.clone() else {
                return;
            };
            let held_now = held.read().clone();
            match plan_leave(&held_now, &form_now, &preview_val, false) {
                Some(draft) => {
                    held.set(Some(draft));
                    let mut r = create_res;
                    r.restart();
                }
                None => {
                    action_error.set(
                        "This request cannot be sent yet. Review the calculation and try again."
                            .to_owned(),
                    );
                }
            }
        })
    };
    let manage_id = manage_for.read().clone();
    let got_detail = detail.read();
    let detail_paired = (*got_detail).clone().flatten();
    let detail_match = match (&detail_paired, &manage_id) {
        (Some((mid, result)), Some(want)) if mid == want => Some(result.clone()),
        _ => None,
    };
    let detail_ready = match &detail_match {
        Some(Ok(found)) => Some(found.clone()),
        _ => None,
    };
    let detail_error = match &detail_match {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let cancel_held_now = cancel_held.read().clone();
    let got_cancel = cancel.read();
    let cancel_paired = (*got_cancel).clone().flatten();
    let cancel_result = match (&cancel_paired, &cancel_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let cancelled = match &cancel_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let cancel_call_error = match &cancel_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let cancelling = cancel_held_now.is_some() && cancel_result.is_none();
    let cancel_reason_text = cancel_reason.read().clone();
    let cancel_note = cancel_error.read().clone();
    let decide_held_now = decide_held.read().clone();
    let got_decide = decide.read();
    let decide_paired = (*got_decide).clone().flatten();
    let decide_result = match (&decide_paired, &decide_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let decided = match &decide_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let decide_call_error = match &decide_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let deciding = decide_held_now.is_some() && decide_result.is_none();
    let decide_note_text = decide_note.read().clone();
    let decide_note_err = decide_error.read().clone();
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail;
        r.restart();
    });
    let retry_cancel = Callback::new(move |_: ()| {
        let mut r = cancel;
        r.restart();
    });
    let retry_decide = Callback::new(move |_: ()| {
        let mut r = decide;
        r.restart();
    });
    let manage_now = {
        let detail_res = detail;
        let cancel_res = cancel;
        let decide_res = decide;
        Callback::new(move |id: String| {
            manage_for.set(Some(id));
            cancel_reason.set(String::new());
            cancel_held.set(None);
            cancel_error.set(String::new());
            decide_note.set(String::new());
            decide_held.set(None);
            decide_error.set(String::new());
            let mut e = decide_res;
            e.restart();
            let mut c = cancel_res;
            c.restart();
            let mut d = detail_res;
            d.restart();
        })
    };
    let reload_detail = {
        let detail_res = detail;
        let cancel_res = cancel;
        let decide_res = decide;
        Callback::new(move |_: ()| {
            cancel_held.set(None);
            cancel_error.set(String::new());
            decide_held.set(None);
            decide_error.set(String::new());
            let mut e = decide_res;
            e.restart();
            let mut c = cancel_res;
            c.restart();
            let mut d = detail_res;
            d.restart();
        })
    };
    let close_manage = {
        let detail_res = detail;
        let cancel_res = cancel;
        let decide_res = decide;
        let list_res = list;
        Callback::new(move |refresh: bool| {
            manage_for.set(None);
            cancel_reason.set(String::new());
            cancel_held.set(None);
            cancel_error.set(String::new());
            decide_note.set(String::new());
            decide_held.set(None);
            decide_error.set(String::new());
            let mut e = decide_res;
            e.restart();
            let mut c = cancel_res;
            c.restart();
            let mut d = detail_res;
            d.restart();
            if refresh {
                let mut l = list_res;
                l.restart();
            }
        })
    };
    let confirm_cancel = {
        let cancel_res = cancel;
        let ready = detail_ready.clone();
        let want = manage_id.clone();
        let reason_now = cancel_reason_text.clone();
        let done_now = cancelled.clone();
        Callback::new(move |_: ()| {
            if cancel_held.read().is_some() && (*cancel_res.read()).is_none() {
                return;
            }
            if done_now.is_some() {
                return;
            }
            cancel_error.set(String::new());
            let (Some(found), Some(want_id)) = (&ready, &want) else {
                return;
            };
            let held_now = cancel_held.read().clone();
            match plan_cancel(&held_now, found, want_id, &reason_now) {
                Some(draft) => {
                    cancel_held.set(Some(draft));
                    let mut r = cancel_res;
                    r.restart();
                }
                None => {
                    cancel_error.set(
                        if cancel_needs_reason(found) && reason_now.trim().is_empty() {
                            "Explain why this approved leave should be cancelled."
                        } else {
                            "This request cannot be cancelled. Reload it and try again."
                        }
                        .to_owned(),
                    );
                }
            }
        })
    };
    let confirm_decide = {
        let decide_res = decide;
        let ready = detail_ready.clone();
        let want = manage_id.clone();
        let note_now = decide_note_text.clone();
        let done_now = decided.clone();
        Callback::new(move |action: String| {
            if decide_held.read().is_some() && (*decide_res.read()).is_none() {
                return;
            }
            if done_now.is_some() {
                return;
            }
            decide_error.set(String::new());
            let (Some(found), Some(want_id)) = (&ready, &want) else {
                return;
            };
            let held_now = decide_held.read().clone();
            match plan_leave_decide(&held_now, found, want_id, &action, &note_now) {
                Some(draft) => {
                    decide_held.set(Some(draft));
                    let mut r = decide_res;
                    r.restart();
                }
                None => {
                    decide_error.set(
                        "This request cannot be updated here. Reload it and try again.".to_owned(),
                    );
                }
            }
        })
    };
    let new_request = {
        let list_res = list;
        let preview_res = preview;
        let create_res = create;
        Callback::new(move |_: ()| {
            type_pick.set(String::new());
            first_day.set(String::new());
            last_day.set(String::new());
            first_part.set("full".to_owned());
            last_part.set("full".to_owned());
            note_text.set(String::new());
            preview_req.set(None);
            held.set(None);
            action_error.set(String::new());
            let mut p = preview_res;
            p.restart();
            let mut c = create_res;
            c.restart();
            let mut l = list_res;
            l.restart();
        })
    };
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Leave", &holding_slug)}
            section { class: "ppl-card", aria_label: "Your leave",
                h2 { class: "ppl-h2", "Your leave" }
                if summary_waiting {
                    p { class: "ppl-muted", "Loading…" }
                }
                if let Some(error) = &summary_error {
                    {fail_block(error, retry_summary)}
                }
                if let Some(summary) = &summary_val {
                    if summary.setup_required {
                        div { class: "ppl-notice", role: "note",
                            p { class: "ppl-notice-title", "Leave setup required" }
                            p { class: "ppl-muted", "{summary.setup_message.clone().unwrap_or_else(|| \"Leave setup is required before you can request leave.\".to_owned())}" }
                        }
                    }
                    if summary.policy_id.is_some() && !summary.policy_name.is_empty() {
                        p { class: "ppl-muted", "{summary.policy_name} · version {summary.policy_version}" }
                    }
                    if !summary.balances.is_empty() {
                        p { class: "ppl-label ppl-section-label", "Leave balances" }
                        div { class: "ppl-rows",
                            for balance in summary.balances.clone() {
                                div { class: "ppl-row ppl-row-static", key: "{balance.id}",
                                    span {
                                        span { class: "ppl-row-title", "{balance.name}" }
                                        span { class: "ppl-row-sub", "{balance.code}" }
                                    }
                                    span { class: "ppl-row-amount",
                                        if balance.tracked {
                                            "{units_text(balance.available)} available"
                                        } else {
                                            "Untracked entitlement"
                                        }
                                    }
                                }
                            }
                        }
                    }
                    {leave_group(
                        "Upcoming leave",
                        summary.upcoming.clone(),
                        manage_now,
                        &manage_id,
                        cancelling,
                    )}
                    {leave_group(
                        "Pending leave",
                        summary.pending.clone(),
                        manage_now,
                        &manage_id,
                        cancelling,
                    )}
                    {leave_group(
                        "Leave history",
                        summary.history.clone(),
                        manage_now,
                        &manage_id,
                        cancelling,
                    )}
                    if !summary.holidays.is_empty() {
                        p { class: "ppl-label ppl-section-label", "Upcoming holidays" }
                        div { class: "ppl-rows",
                            for holiday in summary.holidays.clone() {
                                div { class: "ppl-row ppl-row-static", key: "{holiday.date}",
                                    span { span { class: "ppl-row-title", "{holiday.name}" } }
                                    span { class: "ppl-row-amount", "{holiday.date}" }
                                }
                            }
                        }
                    }
                    if manage_id.is_some() {
                        div { class: "ppl-days",
                            div { class: "ppl-detail-head",
                                h2 { class: "ppl-h2", "Leave request" }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    disabled: cancelling,
                                    onclick: move |_| close_manage.call(false),
                                    "Close"
                                }
                            }
                            if let Some(found) = &detail_ready {
                                dl { class: "ppl-fields",
                                    div { class: "ppl-field", dt { "Number" } dd { "{found.number}" } }
                                    div { class: "ppl-field", dt { "State" } dd { "{found.state}" } }
                                    div { class: "ppl-field", dt { "First day" } dd { "{found.start_date}" } }
                                    if let Some(end) = &found.end_date {
                                        div { class: "ppl-field", dt { "Last day" } dd { "{end}" } }
                                    }
                                    if let Some(units) = found.units {
                                        div { class: "ppl-field", dt { "Working days" } dd { "{units_text(units)}" } }
                                    }
                                    div { class: "ppl-field", dt { "Days" } dd { "{found.days}" } }
                                    if let Some(cancel_state) = &found.cancellation_state {
                                        div { class: "ppl-field", dt { "Cancellation" } dd { "{cancel_state}" } }
                                    }
                                    if let Some(note) = &found.decision_note {
                                        if !note.trim().is_empty() {
                                            div { class: "ppl-field", dt { "Decision note" } dd { "{note}" } }
                                        }
                                    }
                                }
                                if let Some(done) = &cancelled {
                                    div { class: "ppl-notice", role: "status",
                                        p { class: "ppl-notice-title", "Leave request updated" }
                                        p { class: "ppl-muted",
                                            "Request {done.id} is {done.state}."
                                            if done.cancellation_state.is_some() {
                                                " Cancellation is pending review."
                                            }
                                        }
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            onclick: move |_| close_manage.call(true),
                                            "Back to your leave"
                                        }
                                    }
                                } else if let Some(done) = &decided {
                                    div { class: "ppl-notice", role: "status",
                                        p { class: "ppl-notice-title", "Leave request updated" }
                                        p { class: "ppl-muted",
                                            "Request {done.id} is {done.state}."
                                            if let Some(cancel_state) = &done.cancellation_state {
                                                " Cancellation is {cancel_state}."
                                            }
                                        }
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            onclick: move |_| close_manage.call(true),
                                            "Back to your leave"
                                        }
                                    }
                                } else {
                                    if can_cancel(found) {
                                    p { class: "ppl-muted",
                                        if cancel_needs_reason(found) {
                                            "Cancelling approved leave sends it for cancellation review."
                                        } else {
                                            "Cancelling ends this request."
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-leave-cancel-reason",
                                            if cancel_needs_reason(found) {
                                                "Reason for cancelling (required)"
                                            } else {
                                                "Reason for cancelling (optional)"
                                            }
                                        }
                                        textarea {
                                            id: "ppl-leave-cancel-reason",
                                            class: "ppl-input ppl-textarea",
                                            placeholder: "Explain why this leave should be cancelled.",
                                            value: "{cancel_reason_text}",
                                            disabled: cancelling,
                                            maxlength: "2048",
                                            oninput: move |event| cancel_reason.set(event.value()),
                                        }
                                    }
                                    if !cancel_note.is_empty() {
                                        p { class: "ppl-error", role: "alert", "{cancel_note}" }
                                    }
                                    if let Some(error) = &cancel_call_error {
                                        {fail_block(error, retry_cancel)}
                                        p { class: "ppl-muted", "Retrying sends this same cancellation with the same reference." }
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            disabled: cancelling,
                                            onclick: move |_| reload_detail.call(()),
                                            "Reload request"
                                        }
                                    }
                                    div { class: "ppl-form-actions",
                                        button {
                                            class: "ppl-btn",
                                            disabled: cancelling,
                                            onclick: move |_| confirm_cancel.call(()),
                                            if cancelling {
                                                "Cancelling…"
                                            } else {
                                                "Cancel leave request"
                                            }
                                        }
                                    }
                                    }
                                    if !leave_decide_actions(found).is_empty() {
                                        p { class: "ppl-label ppl-section-label", "Decide this request" }
                                        p { class: "ppl-muted", "Only actions authorized for your role are shown." }
                                        div { class: "ppl-filter",
                                            label { class: "ppl-label", r#for: "ppl-leave-decide-note", "Decision note (optional)" }
                                            textarea {
                                                id: "ppl-leave-decide-note",
                                                class: "ppl-input ppl-textarea",
                                                placeholder: "Add a note for the requester.",
                                                value: "{decide_note_text}",
                                                disabled: deciding,
                                                maxlength: "2048",
                                                oninput: move |event| decide_note.set(event.value()),
                                            }
                                        }
                                        if !decide_note_err.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{decide_note_err}" }
                                        }
                                        if let Some(error) = &decide_call_error {
                                            {fail_block(error, retry_decide)}
                                            p { class: "ppl-muted", "Retrying sends this same decision with the same reference." }
                                            button {
                                                class: "ppl-btn ppl-btn-ghost",
                                                disabled: deciding,
                                                onclick: move |_| reload_detail.call(()),
                                                "Reload request"
                                            }
                                        }
                                        div { class: "ppl-form-actions",
                                            for action in leave_decide_actions(found) {
                                                button {
                                                    key: "{action}",
                                                    class: "ppl-btn",
                                                    disabled: deciding,
                                                    onclick: move |_| confirm_decide.call(action.to_owned()),
                                                    if deciding {
                                                        "Updating…"
                                                    } else {
                                                        "{leave_decide_label(action)}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if !can_cancel(found) && leave_decide_actions(found).is_empty() {
                                        div { class: "ppl-notice", role: "note",
                                            p { class: "ppl-notice-title", "Cannot cancel here" }
                                            p { class: "ppl-muted", "This request cannot be cancelled from your leave list." }
                                        }
                                    }
                                }
                            } else if let Some(error) = &detail_error {
                                {fail_block(error, retry_detail)}
                            } else {
                                p { class: "ppl-muted", "Loading request…" }
                            }
                        }
                    }
                }
            }
            section { class: "ppl-card", aria_label: "Request leave",
                h2 { class: "ppl-h2", "Request leave" }
                if let Some(done) = &created {
                    div { class: "ppl-notice", role: "status",
                        p { class: "ppl-notice-title", "Leave request saved" }
                        p { class: "ppl-muted", "Request {done.id} is {done.state}." }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| new_request.call(()),
                            "Start a new request"
                        }
                    }
                } else {
                    if let Some(summary) = &summary_val {
                        if !summary.setup_required && summary.balances.is_empty() {
                            p { class: "ppl-muted", "No leave types are available yet. Ask HR to assign a leave policy to your engagement." }
                        }
                        if !summary.setup_required && !summary.balances.is_empty() {
                            div { class: "ppl-filters",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-leave-type", "Leave type" }
                                    select {
                                        id: "ppl-leave-type",
                                        class: "ppl-input",
                                        value: "{form.leave_type_id}",
                                        disabled: busy,
                                        onchange: move |event| type_pick.set(event.value()),
                                        option { value: "", "Choose a leave type" }
                                        for balance in summary.balances.clone() {
                                            option { key: "{balance.id}", value: "{balance.id}", "{balance.name}" }
                                        }
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-leave-first", "First day" }
                                    input {
                                        id: "ppl-leave-first",
                                        class: "ppl-input",
                                        r#type: "date",
                                        value: "{form.start_date}",
                                        disabled: busy,
                                        oninput: move |event| first_day.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-leave-first-part", "Portion" }
                                    select {
                                        id: "ppl-leave-first-part",
                                        class: "ppl-input",
                                        value: "{form.start_segment}",
                                        disabled: busy,
                                        onchange: move |event| first_part.set(event.value()),
                                        for seg in SEGMENTS {
                                            option { key: "{seg}", value: "{seg}", "{segment_label(seg)}" }
                                        }
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-leave-last", "Last day" }
                                    input {
                                        id: "ppl-leave-last",
                                        class: "ppl-input",
                                        r#type: "date",
                                        value: "{form.end_date}",
                                        disabled: busy,
                                        oninput: move |event| last_day.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-leave-last-part", "Portion" }
                                    select {
                                        id: "ppl-leave-last-part",
                                        class: "ppl-input",
                                        value: "{form.end_segment}",
                                        disabled: busy,
                                        onchange: move |event| last_part.set(event.value()),
                                        for seg in SEGMENTS {
                                            option { key: "{seg}", value: "{seg}", "{segment_label(seg)}" }
                                        }
                                    }
                                }
                            }
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-leave-note", "Handover note" }
                                textarea {
                                    id: "ppl-leave-note",
                                    class: "ppl-input ppl-textarea",
                                    placeholder: "Share anything your team needs to keep work moving.",
                                    value: "{form.handover_note}",
                                    disabled: busy,
                                    maxlength: "2048",
                                    oninput: move |event| note_text.set(event.value()),
                                }
                            }
                            p { class: "ppl-muted", "Non-working days and assigned holidays are excluded from the total." }
                            if let Some(hint) = &form_hint {
                                p { class: "ppl-error", role: "alert", "{hint}" }
                            }
                            if !action_text.is_empty() {
                                p { class: "ppl-error", role: "alert", "{action_text}" }
                            }
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn",
                                    disabled: busy || !form_ok,
                                    onclick: move |_| review_now.call(()),
                                    if preview_waiting {
                                        "Calculating…"
                                    } else {
                                        "Review request"
                                    }
                                }
                            }
                        }
                    }
                    if preview_waiting {
                        p { class: "ppl-muted", "Calculating working days…" }
                    }
                    if let Some(error) = &preview_error {
                        {fail_block(error, retry_preview)}
                    }
                    if let Some(pv) = &preview_ready {
                        div {
                            div { class: "ppl-detail-head",
                                h2 { class: "ppl-h2", "Check the calculation" }
                                span { class: "ppl-row-amount", "{units_text(pv.units)} working days" }
                            }
                            p { class: "ppl-muted", "{pv.leave_type_name} · {pv.policy_name} version {pv.policy_version}" }
                            if pv.tracked {
                                div { class: "ppl-rows",
                                    for account in pv.accounts.clone() {
                                        div { class: "ppl-row ppl-row-static", key: "{account.year}",
                                            span {
                                                span { class: "ppl-row-title", "{account.year}" }
                                                span { class: "ppl-row-sub", "{units_text(account.available)} available → {units_text(account.available - account.units)} remaining" }
                                            }
                                            span { class: "ppl-row-amount", "{units_text(account.units)} requested" }
                                        }
                                    }
                                }
                            }
                            details { class: "ppl-days",
                                summary { "Working dates and portions · {pv.days.len()}" }
                                ul {
                                    for day in pv.days.clone() {
                                        li { key: "{day.date}-{day.segment}", "{day.date} · {segment_label(&day.segment)} · {day.source}" }
                                    }
                                }
                            }
                            if !pv.approvers.is_empty() {
                                p { class: "ppl-label ppl-section-label", "Review route" }
                                div { class: "ppl-rows",
                                    for approver in pv.approvers.clone() {
                                        div { class: "ppl-row ppl-row-static", key: "{approver.stage}-{approver.name}",
                                            span { span { class: "ppl-row-title", "{approver.name}" } }
                                            span { class: "ppl-row-amount", "{approver.stage}" }
                                        }
                                    }
                                }
                            }
                            if pv.evidence_required {
                                div { class: "ppl-notice", role: "note",
                                    p { class: "ppl-notice-title", "Evidence required" }
                                    p { class: "ppl-muted",
                                        if pv.evidence_note.is_empty() {
                                            if pv.evidence_due_stage == "before_submit" {
                                                "Save a draft and attach supporting evidence before submitting."
                                            } else {
                                                "You may submit now. Final approval waits for the required clean evidence."
                                            }
                                        } else {
                                            "{pv.evidence_note}"
                                        }
                                    }
                                }
                            }
                            if !pv.blockers.is_empty() {
                                div { role: "alert",
                                    p { class: "ppl-notice-title", "This request needs attention" }
                                    for blocker in pv.blockers.clone() {
                                        p { class: "ppl-error", key: "{blocker}", "{blocker}" }
                                    }
                                }
                            }
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    disabled: busy,
                                    onclick: move |_| edit_details.call(()),
                                    "Edit details"
                                }
                                if pv.can_submit {
                                    if evidence_before_submit(pv) {
                                        p { class: "ppl-muted", "Save a draft, then attach evidence before submitting." }
                                    } else {
                                        button {
                                            class: "ppl-btn",
                                            disabled: busy,
                                            onclick: move |_| submit_now.call(()),
                                            if creating {
                                                "Submitting…"
                                            } else {
                                                "Submit leave request"
                                            }
                                        }
                                    }
                                    button {
                                        class: "ppl-btn ppl-btn-ghost",
                                        disabled: busy,
                                        onclick: move |_| save_now.call(()),
                                        if creating {
                                            "Sending…"
                                        } else {
                                            "Save draft"
                                        }
                                    }
                                } else {
                                    p { class: "ppl-muted", "Resolve the blockers above, then review the request again." }
                                }
                            }
                        }
                    }
                    if creating {
                        p { class: "ppl-muted", "Sending your request…" }
                    }
                    if let Some(error) = &create_error {
                        {fail_block(error, retry_create)}
                        if held_now.is_some() {
                            p { class: "ppl-muted", "Retrying sends this same request with the same reference, so it cannot create a duplicate." }
                        }
                    }
                }
            }
        }
    }
}

fn leave_group(
    label: &str,
    items: Vec<LeaveItem>,
    manage: Callback<String>,
    active: &Option<String>,
    busy: bool,
) -> Element {
    rsx! {
        if !items.is_empty() {
            p { class: "ppl-label ppl-section-label", "{label}" }
            div { class: "ppl-rows",
                for item in items {
                    div { class: "ppl-row ppl-row-static", key: "{item.id}",
                        span {
                            span { class: "ppl-row-title", "{leave_item_row(&item).title}" }
                            span { class: "ppl-row-sub", "{leave_item_row(&item).sub}" }
                        }
                        span { class: "ppl-row-amount", "{leave_item_row(&item).amount}" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            disabled: busy,
                            aria_pressed: if active.as_ref() == Some(&item.id) { "true" } else { "false" },
                            onclick: move |_| manage.call(item.id.clone()),
                            "Manage"
                        }
                    }
                }
            }
        }
    }
}

pub fn overtime_range(item: &OvertimeItem) -> String {
    let start = item.details.start_local.as_str();
    let end = item.details.end_local.as_str();
    if end.is_empty() || end == start {
        start.to_owned()
    } else {
        format!("{start} – {end}")
    }
}

pub fn overtime_minutes_text(minutes: i64) -> String {
    format!("{minutes} min")
}

pub fn overtime_row(item: &OvertimeItem) -> Row {
    Row {
        id: item.id.clone(),
        title: item.details.reason.clone(),
        sub: join_bits(&[&item.state, &overtime_range(item), &item.details.mode]),
        amount: overtime_minutes_text(item.minutes),
    }
}

pub fn overtime_rows(page: &OvertimePage) -> Vec<Row> {
    page.items.iter().map(overtime_row).collect()
}

pub fn overtime_states_of(page: &OvertimePage) -> Vec<String> {
    distinct(page.items.iter().map(|item| item.state.clone()))
}

pub fn filter_overtime(page: &OvertimePage, query: &str, state: &str) -> Vec<OvertimeItem> {
    let needle = query.trim().to_lowercase();
    let state = state.trim();
    page.items
        .iter()
        .filter(|item| state.is_empty() || item.state.eq_ignore_ascii_case(state))
        .filter(|item| {
            needle.is_empty()
                || [
                    item.id.as_str(),
                    item.state.as_str(),
                    item.details.mode.as_str(),
                    item.details.start_local.as_str(),
                    item.details.end_local.as_str(),
                    item.details.timezone.as_str(),
                    item.details.reason.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_overtime(item: &OvertimeItem, id: &str) -> bool {
    item.id == id
}

pub const DECIDE_ACTIONS: [&str; 5] = ["authorize", "verify", "approve", "return", "reject"];

pub fn can_overtime(item: &OvertimeItem, action: &str) -> bool {
    item.permitted_actions.iter().any(|seen| seen == action)
}

pub fn can_decide_overtime(item: &OvertimeItem, action: &str) -> bool {
    can_overtime(item, action) && item.can_decide && DECIDE_ACTIONS.contains(&action)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeForm {
    pub mode: String,
    pub start_local: String,
    pub end_local: String,
    pub timezone: String,
    pub break_minutes: String,
    pub reason: String,
    pub late_explanation: String,
}

impl OvertimeForm {
    pub fn new() -> Self {
        Self {
            mode: "advance".to_owned(),
            start_local: String::new(),
            end_local: String::new(),
            timezone: String::new(),
            break_minutes: "0".to_owned(),
            reason: String::new(),
            late_explanation: String::new(),
        }
    }

    pub fn details(&self) -> Option<OvertimeDetails> {
        let break_minutes = self.break_minutes.trim().parse::<i64>().ok()?;
        Some(OvertimeDetails {
            mode: self.mode.trim().to_owned(),
            start_local: self.start_local.trim().to_owned(),
            end_local: self.end_local.trim().to_owned(),
            timezone: self.timezone.trim().to_owned(),
            break_minutes,
            reason: self.reason.trim().to_owned(),
            late_explanation: self.late_explanation.trim().to_owned(),
            roster_shift_id: None,
        })
    }

    pub fn error(&self) -> Option<String> {
        if !matches!(self.mode.trim(), "advance" | "retrospective") {
            return Some("Choose when this overtime happens.".to_owned());
        }
        if !valid_local_time(self.start_local.trim()) || !valid_local_time(self.end_local.trim()) {
            return Some("Use valid start and end times.".to_owned());
        }
        if self.end_local.trim() <= self.start_local.trim() {
            return Some("End must be after start.".to_owned());
        }
        if self.timezone.trim().is_empty() || self.timezone.trim().len() > 80 {
            return Some("Choose a valid time zone.".to_owned());
        }
        if !(3..=2048).contains(&self.reason.trim().len()) {
            return Some("Give a reason of at least 3 characters.".to_owned());
        }
        if self.late_explanation.trim().len() > 2048 {
            return Some("Explanation is too long.".to_owned());
        }
        match self.break_minutes.trim().parse::<i64>() {
            Ok(value) if (0..=1439).contains(&value) => None,
            _ => Some("Use a valid break length.".to_owned()),
        }
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self) -> Option<OvertimePreviewRequest> {
        self.details().map(|details| OvertimePreviewRequest {
            details,
            actual: false,
            id: None,
        })
    }
}

impl Default for OvertimeForm {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeCreateDraft {
    pub details: OvertimeDetails,
    pub key: String,
}

fn mint_overtime_key(prefix: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("{prefix}:{nonce}");
    if key_ok(&key) { Some(key) } else { None }
}

pub fn plan_overtime_create(
    current: &Option<OvertimeCreateDraft>,
    details: &OvertimeDetails,
    preview: &OvertimePreview,
) -> Option<OvertimeCreateDraft> {
    if !preview.can_submit || preview.details != *details {
        return None;
    }
    if let Some(held) = current {
        if held.details == *details && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_overtime_key("people-overtime")?;
    Some(OvertimeCreateDraft {
        details: details.clone(),
        key,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeCommandDraft {
    pub req: OvertimeCommand,
    pub key: String,
}

pub fn plan_overtime_command(
    current: &Option<OvertimeCommandDraft>,
    item: &OvertimeItem,
    action: &str,
    note: &str,
    override_decision: bool,
) -> Option<OvertimeCommandDraft> {
    if !can_overtime(item, action) || item.version < 1 {
        return None;
    }
    if DECIDE_ACTIONS.contains(&action) && !item.can_decide {
        return None;
    }
    if override_decision && !item.can_override {
        return None;
    }
    let note = note.trim().to_owned();
    if note.len() > 2048 {
        return None;
    }
    let req = OvertimeCommand {
        id: item.id.clone(),
        action: action.to_owned(),
        expected_version: item.version,
        note,
        override_decision,
        details: None,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_overtime_key("people-overtime-cmd")?;
    Some(OvertimeCommandDraft { req, key })
}

fn overtime_detail(item: &OvertimeItem) -> Element {
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "When" } dd { "{overtime_range(item)}" } }
            div { class: "ppl-field", dt { "Mode" } dd { "{item.details.mode}" } }
            div { class: "ppl-field", dt { "Time zone" } dd { "{item.details.timezone}" } }
            div { class: "ppl-field", dt { "Duration" } dd { "{overtime_minutes_text(item.minutes)}" } }
            div { class: "ppl-field", dt { "Break" } dd { "{item.details.break_minutes} min" } }
            div { class: "ppl-field", dt { "Reason" } dd { "{item.details.reason}" } }
            if !item.details.late_explanation.trim().is_empty() {
                div { class: "ppl-field", dt { "Explanation" } dd { "{item.details.late_explanation}" } }
            }
            div { class: "ppl-field", dt { "State" } dd { "{item.state}" } }
            if !item.decision_note.trim().is_empty() {
                div { class: "ppl-field", dt { "Decision note" } dd { "{item.decision_note}" } }
            }
        }
    }
}

fn overtime_action_label(action: &str) -> &'static str {
    match action {
        "submit" => "Submit",
        "withdraw" => "Withdraw",
        "authorize" => "Authorize",
        "verify" => "Verify",
        "approve" => "Approve",
        "return" => "Return",
        "reject" => "Reject",
        _ => "Act",
    }
}

#[allow(non_snake_case)]
pub fn OvertimeList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_overtime().await }
    });
    let mut query = use_signal(String::new);
    let mut state_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let mut manage_for = use_signal(|| None::<String>);
    let second = port.clone();
    let detail = use_resource(move || {
        let p = second.clone();
        async move {
            match manage_for.read().clone() {
                Some(mid) => Some((mid.clone(), p.get_overtime(&mid).await)),
                None => None,
            }
        }
    });
    let mut mode_pick = use_signal(|| "advance".to_owned());
    let mut start_text = use_signal(String::new);
    let mut end_text = use_signal(String::new);
    let mut tz_text = use_signal(String::new);
    let mut break_text = use_signal(|| "0".to_owned());
    let mut reason_text = use_signal(String::new);
    let mut late_text = use_signal(String::new);
    let mut preview_req = use_signal(|| None::<OvertimePreviewRequest>);
    let mut held = use_signal(|| None::<OvertimeCreateDraft>);
    let mut action_error = use_signal(String::new);
    let third = port.clone();
    let preview = use_resource(move || {
        let p = third.clone();
        async move {
            match preview_req.read().clone() {
                Some(req) => Some((req.clone(), p.preview_overtime(&req).await)),
                None => None,
            }
        }
    });
    let fourth = port.clone();
    let create = use_resource(move || {
        let p = fourth.clone();
        async move {
            match held.read().clone() {
                Some(draft) => {
                    let result = p.create_overtime(&draft.details, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut note_text = use_signal(String::new);
    let mut override_pick = use_signal(|| false);
    let mut cmd_held = use_signal(|| None::<OvertimeCommandDraft>);
    let mut cmd_error = use_signal(String::new);
    let fifth = port.clone();
    let command = use_resource(move || {
        let p = fifth.clone();
        async move {
            match cmd_held.read().clone() {
                Some(draft) => {
                    let result = p.command_overtime(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = list.read();
    let query_text = query.read().clone();
    let state_text = state_pick.read().clone();
    let filtered_active = !query_text.trim().is_empty() || !state_text.trim().is_empty();
    let (page_items, state_options) = match view((*got).as_ref()) {
        View::Ready(page) => (
            filter_overtime(page, &query_text, &state_text),
            overtime_states_of(page),
        ),
        _ => (Vec::new(), Vec::new()),
    };
    let total = match view((*got).as_ref()) {
        View::Ready(page) => page.items.len(),
        _ => 0,
    };
    let filtered_total = page_items.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(_) => (
            page_slice(&page_items, page_now)
                .iter()
                .map(overtime_row)
                .collect::<Vec<Row>>(),
            None,
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let manage_id = manage_for.read().clone();
    let got_detail = detail.read();
    let detail_paired = (*got_detail).clone().flatten();
    let detail_match = match (&detail_paired, &manage_id) {
        (Some((mid, result)), Some(want)) if mid == want => Some(result.clone()),
        _ => None,
    };
    let detail_ready = match &detail_match {
        Some(Ok(found)) if manage_id.as_deref() == Some(found.id.as_str()) => Some(found.clone()),
        _ => None,
    };
    let detail_error = match &detail_match {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let detail_waiting = manage_id.is_some() && (*got_detail).is_none();
    let form = OvertimeForm {
        mode: mode_pick.read().clone(),
        start_local: start_text.read().clone(),
        end_local: end_text.read().clone(),
        timezone: tz_text.read().clone(),
        break_minutes: break_text.read().clone(),
        reason: reason_text.read().clone(),
        late_explanation: late_text.read().clone(),
    };
    let want_req = form.request();
    let got_preview = preview.read();
    let preview_value = (*got_preview).clone().flatten();
    let preview_match = match (&preview_value, &want_req) {
        (Some((snap, result)), Some(want)) if snap == want => Some(result.clone()),
        _ => None,
    };
    let preview_ready = match &preview_match {
        Some(Ok(value)) => Some(value.clone()),
        _ => None,
    };
    let preview_error = match &preview_match {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let preview_waiting = preview_req.read().is_some() && (*got_preview).is_none();
    let held_now = held.read().clone();
    let got_create = create.read();
    let create_paired = (*got_create).clone().flatten();
    let create_result = match (&create_paired, &held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let created = match &create_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let create_error = match &create_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let creating = held_now.is_some() && create_result.is_none();
    let busy = preview_waiting || creating;
    let form_hint = if !form.start_local.trim().is_empty()
        || !form.end_local.trim().is_empty()
        || !form.reason.trim().is_empty()
    {
        form.error()
    } else {
        None
    };
    let action_text = action_error.read().clone();
    let cmd_held_now = cmd_held.read().clone();
    let got_command = command.read();
    let command_paired = (*got_command).clone().flatten();
    let command_result = match (&command_paired, &cmd_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let commanded = match &command_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let command_call_error = match &command_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let commanding = cmd_held_now.is_some() && command_result.is_none();
    let note_now = note_text.read().clone();
    let override_now = *override_pick.read();
    let cmd_note = cmd_error.read().clone();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        state_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail;
        r.restart();
    });
    let retry_preview = Callback::new(move |_: ()| {
        let mut r = preview;
        r.restart();
    });
    let retry_create = Callback::new(move |_: ()| {
        let mut r = create;
        r.restart();
    });
    let retry_command = Callback::new(move |_: ()| {
        let mut r = command;
        r.restart();
    });
    let manage_now = {
        let detail_res = detail;
        let command_res = command;
        Callback::new(move |id: String| {
            manage_for.set(Some(id));
            note_text.set(String::new());
            override_pick.set(false);
            cmd_held.set(None);
            cmd_error.set(String::new());
            let mut c = command_res;
            c.restart();
            let mut d = detail_res;
            d.restart();
        })
    };
    let close_manage = {
        let detail_res = detail;
        let command_res = command;
        let list_res = list;
        Callback::new(move |refresh: bool| {
            manage_for.set(None);
            cmd_held.set(None);
            cmd_error.set(String::new());
            let mut c = command_res;
            c.restart();
            let mut d = detail_res;
            d.restart();
            if refresh {
                let mut l = list_res;
                l.restart();
            }
        })
    };
    let review_now = {
        let form_now = form.clone();
        let preview_res = preview;
        let create_res = create;
        Callback::new(move |_: ()| {
            action_error.set(String::new());
            if !form_now.ok() {
                return;
            }
            preview_req.set(form_now.request());
            held.set(None);
            let mut c = create_res;
            c.restart();
            let mut r = preview_res;
            r.restart();
        })
    };
    let edit_details = {
        let preview_res = preview;
        Callback::new(move |_: ()| {
            preview_req.set(None);
            let mut r = preview_res;
            r.restart();
        })
    };
    let submit_now = {
        let form_now = form.clone();
        let preview_now = preview_ready.clone();
        let create_res = create;
        Callback::new(move |_: ()| {
            if held.read().is_some() && (*create_res.read()).is_none() {
                return;
            }
            action_error.set(String::new());
            let (Some(preview_val), Some(details)) = (preview_now.clone(), form_now.details())
            else {
                return;
            };
            let held_now = held.read().clone();
            match plan_overtime_create(&held_now, &details, &preview_val) {
                Some(draft) => {
                    held.set(Some(draft));
                    let mut r = create_res;
                    r.restart();
                }
                None => {
                    action_error.set(
                        "This request cannot be sent yet. Review the calculation and try again."
                            .to_owned(),
                    );
                }
            }
        })
    };
    let act_now = {
        let command_res = command;
        let ready = detail_ready.clone();
        let want = manage_id.clone();
        let note_snapshot = note_now.clone();
        Callback::new(move |action: String| {
            if cmd_held.read().is_some() && (*command_res.read()).is_none() {
                return;
            }
            cmd_error.set(String::new());
            let (Some(found), Some(want_id)) = (&ready, &want) else {
                return;
            };
            if !selected_overtime(found, want_id) {
                return;
            }
            let held_now = cmd_held.read().clone();
            match plan_overtime_command(&held_now, found, &action, &note_snapshot, override_now) {
                Some(draft) => {
                    cmd_held.set(Some(draft));
                    let mut r = command_res;
                    r.restart();
                }
                None => {
                    cmd_error.set(
                        "This action is not available for this request. Reload and try again."
                            .to_owned(),
                    );
                }
            }
        })
    };
    let reload_detail = {
        let detail_res = detail;
        let command_res = command;
        Callback::new(move |_: ()| {
            cmd_held.set(None);
            cmd_error.set(String::new());
            let mut c = command_res;
            c.restart();
            let mut d = detail_res;
            d.restart();
        })
    };
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Overtime", &holding_slug)}
            section { class: "ppl-card", aria_label: "Overtime requests",
                h2 { class: "ppl-h2", "Overtime requests" }
                if waiting {
                    p { class: "ppl-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && total > 0 {
                    div { class: "ppl-filters", role: "search",
                        div { class: "ppl-filter",
                            label { class: "ppl-label", r#for: "ot-search", "Search overtime" }
                            input {
                                id: "ot-search",
                                class: "ppl-input",
                                r#type: "search",
                                placeholder: "Reason, state, mode or time",
                                value: "{query_text}",
                                oninput: move |event| {
                                    query.set(event.value());
                                    page_no.set(0);
                                },
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Escape) {
                                        query.set(String::new());
                                        page_no.set(0);
                                    }
                                },
                            }
                        }
                        if state_options.len() > 1 {
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ot-state", "State" }
                                select {
                                    id: "ot-state",
                                    class: "ppl-input",
                                    value: "{state_text}",
                                    onchange: move |event| {
                                        state_pick.set(event.value());
                                        page_no.set(0);
                                    },
                                    option { value: "", "All states" }
                                    for state in state_options.clone() {
                                        option { key: "{state}", value: "{state}", "{state}" }
                                    }
                                }
                            }
                        }
                        if filtered_active {
                            button {
                                class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                onclick: move |_| clear_filters.call(()),
                                "Clear search"
                            }
                        }
                    }
                    p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} overtime requests" }
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No overtime requests yet" }
                        p { class: "ppl-muted", "Overtime requests will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && rows.is_empty() {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No overtime requests match" }
                        p { class: "ppl-muted", "Try a different search or clear the filters." }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| clear_filters.call(()),
                            "Clear search"
                        }
                    }
                }
                div { class: "ppl-rows",
                    for row in rows.clone() {
                        div { class: if manage_id.as_ref() == Some(&row.id) { "ppl-row ppl-row-active ppl-row-static" } else { "ppl-row ppl-row-static" }, key: "{row.id}",
                            span {
                                span { class: "ppl-row-title", "{row.title}" }
                                span { class: "ppl-row-sub", "{row.sub}" }
                            }
                            span { class: "ppl-row-amount", "{row.amount}" }
                            button {
                                class: "ppl-btn ppl-btn-ghost",
                                disabled: commanding,
                                aria_pressed: if manage_id.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| manage_now.call(row.id.clone()),
                                "Manage"
                            }
                        }
                    }
                }
                if !waiting && list_error.is_none() {
                    {pager(filtered_total, page_now, prev_page, next_page)}
                }
            }
            if manage_id.is_some() {
                section { class: "ppl-card ppl-detail", aria_label: "Overtime record",
                    div { class: "ppl-detail-head",
                        h2 { class: "ppl-h2", "Overtime request" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            disabled: commanding,
                            onclick: move |_| close_manage.call(commanded.is_some()),
                            "Close"
                        }
                    }
                    if detail_waiting {
                        p { class: "ppl-muted", "Loading…" }
                    }
                    if let Some(error) = &detail_error {
                        {fail_block(error, retry_detail)}
                    }
                    if let Some(found) = &detail_ready {
                        {overtime_detail(found)}
                        if commanded.is_some() && command_call_error.is_none() {
                            p { class: "ppl-muted", aria_live: "polite", "Updated. Reload to see the latest state." }
                        }
                        if let Some(error) = &command_call_error {
                            {fail_block(error, retry_command)}
                            p { class: "ppl-muted", "Retrying sends this same action with the same reference." }
                        }
                        if !cmd_note.is_empty() {
                            p { class: "ppl-error", role: "alert", "{cmd_note}" }
                        }
                        {
                            let show_submit = can_overtime(found, "submit");
                            let show_withdraw = can_overtime(found, "withdraw");
                            let decide: Vec<&str> = DECIDE_ACTIONS.iter().copied().filter(|action| can_decide_overtime(found, action)).collect();
                            rsx! {
                                if show_submit || show_withdraw || !decide.is_empty() {
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ot-note", "Note" }
                                        textarea {
                                            id: "ot-note",
                                            class: "ppl-input ppl-textarea",
                                            value: "{note_now}",
                                            disabled: commanding,
                                            oninput: move |event| note_text.set(event.value()),
                                        }
                                    }
                                    if found.can_override {
                                        label { class: "ppl-check",
                                            input {
                                                r#type: "checkbox",
                                                checked: override_now,
                                                disabled: commanding,
                                                onchange: move |event| override_pick.set(event.checked()),
                                            }
                                            "Override"
                                        }
                                    }
                                    div { class: "ppl-form-actions",
                                        if show_submit {
                                            button {
                                                class: "ppl-btn",
                                                disabled: commanding,
                                                onclick: move |_| act_now.call("submit".to_owned()),
                                                if commanding { "Sending…" } else { "Submit" }
                                            }
                                        }
                                        for action in decide.clone() {
                                            button {
                                                key: "{action}",
                                                class: "ppl-btn ppl-btn-ghost",
                                                disabled: commanding,
                                                onclick: move |_| act_now.call(action.to_owned()),
                                                "{overtime_action_label(action)}"
                                            }
                                        }
                                        if show_withdraw {
                                            button {
                                                class: "ppl-btn ppl-btn-ghost",
                                                disabled: commanding,
                                                onclick: move |_| act_now.call("withdraw".to_owned()),
                                                if commanding { "Sending…" } else { "Withdraw" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            disabled: commanding,
                            onclick: move |_| reload_detail.call(()),
                            "Reload"
                        }
                    }
                }
            }
            section { class: "ppl-card", aria_label: "New overtime request",
                h2 { class: "ppl-h2", "New overtime request" }
                div { class: "ppl-filter",
                    label { class: "ppl-label", r#for: "ot-mode", "When" }
                    select {
                        id: "ot-mode",
                        class: "ppl-input",
                        value: "{form.mode}",
                        disabled: busy,
                        onchange: move |event| mode_pick.set(event.value()),
                        option { value: "advance", "Planned ahead" }
                        option { value: "retrospective", "Already worked" }
                    }
                }
                div { class: "ppl-filter",
                    label { class: "ppl-label", r#for: "ot-start", "Start" }
                    input {
                        id: "ot-start",
                        class: "ppl-input",
                        r#type: "datetime-local",
                        value: "{form.start_local}",
                        disabled: busy,
                        oninput: move |event| start_text.set(event.value()),
                    }
                }
                div { class: "ppl-filter",
                    label { class: "ppl-label", r#for: "ot-end", "End" }
                    input {
                        id: "ot-end",
                        class: "ppl-input",
                        r#type: "datetime-local",
                        value: "{form.end_local}",
                        disabled: busy,
                        oninput: move |event| end_text.set(event.value()),
                    }
                }
                div { class: "ppl-filter",
                    label { class: "ppl-label", r#for: "ot-tz", "Time zone" }
                    input {
                        id: "ot-tz",
                        class: "ppl-input",
                        r#type: "text",
                        placeholder: "Asia/Bangkok",
                        value: "{form.timezone}",
                        disabled: busy,
                        oninput: move |event| tz_text.set(event.value()),
                    }
                }
                div { class: "ppl-filter",
                    label { class: "ppl-label", r#for: "ot-break", "Break (minutes)" }
                    input {
                        id: "ot-break",
                        class: "ppl-input",
                        r#type: "number",
                        min: "0",
                        max: "1439",
                        value: "{form.break_minutes}",
                        disabled: busy,
                        oninput: move |event| break_text.set(event.value()),
                    }
                }
                div { class: "ppl-filter",
                    label { class: "ppl-label", r#for: "ot-reason", "Reason" }
                    textarea {
                        id: "ot-reason",
                        class: "ppl-input ppl-textarea",
                        value: "{form.reason}",
                        disabled: busy,
                        oninput: move |event| reason_text.set(event.value()),
                    }
                }
                if form.mode == "retrospective" {
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ot-late", "Explanation" }
                        textarea {
                            id: "ot-late",
                            class: "ppl-input ppl-textarea",
                            value: "{form.late_explanation}",
                            disabled: busy,
                            oninput: move |event| late_text.set(event.value()),
                        }
                    }
                }
                if let Some(hint) = &form_hint {
                    p { class: "ppl-muted", "{hint}" }
                }
                if !action_text.is_empty() {
                    p { class: "ppl-error", role: "alert", "{action_text}" }
                }
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        disabled: busy || !form.ok(),
                        onclick: move |_| review_now.call(()),
                        if preview_waiting { "Checking…" } else { "Check calculation" }
                    }
                }
                if preview_waiting {
                    p { class: "ppl-muted", "Checking your overtime…" }
                }
                if let Some(error) = &preview_error {
                    {fail_block(error, retry_preview)}
                }
                if let Some(found) = &preview_ready {
                    div { class: "ppl-preview",
                        p { class: "ppl-muted", aria_live: "polite", "{found.minutes} minutes" }
                        if !found.blockers.is_empty() {
                            ul { class: "ppl-blockers",
                                for blocker in found.blockers.clone() {
                                    li { key: "{blocker}", "{blocker}" }
                                }
                            }
                        }
                        if !found.reviewers.is_empty() {
                            p { class: "ppl-label", "Reviewers" }
                            ul { class: "ppl-blockers",
                                for reviewer in found.reviewers.clone() {
                                    li { key: "{reviewer.user_id}", "{reviewer.stage}: {reviewer.name}" }
                                }
                            }
                        }
                        if found.can_submit {
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn",
                                    disabled: busy,
                                    onclick: move |_| submit_now.call(()),
                                    if creating { "Sending…" } else { "Create draft" }
                                }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    disabled: busy,
                                    onclick: move |_| edit_details.call(()),
                                    "Edit details"
                                }
                            }
                        } else {
                            p { class: "ppl-muted", "Resolve the blockers above, then check the calculation again." }
                        }
                    }
                }
                if let Some(done) = &created {
                    p { class: "ppl-muted", aria_live: "polite", "Draft {done.id} created." }
                }
                if creating {
                    p { class: "ppl-muted", "Sending your request…" }
                }
                if let Some(error) = &create_error {
                    {fail_block(error, retry_create)}
                    if held_now.is_some() {
                        p { class: "ppl-muted", "Retrying sends this same request with the same reference, so it cannot create a duplicate." }
                    }
                }
            }
        }
    }
}

pub fn payslip_row(item: &PayslipItem) -> Row {
    let title = if item.employee_name.trim().is_empty() {
        item.pay_date.clone()
    } else {
        item.employee_name.clone()
    };
    Row {
        id: item.id.clone(),
        title,
        sub: join_bits(&[&item.pay_date, &format!("Revision {}", item.run_revision)]),
        amount: money(item.net_minor, &item.currency),
    }
}

pub fn payslip_rows(page: &PayslipPage) -> Vec<Row> {
    page.items.iter().map(payslip_row).collect()
}

pub fn employees_of(page: &PayslipPage) -> Vec<String> {
    distinct(page.items.iter().map(|item| item.employee_name.clone()))
}

pub fn filter_payslips(page: &PayslipPage, query: &str, employee: &str) -> Vec<PayslipItem> {
    let needle = query.trim().to_lowercase();
    let employee = employee.trim();
    page.items
        .iter()
        .filter(|item| employee.is_empty() || item.employee_name == employee)
        .filter(|item| {
            needle.is_empty()
                || [
                    item.id.as_str(),
                    item.run_id.as_str(),
                    item.pay_date.as_str(),
                    item.currency.as_str(),
                    item.employee_name.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_payslip(detail: &PayslipDetail, id: &str) -> bool {
    detail.id == id
}

pub fn can_export(detail: &PayslipDetail, asked_id: &str) -> bool {
    detail.id == asked_id && !detail.checksum.trim().is_empty()
}

pub fn payslip_period(detail: &PayslipDetail) -> String {
    if detail.period_end.is_empty() || detail.period_end == detail.period_start {
        detail.period_start.clone()
    } else {
        format!("{} – {}", detail.period_start, detail.period_end)
    }
}

pub fn component_rows(detail: &PayslipDetail) -> Vec<(String, String, String)> {
    detail
        .components
        .iter()
        .map(|component| {
            (
                component.label.clone(),
                component.kind.clone(),
                money(component.amount_minor, &detail.currency),
            )
        })
        .collect()
}

pub fn payment_text(detail: &PayslipDetail) -> String {
    detail
        .payment_status
        .clone()
        .filter(|status| !status.trim().is_empty())
        .unwrap_or_else(|| "Not prepared".to_owned())
}

pub fn statutory_text(detail: &PayslipDetail) -> String {
    if detail.statutory {
        match &detail.statutory_adapter_id {
            Some(adapter) if !adapter.trim().is_empty() => format!(
                "Dated Thai payroll calculation · {adapter}. Reviewed employee evidence and engineering calculation checks; external certification is reported separately."
            ),
            _ => "Dated Thai payroll calculation. Reviewed employee evidence and engineering calculation checks; external certification is reported separately.".to_owned(),
        }
    } else if detail.run_mode.trim().is_empty() {
        "Company payroll calculation.".to_owned()
    } else {
        format!("Company payroll calculation · {}.", detail.run_mode)
    }
}

fn payslip_detail_view(detail: &PayslipDetail) -> Element {
    let rows = component_rows(detail);
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Employee" } dd { "{detail.employee_name}" } }
            if !detail.job_title.trim().is_empty() {
                div { class: "ppl-field", dt { "Job title" } dd { "{detail.job_title}" } }
            }
            div { class: "ppl-field", dt { "Company" } dd { "{detail.company_name}" } }
            div { class: "ppl-field", dt { "Period" } dd { "{payslip_period(detail)}" } }
            div { class: "ppl-field", dt { "Pay date" } dd { "{detail.pay_date}" } }
            div { class: "ppl-field", dt { "Gross pay" } dd { "{money(detail.gross_minor, &detail.currency)}" } }
            div { class: "ppl-field", dt { "Employee deductions" } dd { "{money(detail.deductions_minor, &detail.currency)}" } }
            div { class: "ppl-field", dt { "Net payable" } dd { "{money(detail.net_minor, &detail.currency)}" } }
        }
        if !rows.is_empty() {
            p { class: "ppl-label ppl-section-label", "Calculation" }
            dl { class: "ppl-fields",
                for (label, kind, amount) in rows.clone() {
                    div { class: "ppl-field", key: "{label}", dt { "{label} · {kind}" } dd { "{amount}" } }
                }
            }
        }
        p { class: "ppl-muted", "{statutory_text(detail)}" }
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Bank delivery" } dd { "{payment_text(detail)}" } }
            if let Some(batch) = &detail.payment_batch_status {
                if !batch.trim().is_empty() {
                    div { class: "ppl-field", dt { "Batch status" } dd { "{batch}" } }
                }
            }
            if let Some(settled) = &detail.payment_settled_at {
                if !settled.trim().is_empty() {
                    div { class: "ppl-field", dt { "Settled at" } dd { "{settled}" } }
                }
            }
            div { class: "ppl-field", dt { "Run revision" } dd { "{detail.run_revision}" } }
            div { class: "ppl-field", dt { "Source journal" } dd { "{detail.journal_id}" } }
            if !detail.source_digest.trim().is_empty() {
                div { class: "ppl-field", dt { "Source digest" } dd { "{detail.source_digest}" } }
            }
            if let Some(digest) = &detail.statutory_source_digest {
                if detail.statutory && !digest.trim().is_empty() {
                    div { class: "ppl-field", dt { "Thai rule digest" } dd { "{digest}" } }
                }
            }
            div { class: "ppl-field", dt { "Issued copy SHA256" } dd { "{detail.checksum}" } }
        }
    }
}

fn payslip_export_block(
    asked: &Option<String>,
    paired: &Option<(String, Result<String, PeopleError>)>,
    ready: &Option<PayslipDetail>,
    fetch: Callback<String>,
    retry: Callback<()>,
) -> Element {
    let Some(detail) = ready else {
        return rsx! {};
    };
    let allowed = can_export(detail, &detail.id);
    match (asked.as_deref(), paired) {
        (Some(asked_id), Some((eid, Ok(html))))
            if asked_id == detail.id && eid.as_str() == detail.id =>
        {
            let owned = detail.id.clone();
            let text = format!(
                "Issued copy fetched ({} bytes). Issued SHA256 {}.",
                html.len(),
                detail.checksum
            );
            rsx! {
                p { class: "ppl-muted", aria_live: "polite", "{text}" }
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        disabled: !allowed,
                        onclick: move |_| fetch.call(owned.clone()),
                        "Fetch again"
                    }
                }
            }
        }
        (Some(asked_id), Some((eid, Err(error))))
            if asked_id == detail.id && eid.as_str() == detail.id =>
        {
            fail_block(error, retry)
        }
        (Some(asked_id), None) if asked_id == detail.id => {
            rsx! { p { class: "ppl-muted", "Loading issued copy…" } }
        }
        _ => {
            let owned = detail.id.clone();
            rsx! {
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn",
                        disabled: !allowed,
                        onclick: move |_| fetch.call(owned.clone()),
                        "Download issued payslip"
                    }
                }
            }
        }
    }
}

fn payslip_browser(
    port: Arc<dyn PeoplePort>,
    holding_slug: String,
    title: &'static str,
    run_id: Option<String>,
) -> Element {
    let first = port.clone();
    let run_for_list = run_id.clone();
    let list = use_resource(move || {
        let p = first.clone();
        let run_for_list = run_for_list.clone();
        async move {
            match &run_for_list {
                Some(id) => p.list_run_payslips(id).await,
                None => p.list_payslips().await,
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(String::new);
    let mut employee_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let mut export_for = use_signal(|| None::<String>);
    let second = port.clone();
    let detail = use_resource(move || {
        let p = second.clone();
        async move {
            match picked.read().clone() {
                Some(mid) => Some((mid.clone(), p.get_payslip(&mid).await)),
                None => None,
            }
        }
    });
    let third = port.clone();
    let export = use_resource(move || {
        let p = third.clone();
        async move {
            match export_for.read().clone() {
                Some(mid) => Some((mid.clone(), p.get_payslip_export(&mid).await)),
                None => None,
            }
        }
    });
    let got = list.read();
    let query_text = query.read().clone();
    let employee_text = employee_pick.read().clone();
    let filtered_active = !query_text.trim().is_empty() || !employee_text.trim().is_empty();
    let (page_items, employee_options) = match view((*got).as_ref()) {
        View::Ready(page) => (
            filter_payslips(page, &query_text, &employee_text),
            employees_of(page),
        ),
        _ => (Vec::new(), Vec::new()),
    };
    let total = match view((*got).as_ref()) {
        View::Ready(page) => page.items.len(),
        _ => 0,
    };
    let filtered_total = page_items.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(_) => (
            page_slice(&page_items, page_now)
                .iter()
                .map(payslip_row)
                .collect::<Vec<Row>>(),
            None,
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_detail = detail.read();
    let detail_paired = (*got_detail).clone().flatten();
    let detail_match = match (&detail_paired, &want) {
        (Some((mid, result)), Some(want_id)) if mid == want_id => Some(result.clone()),
        _ => None,
    };
    let detail_ready = match &detail_match {
        Some(Ok(found)) if want.as_deref() == Some(found.id.as_str()) => Some(found.clone()),
        _ => None,
    };
    let detail_error = match &detail_match {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let detail_waiting = want.is_some() && (*got_detail).is_none();
    let export_asked = export_for.read().clone();
    let got_export = export.read();
    let export_paired = (*got_export).clone().flatten();
    let exporting = export_asked.is_some() && export_paired.is_none();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        employee_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail;
        r.restart();
    });
    let retry_export = Callback::new(move |_: ()| {
        let mut r = export;
        r.restart();
    });
    let pick_now = {
        let detail_res = detail;
        let export_res = export;
        Callback::new(move |id: String| {
            picked.set(Some(id));
            export_for.set(None);
            let mut e = export_res;
            e.restart();
            let mut d = detail_res;
            d.restart();
        })
    };
    let close_now = {
        let detail_res = detail;
        let export_res = export;
        Callback::new(move |_: ()| {
            picked.set(None);
            export_for.set(None);
            let mut e = export_res;
            e.restart();
            let mut d = detail_res;
            d.restart();
        })
    };
    let fetch_now = {
        let ready = detail_ready.clone();
        let want_now = want.clone();
        let export_res = export;
        Callback::new(move |id: String| {
            if exporting {
                return;
            }
            let (Some(found), Some(want_id)) = (&ready, &want_now) else {
                return;
            };
            if !selected_payslip(found, want_id) || !can_export(found, &id) {
                return;
            }
            export_for.set(Some(id));
            let mut r = export_res;
            r.restart();
        })
    };
    let (empty_title, empty_text) = if run_id.is_some() {
        (
            "No payslips for this run yet",
            "Issued copies for this run will appear here.",
        )
    } else {
        (
            "No issued payslips yet",
            "Issued employee payslips will appear here after a payroll run is posted.",
        )
    };
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            section { class: "ppl-card", aria_label: "Payslips",
                h2 { class: "ppl-h2", "{title}" }
                if waiting {
                    p { class: "ppl-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && total > 0 {
                    div { class: "ppl-filters", role: "search",
                        div { class: "ppl-filter",
                            label { class: "ppl-label", r#for: "ps-search", "Search payslips" }
                            input {
                                id: "ps-search",
                                class: "ppl-input",
                                r#type: "search",
                                placeholder: "Employee, pay date or run",
                                value: "{query_text}",
                                oninput: move |event| {
                                    query.set(event.value());
                                    page_no.set(0);
                                },
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Escape) {
                                        query.set(String::new());
                                        page_no.set(0);
                                    }
                                },
                            }
                        }
                        if employee_options.len() > 1 {
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ps-employee", "Employee" }
                                select {
                                    id: "ps-employee",
                                    class: "ppl-input",
                                    value: "{employee_text}",
                                    onchange: move |event| {
                                        employee_pick.set(event.value());
                                        page_no.set(0);
                                    },
                                    option { value: "", "All employees" }
                                    for employee in employee_options.clone() {
                                        option { key: "{employee}", value: "{employee}", "{employee}" }
                                    }
                                }
                            }
                        }
                        if filtered_active {
                            button {
                                class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                onclick: move |_| clear_filters.call(()),
                                "Clear search"
                            }
                        }
                    }
                    p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} payslips" }
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "{empty_title}" }
                        p { class: "ppl-muted", "{empty_text}" }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && rows.is_empty() {
                    div { class: "ppl-empty",
                        p { class: "ppl-empty-title", "No payslips match" }
                        p { class: "ppl-muted", "Try a different search or clear the filters." }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| clear_filters.call(()),
                            "Clear search"
                        }
                    }
                }
                div { class: "ppl-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ppl-row ppl-row-active" } else { "ppl-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| pick_now.call(row.id.clone()),
                            span {
                                span { class: "ppl-row-title", "{row.title}" }
                                span { class: "ppl-row-sub", "{row.sub}" }
                            }
                            span { class: "ppl-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() {
                    {pager(filtered_total, page_now, prev_page, next_page)}
                }
            }
            if want.is_some() {
                section { class: "ppl-card ppl-detail", aria_label: "Payslip record",
                    div { class: "ppl-detail-head",
                        h2 { class: "ppl-h2", "Issued payslip" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| close_now.call(()),
                            "Close"
                        }
                    }
                    if detail_waiting {
                        p { class: "ppl-muted", "Loading…" }
                    }
                    if let Some(error) = &detail_error {
                        {fail_block(error, retry_detail)}
                    }
                    if let Some(found) = &detail_ready {
                        {payslip_detail_view(found)}
                        {payslip_export_block(&export_asked, &export_paired, &detail_ready, fetch_now, retry_export)}
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PayslipList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    payslip_browser(port, holding_slug, "My payslips", None)
}

#[allow(non_snake_case)]
pub fn RunPayslipList(port: Arc<dyn PeoplePort>, holding_slug: String, run_id: String) -> Element {
    payslip_browser(port, holding_slug, "Run payslips", Some(run_id))
}

#[allow(non_snake_case)]
pub fn PayslipRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_payslip(&want).await }
    });
    let mut export_for = use_signal(|| None::<String>);
    let second = port.clone();
    let export = use_resource(move || {
        let p = second.clone();
        async move {
            match export_for.read().clone() {
                Some(mid) => Some((mid.clone(), p.get_payslip_export(&mid).await)),
                None => None,
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_export = Callback::new(move |_: ()| {
        let mut r = export;
        r.restart();
    });
    let ready = match view((*got).as_ref()) {
        View::Ready(found) if selected_payslip(found, &id) => Some(found.clone()),
        _ => None,
    };
    let asked = export_for.read().clone();
    let got_export = export.read();
    let paired = (*got_export).clone().flatten();
    let exporting = asked.is_some() && paired.is_none();
    let fetch_now = {
        let ready_now = ready.clone();
        let target = id.clone();
        let export_res = export;
        Callback::new(move |eid: String| {
            if exporting {
                return;
            }
            let Some(found) = &ready_now else {
                return;
            };
            if !can_export(found, &target) || eid != target {
                return;
            }
            export_for.set(Some(eid));
            let mut r = export_res;
            r.restart();
        })
    };
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Issued payslip", &holding_slug)}
            section { class: "ppl-card", aria_label: "Payslip record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(found) => {
                        if !selected_payslip(found, &id) {
                            rsx! { p { class: "ppl-muted", "Loading…" } }
                        } else {
                            rsx! {
                                {payslip_detail_view(found)}
                                {payslip_export_block(&asked, &paired, &ready, fetch_now, retry_export)}
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn plan_row(plan: &BenefitPlan) -> Row {
    Row {
        id: plan.id.clone(),
        title: plan.name.clone(),
        sub: join_bits(&[
            &plan.provider,
            &plan.coverage_type,
            &plan.status,
            &plan.effective_from,
        ]),
        amount: money(plan.employee_deduction_minor, &plan.currency),
    }
}

pub fn plan_rows(workspace: &BenefitWorkspace) -> Vec<Row> {
    workspace.plans.iter().map(plan_row).collect()
}

pub fn window_row(window: &BenefitWindow) -> Row {
    Row {
        id: window.id.clone(),
        title: window.name.clone(),
        sub: join_bits(&[&window.opens_on, &window.closes_on, &window.status]),
        amount: window.effective_on.clone(),
    }
}

pub fn window_rows(workspace: &BenefitWorkspace) -> Vec<Row> {
    workspace.windows.iter().map(window_row).collect()
}

pub fn dependent_row(dependent: &BenefitDependent) -> Row {
    Row {
        id: dependent.id.clone(),
        title: dependent.name.clone(),
        sub: join_bits(&[
            &dependent.relationship,
            &dependent.birth_date,
            &dependent.status,
        ]),
        amount: dependent.person_id.clone(),
    }
}

pub fn dependent_rows(workspace: &BenefitWorkspace) -> Vec<Row> {
    workspace.dependents.iter().map(dependent_row).collect()
}

pub fn election_row(election: &BenefitElection) -> Row {
    Row {
        id: election.id.clone(),
        title: election.plan_name.clone(),
        sub: join_bits(&[
            &election.employee_name,
            &election.status,
            &election.effective_from,
        ]),
        amount: money(election.employee_deduction_minor, &election.currency),
    }
}

pub fn election_rows(workspace: &BenefitWorkspace) -> Vec<Row> {
    workspace.elections.iter().map(election_row).collect()
}

pub fn election_statuses_of(workspace: &BenefitWorkspace) -> Vec<String> {
    distinct(workspace.elections.iter().map(|item| item.status.clone()))
}

pub fn filter_elections(
    workspace: &BenefitWorkspace,
    query: &str,
    status: &str,
) -> Vec<BenefitElection> {
    let needle = query.trim().to_lowercase();
    let status = status.trim();
    workspace
        .elections
        .iter()
        .filter(|item| status.is_empty() || item.status.eq_ignore_ascii_case(status))
        .filter(|item| {
            needle.is_empty()
                || [
                    item.id.as_str(),
                    item.person_id.as_str(),
                    item.plan_id.as_str(),
                    item.plan_name.as_str(),
                    item.employee_name.as_str(),
                    item.coverage_type.as_str(),
                    item.currency.as_str(),
                    item.status.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_benefit(detail: &BenefitDetail, id: &str) -> bool {
    detail.election.id == id
}

pub fn benefit_purchase_allows(purchase: Option<&BenefitPurchase>, new_work: bool) -> bool {
    match purchase {
        None => true,
        Some(controls) => {
            if new_work {
                controls.new_work
            } else {
                controls.settle_existing
            }
        }
    }
}

pub fn benefit_history_allows(purchase: Option<&BenefitPurchase>) -> bool {
    match purchase {
        None => true,
        Some(controls) => controls.history,
    }
}

fn benefit_review_role(workspace: &BenefitWorkspace) -> bool {
    workspace.can_write && workspace.can_review
}

pub fn can_benefit_plan(workspace: &BenefitWorkspace, plan: &BenefitPlan, action: &str) -> bool {
    if !benefit_review_role(workspace) {
        return false;
    }
    let from_ok = match action {
        "publish" | "reject" => plan.status == "draft",
        "retire" => plan.status == "published",
        _ => false,
    };
    if !from_ok {
        return false;
    }
    if matches!(action, "publish" | "reject") && plan.created_by == workspace.actor_id {
        return false;
    }
    benefit_purchase_allows(workspace.purchase.as_ref(), action == "publish")
}

pub fn plan_actions(workspace: &BenefitWorkspace, plan: &BenefitPlan) -> Vec<&'static str> {
    ["publish", "reject", "retire"]
        .into_iter()
        .filter(|action| can_benefit_plan(workspace, plan, action))
        .collect()
}

pub fn can_benefit_window(
    workspace: &BenefitWorkspace,
    window: &BenefitWindow,
    action: &str,
) -> bool {
    if !benefit_review_role(workspace) {
        return false;
    }
    let from_ok = match action {
        "open" | "cancel" => window.status == "draft",
        "close" => window.status == "open",
        _ => false,
    };
    if !from_ok {
        return false;
    }
    if action == "open" && window.created_by == workspace.actor_id {
        return false;
    }
    benefit_purchase_allows(workspace.purchase.as_ref(), action == "open")
}

pub fn window_actions(workspace: &BenefitWorkspace, window: &BenefitWindow) -> Vec<&'static str> {
    ["open", "close", "cancel"]
        .into_iter()
        .filter(|action| can_benefit_window(workspace, window, action))
        .collect()
}

pub fn can_benefit_dependent(
    workspace: &BenefitWorkspace,
    dependent: &BenefitDependent,
    action: &str,
) -> bool {
    if !benefit_review_role(workspace) {
        return false;
    }
    let from_ok = match action {
        "verify" | "reject" => dependent.status == "pending",
        "remove" => dependent.status == "verified",
        _ => false,
    };
    if !from_ok {
        return false;
    }
    if action == "verify" && dependent.created_by == workspace.actor_id {
        return false;
    }
    benefit_purchase_allows(workspace.purchase.as_ref(), false)
}

pub fn dependent_actions(
    workspace: &BenefitWorkspace,
    dependent: &BenefitDependent,
) -> Vec<&'static str> {
    ["verify", "reject", "remove"]
        .into_iter()
        .filter(|action| can_benefit_dependent(workspace, dependent, action))
        .collect()
}

pub fn can_benefit_election(detail: &BenefitDetail, action: &str) -> bool {
    let election = &detail.election;
    let from_ok = match action {
        "submit" | "cancel" => election.status == "elected",
        "acknowledge" => election.status == "submitted",
        "release" => election.status == "acknowledged",
        _ => false,
    };
    if !from_ok || !detail.can_write {
        return false;
    }
    if action == "submit" {
        if !detail.is_owner {
            return false;
        }
    } else if !detail.can_review {
        return false;
    }
    if action == "release"
        && detail.election.acknowledged_by.as_deref() == Some(detail.actor_id.as_str())
    {
        return false;
    }
    benefit_purchase_allows(detail.purchase.as_ref(), false)
}

pub fn election_actions(detail: &BenefitDetail) -> Vec<&'static str> {
    ["submit", "cancel", "acknowledge", "release"]
        .into_iter()
        .filter(|action| can_benefit_election(detail, action))
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BenefitElectionForm {
    pub plan_id: String,
    pub window_id: String,
    pub dependent_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitElectionDraft {
    pub req: BenefitElectionCreate,
    pub key: String,
}

pub fn plan_benefit_election(
    current: &Option<BenefitElectionDraft>,
    workspace: &BenefitWorkspace,
    form: &BenefitElectionForm,
) -> Option<BenefitElectionDraft> {
    if !workspace.can_write {
        return None;
    }
    if !benefit_purchase_allows(workspace.purchase.as_ref(), true) {
        return None;
    }
    let plan_id = form.plan_id.trim();
    let window_id = form.window_id.trim();
    let plan = workspace
        .plans
        .iter()
        .find(|plan| plan.id == plan_id && plan.status == "published")?;
    let window = workspace
        .windows
        .iter()
        .find(|window| window.id == window_id && window.status == "open")?;
    if form.dependent_ids.len() > 20 {
        return None;
    }
    let mut dependent_ids: Vec<String> = Vec::new();
    for id in &form.dependent_ids {
        let id = id.trim().to_owned();
        if id.is_empty() || dependent_ids.contains(&id) {
            return None;
        }
        let verified = workspace
            .dependents
            .iter()
            .any(|item| item.id == id && item.status == "verified");
        if !verified {
            return None;
        }
        dependent_ids.push(id);
    }
    if plan.coverage_type == "family" && dependent_ids.is_empty() {
        return None;
    }
    let req = BenefitElectionCreate {
        plan_id: plan.id.clone(),
        plan_version: plan.version,
        window_id: window.id.clone(),
        window_version: window.version,
        dependent_ids,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-benefits-elect")?;
    Some(BenefitElectionDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BenefitDependentForm {
    pub name: String,
    pub relationship: String,
    pub birth_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitDependentDraft {
    pub req: BenefitDependentCreate,
    pub key: String,
}

pub fn plan_benefit_dependent(
    current: &Option<BenefitDependentDraft>,
    workspace: &BenefitWorkspace,
    form: &BenefitDependentForm,
) -> Option<BenefitDependentDraft> {
    if !workspace.can_write {
        return None;
    }
    if !benefit_purchase_allows(workspace.purchase.as_ref(), true) {
        return None;
    }
    let name = form.name.trim();
    let relationship = form.relationship.trim();
    if name.is_empty() || name.chars().count() > 160 {
        return None;
    }
    if relationship.is_empty() || relationship.chars().count() > 80 {
        return None;
    }
    if !valid_date(form.birth_date.trim()) {
        return None;
    }
    let req = BenefitDependentCreate {
        name: name.to_owned(),
        relationship: relationship.to_owned(),
        birth_date: form.birth_date.trim().to_owned(),
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-benefits-dependent")?;
    Some(BenefitDependentDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitCommandDraft {
    pub req: BenefitCommand,
    pub key: String,
}

fn benefit_action_fields(
    action: &str,
    reason: &str,
    provider_reference: &str,
) -> Option<(String, Option<String>)> {
    let reason = reason.trim().to_owned();
    if !(3..=3000).contains(&reason.chars().count()) {
        return None;
    }
    let reference = provider_reference.trim().to_owned();
    let provider = if reference.is_empty() {
        None
    } else {
        if !(2..=160).contains(&reference.chars().count()) {
            return None;
        }
        Some(reference)
    };
    if action == "acknowledge" && provider.is_none() {
        return None;
    }
    Some((reason, provider))
}

fn plan_benefit_command(
    current: &Option<BenefitCommandDraft>,
    req: BenefitCommand,
) -> Option<BenefitCommandDraft> {
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-benefits-act")?;
    Some(BenefitCommandDraft { req, key })
}

pub fn plan_benefit_election_action(
    current: &Option<BenefitCommandDraft>,
    detail: &BenefitDetail,
    asked_id: &str,
    action: &str,
    reason: &str,
    provider_reference: &str,
) -> Option<BenefitCommandDraft> {
    if detail.election.id != asked_id || !can_benefit_election(detail, action) {
        return None;
    }
    let (reason, provider) = benefit_action_fields(action, reason, provider_reference)?;
    let req = BenefitCommand {
        entity: "election".to_owned(),
        id: detail.election.id.clone(),
        action: action.to_owned(),
        expected_version: detail.election.version,
        reason,
        provider_reference: provider,
        attachment_set_ids: Vec::new(),
    };
    plan_benefit_command(current, req)
}

pub fn plan_benefit_record_action(
    current: &Option<BenefitCommandDraft>,
    workspace: &BenefitWorkspace,
    entity: &str,
    record_id: &str,
    action: &str,
    reason: &str,
    provider_reference: &str,
) -> Option<BenefitCommandDraft> {
    let expected_version = match entity {
        "plan" => {
            let plan = workspace.plans.iter().find(|plan| plan.id == record_id)?;
            if !can_benefit_plan(workspace, plan, action) {
                return None;
            }
            plan.version
        }
        "window" => {
            let window = workspace
                .windows
                .iter()
                .find(|window| window.id == record_id)?;
            if !can_benefit_window(workspace, window, action) {
                return None;
            }
            window.version
        }
        "dependent" => {
            let dependent = workspace
                .dependents
                .iter()
                .find(|item| item.id == record_id)?;
            if !can_benefit_dependent(workspace, dependent, action) {
                return None;
            }
            dependent.version
        }
        _ => return None,
    };
    let (reason, provider) = benefit_action_fields(action, reason, provider_reference)?;
    let req = BenefitCommand {
        entity: entity.to_owned(),
        id: record_id.to_owned(),
        action: action.to_owned(),
        expected_version,
        reason,
        provider_reference: provider,
        attachment_set_ids: Vec::new(),
    };
    plan_benefit_command(current, req)
}

pub fn benefit_action_label(action: &str) -> &'static str {
    match action {
        "publish" => "Publish plan",
        "reject" => "Reject",
        "retire" => "Retire plan",
        "open" => "Open window",
        "close" => "Close window",
        "cancel" => "Cancel",
        "verify" => "Verify dependent",
        "remove" => "Remove dependent",
        "submit" => "Submit election",
        "acknowledge" => "Record provider acknowledgement",
        "release" => "Release payroll input",
        _ => "Action",
    }
}

pub fn benefit_purchase_note(purchase: Option<&BenefitPurchase>) -> Option<String> {
    let controls = purchase?;
    if controls.new_work {
        None
    } else if controls.settle_existing {
        Some(
            "Benefits history remains available. Existing enrollments and provider work can be completed."
                .to_owned(),
        )
    } else {
        Some("Benefits history remains available. This package is read only.".to_owned())
    }
}

fn benefit_detail_view(detail: &BenefitDetail) -> Element {
    let election = &detail.election;
    let actions = election_actions(detail)
        .iter()
        .map(|action| benefit_action_label(action))
        .collect::<Vec<&str>>()
        .join(" · ");
    let history: Vec<String> = detail
        .history
        .iter()
        .map(|event| join_bits(&[&event.action, &event.status, &event.actor_id, &event.reason]))
        .collect();
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Plan" } dd { "{election.plan_name}" } }
            div { class: "ppl-field", dt { "Employee" } dd { "{election.employee_name}" } }
            div { class: "ppl-field", dt { "Coverage" } dd { "{election.coverage_type}" } }
            div { class: "ppl-field", dt { "Status" } dd { "{election.status}" } }
            div { class: "ppl-field", dt { "Employee deduction" } dd { "{money(election.employee_deduction_minor, &election.currency)}" } }
            div { class: "ppl-field", dt { "Employer cost" } dd { "{money(election.employer_cost_minor, &election.currency)}" } }
            div { class: "ppl-field", dt { "Effective from" } dd { "{election.effective_from}" } }
            div { class: "ppl-field", dt { "Plan status" } dd { "{election.plan_status}" } }
        }
        if let Some(reference) = &election.provider_reference {
            if !reference.trim().is_empty() {
                p { class: "ppl-muted", "Provider reference: {reference}" }
            }
        }
        if let Some(payroll) = &detail.payroll {
            p { class: "ppl-muted", "Payroll input {payroll.status} · {money(payroll.employee_deduction_minor, &payroll.currency)}" }
        }
        if !actions.is_empty() {
            p { class: "ppl-muted", "Available actions: {actions}" }
        }
        if !history.is_empty() {
            p { class: "ppl-label ppl-section-label", "History" }
            div { class: "ppl-rows",
                for line in history.iter() {
                    span { class: "ppl-row ppl-row-static", key: "{line}", "{line}" }
                }
            }
        }
    }
}

fn benefits_browser(
    port: Arc<dyn PeoplePort>,
    holding_slug: String,
    title: &'static str,
    personal: bool,
) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_benefits(personal).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(String::new);
    let mut status_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let mut enroll_plan_pick = use_signal(String::new);
    let mut enroll_window_pick = use_signal(String::new);
    let mut enroll_deps = use_signal(Vec::<String>::new);
    let mut enroll_held = use_signal(|| None::<BenefitElectionDraft>);
    let mut enroll_error = use_signal(String::new);
    let mut dep_name = use_signal(String::new);
    let mut dep_rel = use_signal(String::new);
    let mut dep_birth = use_signal(String::new);
    let mut dep_held = use_signal(|| None::<BenefitDependentDraft>);
    let mut dep_error = use_signal(String::new);
    let mut act_reason = use_signal(String::new);
    let mut act_provider = use_signal(String::new);
    let mut act_held = use_signal(|| None::<BenefitCommandDraft>);
    let mut act_error = use_signal(String::new);
    let second = port.clone();
    let detail = use_resource(move || {
        let p = second.clone();
        async move {
            match picked.read().clone() {
                Some(mid) => Some((mid.clone(), p.get_benefit_detail(&mid).await)),
                None => None,
            }
        }
    });
    let third = port.clone();
    let enroll = use_resource(move || {
        let p = third.clone();
        async move {
            match enroll_held.read().clone() {
                Some(draft) => {
                    let result = p.create_benefit_election(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let fourth = port.clone();
    let dep_create = use_resource(move || {
        let p = fourth.clone();
        async move {
            match dep_held.read().clone() {
                Some(draft) => {
                    let result = p.create_benefit_dependent(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let fifth = port.clone();
    let act = use_resource(move || {
        let p = fifth.clone();
        async move {
            match act_held.read().clone() {
                Some(draft) => {
                    let result = p.command_benefit(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = workspace.read();
    let query_text = query.read().clone();
    let status_text = status_pick.read().clone();
    let filtered_active = !query_text.trim().is_empty() || !status_text.trim().is_empty();
    let ready_workspace = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let list_error = match view((*got).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let waiting = (*got).is_none();
    let (page_items, status_options) = match &ready_workspace {
        Some(found) => (
            filter_elections(found, &query_text, &status_text),
            election_statuses_of(found),
        ),
        None => (Vec::new(), Vec::new()),
    };
    let filtered_total = page_items.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let rows: Vec<Row> = page_slice(&page_items, page_now)
        .iter()
        .map(election_row)
        .collect();
    let want = picked.read().clone();
    let got_detail = detail.read();
    let detail_paired = (*got_detail).clone().flatten();
    let detail_match = match (&detail_paired, &want) {
        (Some((mid, result)), Some(want_id)) if mid == want_id => Some(result.clone()),
        _ => None,
    };
    let detail_ready = match &detail_match {
        Some(Ok(found)) if want.as_deref() == Some(found.election.id.as_str()) => {
            Some(found.clone())
        }
        _ => None,
    };
    let detail_error = match &detail_match {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let detail_waiting = want.is_some() && (*got_detail).is_none();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        status_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail;
        r.restart();
    });
    let pick_now = {
        let detail_res = detail;
        Callback::new(move |id: String| {
            picked.set(Some(id));
            let mut d = detail_res;
            d.restart();
        })
    };
    let close_now = {
        let detail_res = detail;
        Callback::new(move |_: ()| {
            picked.set(None);
            let mut d = detail_res;
            d.restart();
        })
    };
    let enroll_held_now = enroll_held.read().clone();
    let got_enroll = enroll.read();
    let enroll_paired = (*got_enroll).clone().flatten();
    let enroll_result = match (&enroll_paired, &enroll_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let enrolled = match &enroll_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let enroll_call_error = match &enroll_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let enrolling = enroll_held_now.is_some() && enroll_result.is_none();
    let enroll_note = enroll_error.read().clone();
    let dep_held_now = dep_held.read().clone();
    let got_dep = dep_create.read();
    let dep_paired = (*got_dep).clone().flatten();
    let dep_result = match (&dep_paired, &dep_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let dep_created = match &dep_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let dep_call_error = match &dep_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let dep_creating = dep_held_now.is_some() && dep_result.is_none();
    let dep_note = dep_error.read().clone();
    let act_held_now = act_held.read().clone();
    let got_act = act.read();
    let act_paired = (*got_act).clone().flatten();
    let act_result = match (&act_paired, &act_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let act_done = match &act_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let act_call_error = match &act_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let act_busy = act_held_now.is_some() && act_result.is_none();
    let act_note = act_error.read().clone();
    let enroll_form = BenefitElectionForm {
        plan_id: enroll_plan_pick.read().clone(),
        window_id: enroll_window_pick.read().clone(),
        dependent_ids: enroll_deps.read().clone(),
    };
    let enroll_deps_now = enroll_deps.read().clone();
    let retry_enroll = Callback::new(move |_: ()| {
        let mut r = enroll;
        r.restart();
    });
    let retry_dep = Callback::new(move |_: ()| {
        let mut r = dep_create;
        r.restart();
    });
    let retry_act = Callback::new(move |_: ()| {
        let mut r = act;
        r.restart();
    });
    let enroll_now = {
        let ws_now = ready_workspace.clone();
        let form_now = enroll_form.clone();
        let enroll_res = enroll;
        Callback::new(move |_: ()| {
            if enroll_held.read().is_some() && (*enroll_res.read()).is_none() {
                return;
            }
            enroll_error.set(String::new());
            let Some(ws) = ws_now.clone() else {
                return;
            };
            let held_now = enroll_held.read().clone();
            match plan_benefit_election(&held_now, &ws, &form_now) {
                Some(draft) => {
                    enroll_held.set(Some(draft));
                    let mut r = enroll_res;
                    r.restart();
                }
                None => {
                    enroll_error.set(
                        "Choose a published plan, an open window and verified dependents."
                            .to_owned(),
                    );
                }
            }
        })
    };
    let dep_now = {
        let ws_now = ready_workspace.clone();
        let dep_res = dep_create;
        Callback::new(move |_: ()| {
            if dep_held.read().is_some() && (*dep_res.read()).is_none() {
                return;
            }
            dep_error.set(String::new());
            let Some(ws) = ws_now.clone() else {
                return;
            };
            let form_now = BenefitDependentForm {
                name: dep_name.read().clone(),
                relationship: dep_rel.read().clone(),
                birth_date: dep_birth.read().clone(),
            };
            let held_now = dep_held.read().clone();
            match plan_benefit_dependent(&held_now, &ws, &form_now) {
                Some(draft) => {
                    dep_held.set(Some(draft));
                    let mut r = dep_res;
                    r.restart();
                }
                None => {
                    dep_error.set("Review the dependent details and try again.".to_owned());
                }
            }
        })
    };
    let act_reason_text = act_reason.read().clone();
    let act_provider_text = act_provider.read().clone();
    let dep_name_text = dep_name.read().clone();
    let dep_rel_text = dep_rel.read().clone();
    let dep_birth_text = dep_birth.read().clone();
    let act_record_now = {
        let ws_now = ready_workspace.clone();
        let act_res = act;
        Callback::new(
            move |(entity, record_id, action): (String, String, String)| {
                if act_held.read().is_some() && (*act_res.read()).is_none() {
                    return;
                }
                act_error.set(String::new());
                let Some(ws) = ws_now.clone() else {
                    return;
                };
                let reason_now = act_reason.read().clone();
                let provider_now = act_provider.read().clone();
                let held_now = act_held.read().clone();
                match plan_benefit_record_action(
                    &held_now,
                    &ws,
                    &entity,
                    &record_id,
                    &action,
                    &reason_now,
                    &provider_now,
                ) {
                    Some(draft) => {
                        act_held.set(Some(draft));
                        let mut r = act_res;
                        r.restart();
                    }
                    None => {
                        act_error.set(
                            "Review the reason and reload this record before acting.".to_owned(),
                        );
                    }
                }
            },
        )
    };
    let act_election_now = {
        let detail_now = detail_ready.clone();
        let act_res = act;
        Callback::new(move |action: String| {
            if act_held.read().is_some() && (*act_res.read()).is_none() {
                return;
            }
            act_error.set(String::new());
            let Some(found) = detail_now.clone() else {
                return;
            };
            let reason_now = act_reason.read().clone();
            let provider_now = act_provider.read().clone();
            let held_now = act_held.read().clone();
            match plan_benefit_election_action(
                &held_now,
                &found,
                &found.election.id.clone(),
                &action,
                &reason_now,
                &provider_now,
            ) {
                Some(draft) => {
                    act_held.set(Some(draft));
                    let mut r = act_res;
                    r.restart();
                }
                None => {
                    act_error.set(
                        "Review the reason and reload this election before acting.".to_owned(),
                    );
                }
            }
        })
    };
    let (plan_value, plan_caption) = tile(view((*got).as_ref()), |found: &BenefitWorkspace| {
        found.plans.len()
    });
    let (election_value, election_caption) =
        tile(view((*got).as_ref()), |found: &BenefitWorkspace| {
            found.elections.len()
        });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            section { class: "ppl-tiles", aria_label: "Benefits summary",
                div { class: "ppl-tile",
                    span { class: "ppl-tile-label", "Benefit plans" }
                    span { class: "ppl-tile-value", "{plan_value}" }
                    span { class: "ppl-tile-caption", "{plan_caption}" }
                }
                div { class: "ppl-tile",
                    span { class: "ppl-tile-label", "Elections" }
                    span { class: "ppl-tile-value", "{election_value}" }
                    span { class: "ppl-tile-caption", "{election_caption}" }
                }
            }
            if waiting {
                p { class: "ppl-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if let Some(found) = &ready_workspace {
                if let Some(note) = benefit_purchase_note(found.purchase.as_ref()) {
                    div { class: "ppl-notice", role: "note",
                        p { class: "ppl-notice-title", "Benefits package" }
                        p { class: "ppl-muted", "{note}" }
                    }
                }
                section { class: "ppl-card", aria_label: "Record actions",
                    h2 { class: "ppl-h2", "Record actions" }
                    div { class: "ppl-fields",
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "bn-act-reason", "Reason" }
                            input {
                                id: "bn-act-reason",
                                class: "ppl-input",
                                value: "{act_reason_text}",
                                oninput: move |event| act_reason.set(event.value()),
                            }
                        }
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "bn-act-provider", "Provider reference" }
                            input {
                                id: "bn-act-provider",
                                class: "ppl-input",
                                value: "{act_provider_text}",
                                oninput: move |event| act_provider.set(event.value()),
                            }
                        }
                    }
                    if !act_note.is_empty() {
                        p { class: "ppl-error", role: "alert", "{act_note}" }
                    }
                    if let Some(done) = &act_done {
                        p { class: "ppl-muted", aria_live: "polite", "Updated {done.id} — {done.status} (version {done.version})" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| retry_list.call(()),
                            "Reload benefits"
                        }
                    }
                    if let Some(error) = &act_call_error {
                        {fail_block(error, retry_act)}
                    }
                }
                section { class: "ppl-card", aria_label: "Benefit plans",
                    h2 { class: "ppl-h2", "Benefit plans" }
                    if found.plans.is_empty() {
                        p { class: "ppl-muted", "No benefit plans yet." }
                    }
                    div { class: "ppl-rows",
                        for plan in found.plans.clone() {
                            div { key: "{plan.id}",
                                span { class: "ppl-row ppl-row-static",
                                    span {
                                        span { class: "ppl-row-title", "{plan_row(&plan).title}" }
                                        span { class: "ppl-row-sub", "{plan_row(&plan).sub}" }
                                    }
                                    span { class: "ppl-row-amount", "{plan_row(&plan).amount}" }
                                }
                                div { class: "ppl-form-actions",
                                    for action in plan_actions(found, &plan) {
                                        { let plan_id = plan.id.clone();
                                          rsx! { button {
                                            key: "{action}",
                                            class: "ppl-btn ppl-btn-ghost",
                                            disabled: act_busy,
                                            onclick: move |_| act_record_now.call(("plan".to_owned(), plan_id.clone(), action.to_owned())),
                                            "{benefit_action_label(action)}"
                                          } } }
                                    }
                                }
                            }
                        }
                    }
                }
                section { class: "ppl-card", aria_label: "Enrollment windows",
                    h2 { class: "ppl-h2", "Enrollment windows" }
                    if found.windows.is_empty() {
                        p { class: "ppl-muted", "No enrollment windows yet." }
                    }
                    div { class: "ppl-rows",
                        for window in found.windows.clone() {
                            div { key: "{window.id}",
                                span { class: "ppl-row ppl-row-static",
                                    span {
                                        span { class: "ppl-row-title", "{window_row(&window).title}" }
                                        span { class: "ppl-row-sub", "{window_row(&window).sub}" }
                                    }
                                    span { class: "ppl-row-amount", "{window_row(&window).amount}" }
                                }
                                div { class: "ppl-form-actions",
                                    for action in window_actions(found, &window) {
                                        { let window_id = window.id.clone();
                                          rsx! { button {
                                            key: "{action}",
                                            class: "ppl-btn ppl-btn-ghost",
                                            disabled: act_busy,
                                            onclick: move |_| act_record_now.call(("window".to_owned(), window_id.clone(), action.to_owned())),
                                            "{benefit_action_label(action)}"
                                          } } }
                                    }
                                }
                            }
                        }
                    }
                }
                section { class: "ppl-card", aria_label: "Benefit elections",
                    h2 { class: "ppl-h2", "Elections" }
                    if found.elections.is_empty() {
                        p { class: "ppl-muted", "No elections yet." }
                    }
                    if !found.elections.is_empty() {
                        div { class: "ppl-filters", role: "search",
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "bn-search", "Search elections" }
                                input {
                                    id: "bn-search",
                                    class: "ppl-input",
                                    r#type: "search",
                                    placeholder: "Employee, plan or status",
                                    value: "{query_text}",
                                    oninput: move |event| {
                                        query.set(event.value());
                                        page_no.set(0);
                                    },
                                    onkeydown: move |event| {
                                        if event.key() == Key::Named(NamedKey::Escape) {
                                            query.set(String::new());
                                            page_no.set(0);
                                        }
                                    },
                                }
                            }
                            if status_options.len() > 1 {
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "bn-status", "Status" }
                                    select {
                                        id: "bn-status",
                                        class: "ppl-input",
                                        value: "{status_text}",
                                        onchange: move |event| {
                                            status_pick.set(event.value());
                                            page_no.set(0);
                                        },
                                        option { value: "", "All statuses" }
                                        for status in status_options.clone() {
                                            option { key: "{status}", value: "{status}", "{status}" }
                                        }
                                    }
                                }
                            }
                            if filtered_active {
                                button {
                                    class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                    onclick: move |_| clear_filters.call(()),
                                    "Clear search"
                                }
                            }
                        }
                        p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {found.elections.len()} elections" }
                    }
                    if !found.elections.is_empty() && rows.is_empty() {
                        div { class: "ppl-empty",
                            p { class: "ppl-empty-title", "No elections match" }
                            p { class: "ppl-muted", "Try a different search or clear the filters." }
                            button {
                                class: "ppl-btn ppl-btn-ghost",
                                onclick: move |_| clear_filters.call(()),
                                "Clear search"
                            }
                        }
                    }
                    div { class: "ppl-rows",
                        for row in rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if want.as_ref() == Some(&row.id) { "ppl-row ppl-row-active" } else { "ppl-row" },
                                aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| pick_now.call(row.id.clone()),
                                span {
                                    span { class: "ppl-row-title", "{row.title}" }
                                    span { class: "ppl-row-sub", "{row.sub}" }
                                }
                                span { class: "ppl-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    {pager(filtered_total, page_now, prev_page, next_page)}
                    if found.can_write && benefit_purchase_allows(found.purchase.as_ref(), true) {
                        div { class: "ppl-form",
                            p { class: "ppl-label ppl-section-label", "Enroll" }
                            div { class: "ppl-fields",
                                div { class: "ppl-field",
                                    label { class: "ppl-label", r#for: "bn-enroll-plan", "Plan" }
                                    select {
                                        id: "bn-enroll-plan",
                                        class: "ppl-input",
                                        value: "{enroll_form.plan_id}",
                                        onchange: move |event| enroll_plan_pick.set(event.value()),
                                        option { value: "", "Choose a published plan" }
                                        for plan in found.plans.clone() {
                                            if plan.status == "published" {
                                                option { key: "{plan.id}", value: "{plan.id}", "{plan.name}" }
                                            }
                                        }
                                    }
                                }
                                div { class: "ppl-field",
                                    label { class: "ppl-label", r#for: "bn-enroll-window", "Enrollment window" }
                                    select {
                                        id: "bn-enroll-window",
                                        class: "ppl-input",
                                        value: "{enroll_form.window_id}",
                                        onchange: move |event| enroll_window_pick.set(event.value()),
                                        option { value: "", "Choose an open window" }
                                        for window in found.windows.clone() {
                                            if window.status == "open" {
                                                option { key: "{window.id}", value: "{window.id}", "{window.name}" }
                                            }
                                        }
                                    }
                                }
                            }
                            div { class: "ppl-rows",
                                for item in found.dependents.clone() {
                                    if item.status == "verified" {
                                        label { key: "{item.id}", class: "ppl-row ppl-row-static",
                                            input {
                                                r#type: "checkbox",
                                                checked: enroll_deps_now.contains(&item.id),
                                                onchange: move |_| {
                                                    let mut picked_deps = enroll_deps.read().clone();
                                                    if picked_deps.contains(&item.id) {
                                                        picked_deps.retain(|seen| seen != &item.id);
                                                    } else {
                                                        picked_deps.push(item.id.clone());
                                                    }
                                                    enroll_deps.set(picked_deps);
                                                },
                                            }
                                            span { "{item.name} · {item.relationship}" }
                                        }
                                    }
                                }
                            }
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn",
                                    disabled: enrolling,
                                    onclick: move |_| enroll_now.call(()),
                                    "Enroll"
                                }
                            }
                            if !enroll_note.is_empty() {
                                p { class: "ppl-error", role: "alert", "{enroll_note}" }
                            }
                            if let Some(done) = &enrolled {
                                p { class: "ppl-muted", aria_live: "polite", "Enrolled — {done.id} ({done.status}, version {done.version})" }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    onclick: move |_| retry_list.call(()),
                                    "Reload benefits"
                                }
                            }
                            if let Some(error) = &enroll_call_error {
                                {fail_block(error, retry_enroll)}
                            }
                        }
                    }
                }
                section { class: "ppl-card", aria_label: "Dependents",
                    h2 { class: "ppl-h2", "Dependents" }
                    if found.dependents.is_empty() {
                        p { class: "ppl-muted", "No dependents yet." }
                    }
                    div { class: "ppl-rows",
                        for item in found.dependents.clone() {
                            div { key: "{item.id}",
                                span { class: "ppl-row ppl-row-static",
                                    span {
                                        span { class: "ppl-row-title", "{dependent_row(&item).title}" }
                                        span { class: "ppl-row-sub", "{dependent_row(&item).sub}" }
                                    }
                                    span { class: "ppl-row-amount", "{dependent_row(&item).amount}" }
                                }
                                div { class: "ppl-form-actions",
                                    for action in dependent_actions(found, &item) {
                                        { let item_id = item.id.clone();
                                          rsx! { button {
                                            key: "{action}",
                                            class: "ppl-btn ppl-btn-ghost",
                                            disabled: act_busy,
                                            onclick: move |_| act_record_now.call(("dependent".to_owned(), item_id.clone(), action.to_owned())),
                                            "{benefit_action_label(action)}"
                                          } } }
                                    }
                                }
                            }
                        }
                    }
                    if found.can_write && benefit_purchase_allows(found.purchase.as_ref(), true) {
                        div { class: "ppl-form",
                            p { class: "ppl-label ppl-section-label", "Add dependent" }
                            div { class: "ppl-fields",
                                div { class: "ppl-field",
                                    label { class: "ppl-label", r#for: "bn-dep-name", "Name" }
                                    input {
                                        id: "bn-dep-name",
                                        class: "ppl-input",
                                        value: "{dep_name_text}",
                                        oninput: move |event| dep_name.set(event.value()),
                                    }
                                }
                                div { class: "ppl-field",
                                    label { class: "ppl-label", r#for: "bn-dep-rel", "Relationship" }
                                    input {
                                        id: "bn-dep-rel",
                                        class: "ppl-input",
                                        value: "{dep_rel_text}",
                                        oninput: move |event| dep_rel.set(event.value()),
                                    }
                                }
                                div { class: "ppl-field",
                                    label { class: "ppl-label", r#for: "bn-dep-birth", "Birth date" }
                                    input {
                                        id: "bn-dep-birth",
                                        class: "ppl-input",
                                        r#type: "date",
                                        value: "{dep_birth_text}",
                                        oninput: move |event| dep_birth.set(event.value()),
                                    }
                                }
                            }
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn",
                                    disabled: dep_creating,
                                    onclick: move |_| dep_now.call(()),
                                    "Add dependent"
                                }
                            }
                            if !dep_note.is_empty() {
                                p { class: "ppl-error", role: "alert", "{dep_note}" }
                            }
                            if let Some(done) = &dep_created {
                                p { class: "ppl-muted", aria_live: "polite", "Added dependent — {done.id} ({done.status}, version {done.version})" }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    onclick: move |_| retry_list.call(()),
                                    "Reload benefits"
                                }
                            }
                            if let Some(error) = &dep_call_error {
                                {fail_block(error, retry_dep)}
                            }
                        }
                    }
                }
            }
            if want.is_some() {
                section { class: "ppl-card ppl-detail", aria_label: "Benefit election record",
                    div { class: "ppl-detail-head",
                        h2 { class: "ppl-h2", "Benefit election" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| close_now.call(()),
                            "Close"
                        }
                    }
                    if detail_waiting {
                        p { class: "ppl-muted", "Loading…" }
                    }
                    if let Some(error) = &detail_error {
                        {fail_block(error, retry_detail)}
                    }
                    if let Some(found) = &detail_ready {
                        {benefit_detail_view(found)}
                        div { class: "ppl-form-actions",
                            for action in election_actions(found) {
                                button {
                                    key: "{action}",
                                    class: "ppl-btn ppl-btn-ghost",
                                    disabled: act_busy,
                                    onclick: move |_| act_election_now.call(action.to_owned()),
                                    "{benefit_action_label(action)}"
                                }
                            }
                        }
                        if let Some(done) = &act_done {
                            if done.id == found.election.id {
                                p { class: "ppl-muted", aria_live: "polite", "Updated — {done.status} (version {done.version})" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BenefitsList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    benefits_browser(port, holding_slug, "Benefits", false)
}

#[allow(non_snake_case)]
pub fn MyBenefitsList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    benefits_browser(port, holding_slug, "My benefits", true)
}

#[allow(non_snake_case)]
pub fn BenefitRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_benefit_detail(&want).await }
    });
    let mut act_reason = use_signal(String::new);
    let mut act_provider = use_signal(String::new);
    let mut act_held = use_signal(|| None::<BenefitCommandDraft>);
    let mut act_error = use_signal(String::new);
    let second = port.clone();
    let act = use_resource(move || {
        let p = second.clone();
        async move {
            match act_held.read().clone() {
                Some(draft) => {
                    let result = p.command_benefit(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let act_held_now = act_held.read().clone();
    let got_act = act.read();
    let act_paired = (*got_act).clone().flatten();
    let act_result = match (&act_paired, &act_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let act_done = match &act_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let act_call_error = match &act_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let act_busy = act_held_now.is_some() && act_result.is_none();
    let act_note = act_error.read().clone();
    let act_reason_text = act_reason.read().clone();
    let act_provider_text = act_provider.read().clone();
    let detail_now = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let act_election_now = {
        let detail_snap = detail_now.clone();
        let want_now = id.clone();
        let act_res = act;
        Callback::new(move |action: String| {
            if act_held.read().is_some() && (*act_res.read()).is_none() {
                return;
            }
            act_error.set(String::new());
            let Some(found) = detail_snap.clone() else {
                return;
            };
            let reason_now = act_reason.read().clone();
            let provider_now = act_provider.read().clone();
            let held_now = act_held.read().clone();
            match plan_benefit_election_action(
                &held_now,
                &found,
                &want_now,
                &action,
                &reason_now,
                &provider_now,
            ) {
                Some(draft) => {
                    act_held.set(Some(draft));
                    let mut r = act_res;
                    r.restart();
                }
                None => {
                    act_error.set(
                        "Review the reason and reload this election before acting.".to_owned(),
                    );
                }
            }
        })
    };
    let retry_act = Callback::new(move |_: ()| {
        let mut r = act;
        r.restart();
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Benefit election", &holding_slug)}
            section { class: "ppl-card", aria_label: "Benefit election record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(found) => {
                        if !selected_benefit(found, &id) {
                            rsx! { p { class: "ppl-muted", "Loading…" } }
                        } else {
                            rsx! {
                                {benefit_detail_view(found)}
                                div { class: "ppl-fields",
                                    div { class: "ppl-field",
                                        label { class: "ppl-label", r#for: "bn-rec-reason", "Reason" }
                                        input {
                                            id: "bn-rec-reason",
                                            class: "ppl-input",
                                            value: "{act_reason_text}",
                                            oninput: move |event| act_reason.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-field",
                                        label { class: "ppl-label", r#for: "bn-rec-provider", "Provider reference" }
                                        input {
                                            id: "bn-rec-provider",
                                            class: "ppl-input",
                                            value: "{act_provider_text}",
                                            oninput: move |event| act_provider.set(event.value()),
                                        }
                                    }
                                }
                                div { class: "ppl-form-actions",
                                    for action in election_actions(found) {
                                        button {
                                            key: "{action}",
                                            class: "ppl-btn ppl-btn-ghost",
                                            disabled: act_busy,
                                            onclick: move |_| act_election_now.call(action.to_owned()),
                                            "{benefit_action_label(action)}"
                                        }
                                    }
                                }
                                if !act_note.is_empty() {
                                    p { class: "ppl-error", role: "alert", "{act_note}" }
                                }
                                if let Some(done) = &act_done {
                                    p { class: "ppl-muted", aria_live: "polite", "Updated — {done.status} (version {done.version})" }
                                    button {
                                        class: "ppl-btn ppl-btn-ghost",
                                        onclick: move |_| retry.call(()),
                                        "Reload election"
                                    }
                                }
                                if let Some(error) = &act_call_error {
                                    {fail_block(error, retry_act)}
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn org_item_row(item: &OrgDraftItem) -> Row {
    let mut parts = vec![item.kind.clone()];
    if let Some(v) = &item.position_id {
        parts.push(format!("position {v}"));
    }
    if let Some(v) = &item.department_id {
        parts.push(format!("department {v}"));
    }
    if let Some(v) = &item.level_id {
        parts.push(format!("level {v}"));
    }
    if let Some(v) = &item.branch_id {
        parts.push(format!("branch {v}"));
    }
    if let Some(v) = &item.manager_person_id {
        parts.push(format!("manager {v}"));
    }
    if let Some(v) = &item.reports_to_position_id {
        parts.push(format!("reports to {v}"));
    }
    if item.parked {
        parts.push("parked".to_owned());
    }
    Row {
        id: format!("{}:{}", item.kind, item.id),
        title: item.id.clone(),
        sub: parts.join(" · "),
        amount: if item.parked { "parked" } else { "placed" }.to_owned(),
    }
}

pub fn org_item_rows(draft: &OrgDraft) -> Vec<Row> {
    draft.definition.items.iter().map(org_item_row).collect()
}

pub fn org_request_row(req: &OrgDraftRequest) -> Row {
    Row {
        id: req.id.clone(),
        title: req.state.clone(),
        sub: req.item_keys.join(", "),
        amount: req.change_id.clone().unwrap_or_default(),
    }
}

pub fn org_request_rows(view: &OrgDraftView) -> Vec<Row> {
    view.requests.iter().map(org_request_row).collect()
}

pub fn org_recent_row(recent: &OrgRecentDraft) -> Row {
    Row {
        id: recent.id.clone(),
        title: recent.id.clone(),
        sub: format!("{} items", recent.count),
        amount: recent.updated_at.to_string(),
    }
}

pub fn org_recent_rows(view: &OrgDraftView) -> Vec<Row> {
    view.recent.iter().map(org_recent_row).collect()
}

pub fn selected_org_draft(draft: &OrgDraft, id: &str) -> bool {
    draft.id == id
}

pub fn can_edit_org_draft(draft: &OrgDraft) -> bool {
    draft.state == "draft" && draft.version >= 1 && !draft.id.trim().is_empty()
}

pub fn can_continue_org_draft(draft: &OrgDraft) -> bool {
    draft.state == "submitted" && draft.version >= 1 && !draft.id.trim().is_empty()
}

pub fn can_submit_org_draft(draft: &OrgDraft, preview: &OrgDraftPreview) -> bool {
    can_edit_org_draft(draft)
        && preview.ready
        && !preview.token.trim().is_empty()
        && preview.version == draft.version
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrgDraftForm {
    pub reason: String,
    pub timezone: String,
}

impl OrgDraftForm {
    pub fn error(&self) -> Option<String> {
        if self.reason.chars().count() > 1000 {
            return Some("Reason is too long.".to_owned());
        }
        let zone = self.timezone.trim();
        if !zone.is_empty() && (zone.chars().count() > 80 || zone.contains(' ')) {
            return Some("Use a valid timezone.".to_owned());
        }
        None
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn definition_from(&self, draft: &OrgDraft) -> crate::port::OrgDraftDefinition {
        let mut definition = draft.definition.clone();
        if !self.reason.trim().is_empty() {
            definition.reason = self.reason.clone();
        }
        if !self.timezone.trim().is_empty() {
            definition.timezone = self.timezone.trim().to_owned();
        }
        definition
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftSaveDraft {
    pub req: OrgDraftSave,
    pub key: String,
}

pub fn plan_org_draft_save(
    current: &Option<OrgDraftSaveDraft>,
    draft: &OrgDraft,
    form: &OrgDraftForm,
    action: &str,
    asked_id: &str,
) -> Option<OrgDraftSaveDraft> {
    if draft.id != asked_id || !can_edit_org_draft(draft) || !form.ok() {
        return None;
    }
    if !ORG_DRAFT_SAVE_ACTIONS.contains(&action) {
        return None;
    }
    let definition = form.definition_from(draft);
    if !org_definition_ok(&definition) {
        return None;
    }
    let req = OrgDraftSave {
        id: draft.id.clone(),
        expected_version: draft.version,
        definition,
        action: action.to_owned(),
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-org-draft-save")?;
    Some(OrgDraftSaveDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftSubmitDraft {
    pub req: OrgDraftSubmit,
    pub key: String,
}

pub fn plan_org_draft_submit(
    current: &Option<OrgDraftSubmitDraft>,
    draft: &OrgDraft,
    preview: &OrgDraftPreview,
    asked_id: &str,
) -> Option<OrgDraftSubmitDraft> {
    if draft.id != asked_id || !can_submit_org_draft(draft, preview) {
        return None;
    }
    let req = OrgDraftSubmit {
        id: draft.id.clone(),
        expected_version: draft.version,
        preview_token: preview.token.clone(),
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-org-draft-submit")?;
    Some(OrgDraftSubmitDraft { req, key })
}

pub fn plan_org_draft_preview(draft: &OrgDraft, asked_id: &str) -> Option<OrgDraftPreviewRequest> {
    if draft.id != asked_id || !can_edit_org_draft(draft) {
        return None;
    }
    Some(OrgDraftPreviewRequest {
        id: draft.id.clone(),
        expected_version: draft.version,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftContinueDraft {
    pub req: OrgDraftContinue,
    pub key: String,
}

pub fn plan_org_draft_continue(
    current: &Option<OrgDraftContinueDraft>,
    draft: &OrgDraft,
    asked_id: &str,
) -> Option<OrgDraftContinueDraft> {
    if draft.id != asked_id || !can_continue_org_draft(draft) {
        return None;
    }
    let req = OrgDraftContinue {
        id: draft.id.clone(),
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-org-draft-continue")?;
    Some(OrgDraftContinueDraft { req, key })
}

pub fn org_preview_note(preview: &OrgDraftPreview) -> String {
    if preview.ready {
        "Ready to submit.".to_owned()
    } else if preview.blockers.is_empty() {
        "Not ready.".to_owned()
    } else {
        preview.blockers.join(" ")
    }
}

fn org_draft_detail(draft: &OrgDraft) -> Element {
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Draft" } dd { "{draft.id}" } }
            div { class: "ppl-field", dt { "State" } dd { "{draft.state}" } }
            div { class: "ppl-field", dt { "Version" } dd { "{draft.version}" } }
            div { class: "ppl-field", dt { "Reason" } dd { "{draft.definition.reason}" } }
            div { class: "ppl-field", dt { "Timezone" } dd { "{draft.definition.timezone}" } }
            div { class: "ppl-field", dt { "Items" } dd { "{draft.definition.items.len()}" } }
        }
        div { class: "ppl-rows",
            for row in org_item_rows(draft) {
                div { key: "{row.id}", class: "ppl-row",
                    span {
                        span { class: "ppl-row-title", "{row.title}" }
                        span { class: "ppl-row-sub", "{row.sub}" }
                    }
                    span { class: "ppl-row-amount", "{row.amount}" }
                }
            }
        }
    }
}

pub fn plan_org_open(current: &Option<String>) -> Option<String> {
    if let Some(held) = current {
        if key_ok(held) {
            return Some(held.clone());
        }
    }
    mint_key_for("people-org-open")
}

#[allow(non_snake_case)]
pub fn OrgDraftList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move {
            let key = mint_key_for("people-org-read").unwrap_or_default();
            p.get_org_draft(&key).await
        }
    });
    let mut open_held = use_signal(|| None::<String>);
    let mut open_error = use_signal(String::new);
    let second = port.clone();
    let opened = use_resource(move || {
        let p = second.clone();
        async move {
            match open_held.read().clone() {
                Some(key) => {
                    let result = p.open_org_draft(&key).await;
                    Some((key, result))
                }
                None => None,
            }
        }
    });
    let got = loaded.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let open_held_now = open_held.read().clone();
    let got_open = opened.read();
    let open_paired = (*got_open).clone().flatten();
    let open_result = match (&open_paired, &open_held_now) {
        (Some((key, result)), Some(held)) if key == held => Some(result.clone()),
        _ => None,
    };
    let open_busy = open_held_now.is_some() && open_result.is_none();
    let open_note = open_error.read().clone();
    let open_now = {
        let opened_res = opened;
        Callback::new(move |_: ()| {
            if open_held.read().is_some() && (*opened_res.read()).is_none() {
                return;
            }
            open_error.set(String::new());
            let held_now = open_held.read().clone();
            match plan_org_open(&held_now) {
                Some(key) => {
                    open_held.set(Some(key));
                    let mut r = opened_res;
                    r.restart();
                }
                None => {
                    open_error.set("Organization drafts are unavailable right now.".to_owned());
                }
            }
        })
    };
    let retry_open = Callback::new(move |_: ()| {
        let mut r = opened;
        r.restart();
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Organization drafts", &holding_slug)}
            section { class: "ppl-card", aria_label: "Organization drafts",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(workspace) => rsx! {
                        if let Some(draft) = &workspace.draft {
                            {org_draft_detail(draft)}
                        } else {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No active draft" }
                                p { class: "ppl-muted", "Open a draft to arrange organization changes." }
                            }
                        }
                        if !open_note.is_empty() {
                            p { class: "ppl-error", role: "alert", "{open_note}" }
                        }
                        if workspace.draft.is_none() {
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn",
                                    disabled: open_busy,
                                    onclick: move |_| open_now.call(()),
                                    "Open draft"
                                }
                            }
                        }
                        if let Some(_done) = match &open_result {
                            Some(Ok(done)) => Some(done.clone()),
                            _ => None,
                        } {
                            p { class: "ppl-muted", aria_live: "polite", "Draft opened." }
                            button {
                                class: "ppl-btn ppl-btn-ghost",
                                onclick: move |_| retry.call(()),
                                "Reload drafts"
                            }
                        }
                        if let Some(error) = match &open_result {
                            Some(Err(error)) => Some(error.clone()),
                            _ => None,
                        } {
                            {fail_block(&error, retry_open)}
                        }
                        if !workspace.requests.is_empty() {
                            h2 { class: "ppl-h2", "Change requests" }
                            div { class: "ppl-rows",
                                for row in org_request_rows(workspace) {
                                    div { key: "{row.id}", class: "ppl-row",
                                        span {
                                            span { class: "ppl-row-title", "{row.title}" }
                                            span { class: "ppl-row-sub", "{row.sub}" }
                                        }
                                        span { class: "ppl-row-amount", "{row.amount}" }
                                    }
                                }
                            }
                        }
                        if !workspace.recent.is_empty() {
                            h2 { class: "ppl-h2", "Submitted drafts" }
                            div { class: "ppl-rows",
                                for row in org_recent_rows(workspace) {
                                    div { key: "{row.id}", class: "ppl-row",
                                        span {
                                            span { class: "ppl-row-title", "{row.title}" }
                                            span { class: "ppl-row-sub", "{row.sub}" }
                                        }
                                        span { class: "ppl-row-amount", "{row.amount}" }
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn OrgDraftRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let key = mint_key_for("people-org-read").unwrap_or_default();
            p.get_org_draft_by_id(&want, &key).await
        }
    });
    let mut reason_text = use_signal(String::new);
    let mut tz_text = use_signal(String::new);
    let mut save_held = use_signal(|| None::<OrgDraftSaveDraft>);
    let mut save_error = use_signal(String::new);
    let second = port.clone();
    let saved = use_resource(move || {
        let p = second.clone();
        async move {
            match save_held.read().clone() {
                Some(draft) => {
                    let result = p.save_org_draft(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut preview_held = use_signal(|| None::<(OrgDraftPreviewRequest, String)>);
    let third = port.clone();
    let previewed = use_resource(move || {
        let p = third.clone();
        async move {
            match preview_held.read().clone() {
                Some((req, key)) => {
                    let result = p.preview_org_draft(&req, &key).await;
                    Some(((req, key), result))
                }
                None => None,
            }
        }
    });
    let mut submit_held = use_signal(|| None::<OrgDraftSubmitDraft>);
    let mut submit_error = use_signal(String::new);
    let fourth = port.clone();
    let submitted = use_resource(move || {
        let p = fourth.clone();
        async move {
            match submit_held.read().clone() {
                Some(draft) => {
                    let result = p.submit_org_draft(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut continue_held = use_signal(|| None::<OrgDraftContinueDraft>);
    let mut continue_error = use_signal(String::new);
    let fifth = port.clone();
    let continued = use_resource(move || {
        let p = fifth.clone();
        async move {
            match continue_held.read().clone() {
                Some(draft) => {
                    let result = p.continue_org_draft(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let detail_now = match view((*got).as_ref()) {
        View::Ready(workspace) => workspace.draft.clone(),
        _ => None,
    };
    let save_held_now = save_held.read().clone();
    let got_save = saved.read();
    let save_paired = (*got_save).clone().flatten();
    let save_result = match (&save_paired, &save_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let saving = save_held_now.is_some() && save_result.is_none();
    let save_note = save_error.read().clone();
    let preview_held_now = preview_held.read().clone();
    let got_preview = previewed.read();
    let preview_paired = (*got_preview).clone().flatten();
    let preview_result = match (&preview_paired, &preview_held_now) {
        (Some((held, result)), Some(held_now)) if held == held_now => Some(result.clone()),
        _ => None,
    };
    let previewing = preview_held_now.is_some() && preview_result.is_none();
    let preview_done = match &preview_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let preview_error = match &preview_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let submit_held_now = submit_held.read().clone();
    let got_submit = submitted.read();
    let submit_paired = (*got_submit).clone().flatten();
    let submit_result = match (&submit_paired, &submit_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let submitting = submit_held_now.is_some() && submit_result.is_none();
    let submit_note = submit_error.read().clone();
    let continue_held_now = continue_held.read().clone();
    let got_continue = continued.read();
    let continue_paired = (*got_continue).clone().flatten();
    let continue_result = match (&continue_paired, &continue_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let continuing = continue_held_now.is_some() && continue_result.is_none();
    let continue_note = continue_error.read().clone();
    let reason_now = reason_text.read().clone();
    let tz_now = tz_text.read().clone();
    let form_now = OrgDraftForm {
        reason: reason_now.clone(),
        timezone: tz_now.clone(),
    };
    let save_now = {
        let draft_now = detail_now.clone();
        let want_now = id.clone();
        let form_val = form_now.clone();
        let saved_res = saved;
        Callback::new(move |action: String| {
            if save_held.read().is_some() && (*saved_res.read()).is_none() {
                return;
            }
            save_error.set(String::new());
            let Some(draft_val) = draft_now.clone() else {
                return;
            };
            let held_now = save_held.read().clone();
            match plan_org_draft_save(&held_now, &draft_val, &form_val, &action, &want_now) {
                Some(draft) => {
                    save_held.set(Some(draft));
                    let mut r = saved_res;
                    r.restart();
                }
                None => {
                    save_error.set("Reload this draft before saving.".to_owned());
                }
            }
        })
    };
    let preview_now = {
        let draft_now = detail_now.clone();
        let want_now = id.clone();
        let previewed_res = previewed;
        Callback::new(move |_: ()| {
            if preview_held.read().is_some() && (*previewed_res.read()).is_none() {
                return;
            }
            let Some(draft_val) = draft_now.clone() else {
                return;
            };
            let Some(req) = plan_org_draft_preview(&draft_val, &want_now) else {
                return;
            };
            let Some(key) = mint_key_for("people-org-preview") else {
                return;
            };
            preview_held.set(Some((req, key)));
            let mut r = previewed_res;
            r.restart();
        })
    };
    let submit_now = {
        let draft_now = detail_now.clone();
        let want_now = id.clone();
        let preview_val = preview_done.clone();
        let submitted_res = submitted;
        Callback::new(move |_: ()| {
            if submit_held.read().is_some() && (*submitted_res.read()).is_none() {
                return;
            }
            submit_error.set(String::new());
            let (Some(draft_val), Some(preview_val)) = (draft_now.clone(), preview_val.clone())
            else {
                return;
            };
            let held_now = submit_held.read().clone();
            match plan_org_draft_submit(&held_now, &draft_val, &preview_val, &want_now) {
                Some(draft) => {
                    submit_held.set(Some(draft));
                    let mut r = submitted_res;
                    r.restart();
                }
                None => {
                    submit_error.set("Preview this draft before submitting.".to_owned());
                }
            }
        })
    };
    let continue_now = {
        let draft_now = detail_now.clone();
        let want_now = id.clone();
        let continued_res = continued;
        Callback::new(move |_: ()| {
            if continue_held.read().is_some() && (*continued_res.read()).is_none() {
                return;
            }
            continue_error.set(String::new());
            let Some(draft_val) = draft_now.clone() else {
                return;
            };
            let held_now = continue_held.read().clone();
            match plan_org_draft_continue(&held_now, &draft_val, &want_now) {
                Some(draft) => {
                    continue_held.set(Some(draft));
                    let mut r = continued_res;
                    r.restart();
                }
                None => {
                    continue_error.set("Only submitted drafts can be continued.".to_owned());
                }
            }
        })
    };
    let retry_saved = Callback::new(move |_: ()| {
        let mut r = saved;
        r.restart();
    });
    let retry_preview = Callback::new(move |_: ()| {
        let mut r = previewed;
        r.restart();
    });
    let retry_submitted = Callback::new(move |_: ()| {
        let mut r = submitted;
        r.restart();
    });
    let retry_continued = Callback::new(move |_: ()| {
        let mut r = continued;
        r.restart();
    });
    let save_done = match &save_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let save_call_error = match &save_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let submit_done = match &submit_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let submit_call_error = match &submit_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let continue_done = match &continue_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let continue_call_error = match &continue_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Organization draft", &holding_slug)}
            section { class: "ppl-card", aria_label: "Organization draft record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(workspace) => {
                        if let Some(draft) = &workspace.draft {
                            if !selected_org_draft(draft, &id) {
                                rsx! { p { class: "ppl-muted", "Loading…" } }
                            } else {
                                rsx! {
                                    {org_draft_detail(draft)}
                                    if can_edit_org_draft(draft) {
                                        div { class: "ppl-filters",
                                            div { class: "ppl-filter",
                                                label { class: "ppl-label", r#for: "ppl-org-reason", "Reason" }
                                                input {
                                                    id: "ppl-org-reason",
                                                    class: "ppl-input",
                                                    r#type: "text",
                                                    value: "{reason_now}",
                                                    oninput: move |event| reason_text.set(event.value()),
                                                }
                                            }
                                            div { class: "ppl-filter",
                                                label { class: "ppl-label", r#for: "ppl-org-zone", "Timezone" }
                                                input {
                                                    id: "ppl-org-zone",
                                                    class: "ppl-input",
                                                    r#type: "text",
                                                    value: "{tz_now}",
                                                    placeholder: "{draft.definition.timezone}",
                                                    oninput: move |event| tz_text.set(event.value()),
                                                }
                                            }
                                        }
                                        if !save_note.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{save_note}" }
                                        }
                                        div { class: "ppl-form-actions",
                                            button {
                                                class: "ppl-btn",
                                                disabled: saving,
                                                onclick: move |_| save_now.call("save".to_owned()),
                                                "Save draft"
                                            }
                                            button {
                                                class: "ppl-btn ppl-btn-ghost",
                                                disabled: saving,
                                                onclick: move |_| save_now.call("rebase".to_owned()),
                                                "Rebase draft"
                                            }
                                            button {
                                                class: "ppl-btn ppl-btn-ghost",
                                                disabled: saving,
                                                onclick: move |_| save_now.call("discard".to_owned()),
                                                "Discard draft"
                                            }
                                            button {
                                                class: "ppl-btn ppl-btn-ghost",
                                                disabled: previewing,
                                                onclick: move |_| preview_now.call(()),
                                                "Preview draft"
                                            }
                                        }
                                    }
                                    if let Some(done) = &preview_done {
                                        p { class: "ppl-muted", aria_live: "polite", "{org_preview_note(done)}" }
                                    }
                                    if let Some(error) = &preview_error {
                                        {fail_block(error, retry_preview)}
                                    }
                                    if preview_done.as_ref().is_some_and(|p| can_submit_org_draft(draft, p)) {
                                        if !submit_note.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{submit_note}" }
                                        }
                                        div { class: "ppl-form-actions",
                                            button {
                                                class: "ppl-btn",
                                                disabled: submitting,
                                                onclick: move |_| submit_now.call(()),
                                                "Submit draft"
                                            }
                                        }
                                    }
                                    if can_continue_org_draft(draft) {
                                        if !continue_note.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{continue_note}" }
                                        }
                                        div { class: "ppl-form-actions",
                                            button {
                                                class: "ppl-btn",
                                                disabled: continuing,
                                                onclick: move |_| continue_now.call(()),
                                                "Continue draft"
                                            }
                                        }
                                    }
                                    if let Some(done) = &save_done {
                                        p { class: "ppl-muted", aria_live: "polite", "Saved — {done.draft.state} (version {done.draft.version})" }
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            onclick: move |_| retry.call(()),
                                            "Reload draft"
                                        }
                                    }
                                    if let Some(error) = &save_call_error {
                                        {fail_block(error, retry_saved)}
                                    }
                                    if let Some(done) = &submit_done {
                                        p { class: "ppl-muted", aria_live: "polite", "Submitted — {done.state} (version {done.version})" }
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            onclick: move |_| retry.call(()),
                                            "Reload draft"
                                        }
                                    }
                                    if let Some(error) = &submit_call_error {
                                        {fail_block(error, retry_submitted)}
                                    }
                                    if let Some(done) = &continue_done {
                                        p { class: "ppl-muted", aria_live: "polite", "Continued — new draft {done.draft.id} (version {done.draft.version})" }
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            onclick: move |_| retry.call(()),
                                            "Reload draft"
                                        }
                                    }
                                    if let Some(error) = &continue_call_error {
                                        {fail_block(error, retry_continued)}
                                    }
                                }
                            }
                        } else {
                            not_found("Organization draft not found")
                        }
                    },
                }
            }
        }
    }
}

pub fn org_move_row(m: &OrgMove) -> Row {
    Row {
        id: m.id.clone(),
        title: m.position_id.clone(),
        sub: join_bits(&[
            &m.status,
            &m.definition.target_kind,
            &m.definition.target_id,
        ]),
        amount: format!("v{}", m.version),
    }
}

pub fn org_move_rows(moves: &[OrgMove]) -> Vec<Row> {
    moves.iter().map(org_move_row).collect()
}

pub fn org_move_statuses_of(moves: &[OrgMove]) -> Vec<String> {
    distinct(moves.iter().map(|m| m.status.clone()))
}

pub fn filter_org_moves(moves: &[OrgMove], query: &str, status: &str) -> Vec<OrgMove> {
    let needle = query.trim().to_lowercase();
    let status = status.trim();
    moves
        .iter()
        .filter(|m| status.is_empty() || m.status.eq_ignore_ascii_case(status))
        .filter(|m| {
            needle.is_empty()
                || [
                    m.id.as_str(),
                    m.position_id.as_str(),
                    m.status.as_str(),
                    m.definition.target_kind.as_str(),
                    m.definition.target_id.as_str(),
                    m.definition.reason.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_org_move(m: &OrgMove, id: &str) -> bool {
    m.id == id
}

pub fn can_cancel_org_move(m: &OrgMove) -> bool {
    m.status == "scheduled" && m.version >= 1 && !m.id.trim().is_empty()
}

pub fn can_submit_org_move(input: &OrgMoveInput, preview: &OrgMovePreview) -> bool {
    preview.ready
        && preview.blockers.is_empty()
        && !preview.preview_token.trim().is_empty()
        && preview.expires_at >= 1
        && preview.effective_at == input.effective_at
        && preview.timezone == input.timezone
}

pub fn org_move_preview_note(preview: &OrgMovePreview) -> String {
    if preview.ready {
        "Ready to submit.".to_owned()
    } else if preview.blockers.is_empty() {
        "Not ready.".to_owned()
    } else {
        preview.blockers.join(" ")
    }
}

fn positive_text(value: &str) -> Option<i64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    value.parse::<i64>().ok().filter(|number| *number >= 1)
}

fn id_text_ok(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty() && value.chars().count() <= 180
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrgMoveForm {
    pub position_id: String,
    pub expected_version: String,
    pub target_kind: String,
    pub target_id: String,
    pub effective_at: String,
    pub timezone: String,
    pub reports_to_position_id: String,
    pub manager_assignments: String,
    pub reason: String,
}

impl OrgMoveForm {
    pub fn new() -> Self {
        Self {
            target_kind: "level".to_owned(),
            timezone: "Asia/Bangkok".to_owned(),
            ..Self::default()
        }
    }

    fn assignments(&self) -> Option<Vec<OrgMoveManager>> {
        let text = self.manager_assignments.trim();
        if text.is_empty() {
            return Some(Vec::new());
        }
        let mut out: Vec<OrgMoveManager> = Vec::new();
        for part in text.split(';') {
            let part = part.trim();
            let (engagement, manager) = part.split_once(':')?;
            if !id_text_ok(engagement) {
                return None;
            }
            let engagement = engagement.trim().to_owned();
            if out.iter().any(|item| item.engagement_id == engagement) {
                return None;
            }
            let manager = manager.trim();
            let manager_person_id = if manager.is_empty() {
                None
            } else if id_text_ok(manager) {
                Some(manager.to_owned())
            } else {
                return None;
            };
            out.push(OrgMoveManager {
                engagement_id: engagement,
                manager_person_id,
            });
        }
        Some(out)
    }

    pub fn error(&self) -> Option<String> {
        if !id_text_ok(&self.position_id) {
            return Some("Choose a valid position.".to_owned());
        }
        if positive_text(&self.expected_version).is_none() {
            return Some("Reload the position before moving it.".to_owned());
        }
        if !matches!(self.target_kind.trim(), "department" | "level") {
            return Some("Choose a department or level target.".to_owned());
        }
        if !id_text_ok(&self.target_id) {
            return Some("Choose a valid move target.".to_owned());
        }
        if positive_text(&self.effective_at).is_none() {
            return Some("Choose an effective time for this move.".to_owned());
        }
        let zone = self.timezone.trim();
        if zone.is_empty() || zone.chars().count() > 80 || zone.contains(' ') {
            return Some("Use a valid timezone.".to_owned());
        }
        let reports = self.reports_to_position_id.trim();
        if !reports.is_empty() && !id_text_ok(reports) {
            return Some("Choose a valid reporting position.".to_owned());
        }
        if self.assignments().is_none() {
            return Some("Review the manager assignments for this move.".to_owned());
        }
        if !(3..=1000).contains(&self.reason.trim().chars().count()) {
            return Some("Enter a reason between 3 and 1000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self) -> OrgMoveInput {
        let reports = self.reports_to_position_id.trim().to_owned();
        OrgMoveInput {
            position_id: self.position_id.trim().to_owned(),
            expected_version: positive_text(&self.expected_version).unwrap_or(0),
            target_kind: self.target_kind.trim().to_owned(),
            target_id: self.target_id.trim().to_owned(),
            effective_at: positive_text(&self.effective_at).unwrap_or(0),
            timezone: self.timezone.trim().to_owned(),
            manager_assignments: self.assignments().unwrap_or_default(),
            reports_to_position_id: if reports.is_empty() {
                None
            } else {
                Some(Some(reports))
            },
            reason: self.reason.trim().to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMoveSubmitDraft {
    pub req: OrgMoveSubmit,
    pub key: String,
}

pub fn plan_org_move_preview(form: &OrgMoveForm) -> Option<OrgMoveInput> {
    if !form.ok() {
        return None;
    }
    Some(form.request())
}

pub fn plan_org_move_submit(
    current: &Option<OrgMoveSubmitDraft>,
    input: &OrgMoveInput,
    preview: &OrgMovePreview,
) -> Option<OrgMoveSubmitDraft> {
    if !can_submit_org_move(input, preview) {
        return None;
    }
    let req = OrgMoveSubmit {
        input: input.clone(),
        preview_token: preview.preview_token.clone(),
        expires_at: preview.expires_at,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-org-move-submit")?;
    Some(OrgMoveSubmitDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMoveCancelDraft {
    pub req: OrgMoveCancel,
    pub key: String,
}

pub fn plan_org_move_cancel(
    current: &Option<OrgMoveCancelDraft>,
    m: &OrgMove,
    asked_id: &str,
) -> Option<OrgMoveCancelDraft> {
    if m.id != asked_id || !can_cancel_org_move(m) {
        return None;
    }
    let req = OrgMoveCancel {
        id: m.id.clone(),
        expected_version: m.version,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-org-move-cancel")?;
    Some(OrgMoveCancelDraft { req, key })
}

fn placement_text(placement: &crate::port::OrgMovePlacement) -> String {
    join_bits(&[
        placement.branch_id.as_deref().unwrap_or(""),
        placement.department_id.as_deref().unwrap_or(""),
        placement.level_id.as_deref().unwrap_or(""),
        placement.manager_person_id.as_deref().unwrap_or(""),
    ])
}

fn org_move_preview_view(preview: &OrgMovePreview) -> Element {
    let changes = &preview.policy_changes;
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Preview" } dd { "{org_move_preview_note(preview)}" } }
            div { class: "ppl-field", dt { "Affected people" } dd { "{preview.affected_count}" } }
            div { class: "ppl-field", dt { "Effective at" } dd { "{preview.effective_at}" } }
            div { class: "ppl-field", dt { "Before" } dd { "{placement_text(&preview.before)}" } }
            div { class: "ppl-field", dt { "After" } dd { "{placement_text(&preview.after)}" } }
            div { class: "ppl-field", dt { "Policy changes" } dd { "added {changes.added.len()} · removed {changes.removed.len()} · retained {changes.retained.len()}" } }
        }
        if !preview.people.is_empty() {
            div { class: "ppl-rows",
                for person in preview.people.clone() {
                    div { key: "{person.engagement_id}", class: "ppl-row",
                        span {
                            span { class: "ppl-row-title", "{person.name}" }
                            span { class: "ppl-row-sub", "{placement_text(&person.before)} → {placement_text(&person.after)}" }
                        }
                        span { class: "ppl-row-amount", "{person.leave_note}" }
                    }
                }
            }
        }
    }
}

fn org_move_detail(m: &OrgMove) -> Element {
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Move" } dd { "{m.id}" } }
            div { class: "ppl-field", dt { "Position" } dd { "{m.position_id}" } }
            div { class: "ppl-field", dt { "Status" } dd { "{m.status}" } }
            div { class: "ppl-field", dt { "Version" } dd { "{m.version}" } }
            div { class: "ppl-field", dt { "Target" } dd { "{m.definition.target_kind} {m.definition.target_id}" } }
            div { class: "ppl-field", dt { "Effective at" } dd { "{m.effective_at}" } }
            div { class: "ppl-field", dt { "Timezone" } dd { "{m.definition.timezone}" } }
            div { class: "ppl-field", dt { "Reason" } dd { "{m.definition.reason}" } }
            div { class: "ppl-field", dt { "Affected people" } dd { "{m.preview.affected_count}" } }
            div { class: "ppl-field", dt { "Created by" } dd { "{m.created_by}" } }
        }
        if let Some(error) = &m.last_error {
            if !error.is_empty() {
                p { class: "ppl-error", role: "alert", "{error}" }
            }
        }
        {org_move_preview_view(&m.preview)}
    }
}

#[allow(non_snake_case)]
pub fn OrgMoveList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move { p.list_org_moves().await }
    });
    let mut query = use_signal(String::new);
    let mut status_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let mut pos_text = use_signal(String::new);
    let mut ver_text = use_signal(String::new);
    let mut kind_pick = use_signal(|| "level".to_owned());
    let mut target_text = use_signal(String::new);
    let mut eff_text = use_signal(String::new);
    let mut tz_text = use_signal(|| "Asia/Bangkok".to_owned());
    let mut reports_text = use_signal(String::new);
    let mut managers_text = use_signal(String::new);
    let mut reason_text = use_signal(String::new);
    let mut preview_held = use_signal(|| None::<OrgMoveInput>);
    let mut preview_note = use_signal(String::new);
    let second = port.clone();
    let previewed = use_resource(move || {
        let p = second.clone();
        async move {
            match preview_held.read().clone() {
                Some(input) => {
                    let result = p.preview_org_move(&input).await;
                    Some((input, result))
                }
                None => None,
            }
        }
    });
    let mut submit_held = use_signal(|| None::<OrgMoveSubmitDraft>);
    let mut submit_note = use_signal(String::new);
    let third = port.clone();
    let submitted = use_resource(move || {
        let p = third.clone();
        async move {
            match submit_held.read().clone() {
                Some(draft) => {
                    let result = p.submit_org_move(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = loaded.read();
    let moves_now = match view((*got).as_ref()) {
        View::Ready(moves) => moves.clone(),
        _ => Vec::new(),
    };
    let total = moves_now.len();
    let query_text = query.read().clone();
    let status_text = status_pick.read().clone();
    let filtered = filter_org_moves(&moves_now, &query_text, &status_text);
    let filtered_total = filtered.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let rows = page_slice(&org_move_rows(&filtered), page_now);
    let status_options = org_move_statuses_of(&moves_now);
    let filtered_active = !query_text.trim().is_empty() || !status_text.trim().is_empty();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        status_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let form_now = OrgMoveForm {
        position_id: pos_text.read().clone(),
        expected_version: ver_text.read().clone(),
        target_kind: kind_pick.read().clone(),
        target_id: target_text.read().clone(),
        effective_at: eff_text.read().clone(),
        timezone: tz_text.read().clone(),
        reports_to_position_id: reports_text.read().clone(),
        manager_assignments: managers_text.read().clone(),
        reason: reason_text.read().clone(),
    };
    let preview_held_now = preview_held.read().clone();
    let got_preview = previewed.read();
    let preview_paired = (*got_preview).clone().flatten();
    let preview_result = match (&preview_paired, &preview_held_now) {
        (Some((input, result)), Some(held)) if input == held => Some(result.clone()),
        _ => None,
    };
    let previewing = preview_held_now.is_some() && preview_result.is_none();
    let preview_done = match &preview_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let preview_error = match &preview_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let preview_call_note = preview_note.read().clone();
    let submit_held_now = submit_held.read().clone();
    let got_submit = submitted.read();
    let submit_paired = (*got_submit).clone().flatten();
    let submit_result = match (&submit_paired, &submit_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let submitting = submit_held_now.is_some() && submit_result.is_none();
    let submit_done = match &submit_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let submit_error = match &submit_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let submit_call_note = submit_note.read().clone();
    let preview_now = {
        let form_val = form_now.clone();
        let previewed_res = previewed;
        Callback::new(move |_: ()| {
            if preview_held.read().is_some() && (*previewed_res.read()).is_none() {
                return;
            }
            preview_note.set(String::new());
            match plan_org_move_preview(&form_val) {
                Some(input) => {
                    submit_held.set(None);
                    preview_held.set(Some(input));
                    let mut r = previewed_res;
                    r.restart();
                }
                None => {
                    preview_note.set(
                        form_val
                            .error()
                            .unwrap_or_else(|| "Review this move and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_now = {
        let input_val = preview_held_now.clone();
        let preview_val = preview_done.clone();
        let submitted_res = submitted;
        Callback::new(move |_: ()| {
            if submit_held.read().is_some() && (*submitted_res.read()).is_none() {
                return;
            }
            submit_note.set(String::new());
            let (Some(input_val), Some(preview_val)) = (input_val.clone(), preview_val.clone())
            else {
                return;
            };
            let held_now = submit_held.read().clone();
            match plan_org_move_submit(&held_now, &input_val, &preview_val) {
                Some(draft) => {
                    submit_held.set(Some(draft));
                    let mut r = submitted_res;
                    r.restart();
                }
                None => {
                    submit_note.set("Preview this move before submitting.".to_owned());
                }
            }
        })
    };
    let retry_preview = Callback::new(move |_: ()| {
        let mut r = previewed;
        r.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut r = submitted;
        r.restart();
    });
    let can_submit_now = match (&preview_held_now, &preview_done) {
        (Some(input), Some(preview)) => can_submit_org_move(input, preview),
        _ => false,
    };
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Organization position moves", &holding_slug)}
            section { class: "ppl-card", aria_label: "New position move",
                h2 { class: "ppl-h2", "Preview a position move" }
                div { class: "ppl-fields",
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-move-pos", "Position" }
                        input {
                            id: "ppl-move-pos",
                            class: "ppl-input",
                            value: "{form_now.position_id}",
                            oninput: move |event| pos_text.set(event.value()),
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-move-ver", "Expected version" }
                        input {
                            id: "ppl-move-ver",
                            class: "ppl-input",
                            r#type: "number",
                            min: "1",
                            value: "{form_now.expected_version}",
                            oninput: move |event| ver_text.set(event.value()),
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-move-kind", "Target kind" }
                        select {
                            id: "ppl-move-kind",
                            class: "ppl-input",
                            value: "{form_now.target_kind}",
                            onchange: move |event| kind_pick.set(event.value()),
                            option { value: "level", "Level" }
                            option { value: "department", "Department" }
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-move-target", "Target" }
                        input {
                            id: "ppl-move-target",
                            class: "ppl-input",
                            value: "{form_now.target_id}",
                            oninput: move |event| target_text.set(event.value()),
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-move-eff", "Effective time (epoch ms)" }
                        input {
                            id: "ppl-move-eff",
                            class: "ppl-input",
                            r#type: "number",
                            min: "1",
                            value: "{form_now.effective_at}",
                            oninput: move |event| eff_text.set(event.value()),
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-move-zone", "Timezone" }
                        input {
                            id: "ppl-move-zone",
                            class: "ppl-input",
                            value: "{form_now.timezone}",
                            oninput: move |event| tz_text.set(event.value()),
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-move-reports", "Reports to position (optional)" }
                        input {
                            id: "ppl-move-reports",
                            class: "ppl-input",
                            value: "{form_now.reports_to_position_id}",
                            oninput: move |event| reports_text.set(event.value()),
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-move-mgrs", "Manager assignments (optional)" }
                        input {
                            id: "ppl-move-mgrs",
                            class: "ppl-input",
                            placeholder: "engagement:manager; engagement:",
                            value: "{form_now.manager_assignments}",
                            oninput: move |event| managers_text.set(event.value()),
                        }
                    }
                    div { class: "ppl-field",
                        label { class: "ppl-label", r#for: "ppl-move-reason", "Reason" }
                        input {
                            id: "ppl-move-reason",
                            class: "ppl-input",
                            value: "{form_now.reason}",
                            oninput: move |event| reason_text.set(event.value()),
                        }
                    }
                }
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn",
                        disabled: previewing,
                        onclick: move |_| preview_now.call(()),
                        "Preview move"
                    }
                }
                if !preview_call_note.is_empty() {
                    p { class: "ppl-error", role: "alert", "{preview_call_note}" }
                }
                if let Some(error) = &preview_error {
                    {fail_block(error, retry_preview)}
                }
                if let Some(done) = &preview_done {
                    {org_move_preview_view(done)}
                }
                if can_submit_now {
                    if !submit_call_note.is_empty() {
                        p { class: "ppl-error", role: "alert", "{submit_call_note}" }
                    }
                    div { class: "ppl-form-actions",
                        button {
                            class: "ppl-btn",
                            disabled: submitting,
                            onclick: move |_| submit_now.call(()),
                            "Submit move"
                        }
                    }
                }
                if let Some(done) = &submit_done {
                    p { class: "ppl-muted", aria_live: "polite", "Scheduled position move {done.id} — {done.status} (version {done.version})" }
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        onclick: move |_| retry_list.call(()),
                        "Reload moves"
                    }
                }
                if let Some(error) = &submit_error {
                    {fail_block(error, retry_submit)}
                }
            }
            section { class: "ppl-card", aria_label: "Organization position moves",
                h2 { class: "ppl-h2", "Position moves" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_list),
                    View::Ready(_) => rsx! {
                        if total > 0 {
                            div { class: "ppl-filters", role: "search",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-move-search", "Search position moves" }
                                    input {
                                        id: "ppl-move-search",
                                        class: "ppl-input",
                                        r#type: "search",
                                        placeholder: "Position, target, state or reason",
                                        value: "{query_text}",
                                        oninput: move |event| {
                                            query.set(event.value());
                                            page_no.set(0);
                                        },
                                    }
                                }
                                if status_options.len() > 1 {
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-move-state", "State" }
                                        select {
                                            id: "ppl-move-state",
                                            class: "ppl-input",
                                            value: "{status_text}",
                                            onchange: move |event| {
                                                status_pick.set(event.value());
                                                page_no.set(0);
                                            },
                                            option { value: "", "All states" }
                                            for state in status_options.clone() {
                                                option { key: "{state}", value: "{state}", "{state}" }
                                            }
                                        }
                                    }
                                }
                                if filtered_active {
                                    button {
                                        class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                        onclick: move |_| clear_filters.call(()),
                                        "Clear search"
                                    }
                                }
                            }
                            p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} position moves" }
                        }
                        if total == 0 {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No position moves yet" }
                                p { class: "ppl-muted", "Scheduled position moves will appear here as soon as they arrive." }
                            }
                        }
                        if total > 0 && rows.is_empty() {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No position moves match" }
                                p { class: "ppl-muted", "Try a different search or clear the filters." }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    onclick: move |_| clear_filters.call(()),
                                    "Clear search"
                                }
                            }
                        }
                        div { class: "ppl-rows",
                            for row in rows.clone() {
                                div { key: "{row.id}", class: "ppl-row",
                                    span {
                                        span { class: "ppl-row-title", "{row.title}" }
                                        span { class: "ppl-row-sub", "{row.sub}" }
                                    }
                                    span { class: "ppl-row-amount", "{row.amount}" }
                                }
                            }
                        }
                        {pager(filtered_total, page_now, prev_page, next_page)}
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn OrgMoveRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_org_move(&want).await }
    });
    let mut cancel_held = use_signal(|| None::<OrgMoveCancelDraft>);
    let mut cancel_note = use_signal(String::new);
    let second = port.clone();
    let cancelled = use_resource(move || {
        let p = second.clone();
        async move {
            match cancel_held.read().clone() {
                Some(draft) => {
                    let result = p.cancel_org_move(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let detail_now = match view((*got).as_ref()) {
        View::Ready(Some(m)) => Some(m.clone()),
        _ => None,
    };
    let cancel_held_now = cancel_held.read().clone();
    let got_cancel = cancelled.read();
    let cancel_paired = (*got_cancel).clone().flatten();
    let cancel_result = match (&cancel_paired, &cancel_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let cancelling = cancel_held_now.is_some() && cancel_result.is_none();
    let cancel_done = match &cancel_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let cancel_error = match &cancel_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let cancel_call_note = cancel_note.read().clone();
    let cancel_now = {
        let move_now = detail_now.clone();
        let want_now = id.clone();
        let cancelled_res = cancelled;
        Callback::new(move |_: ()| {
            if cancel_held.read().is_some() && (*cancelled_res.read()).is_none() {
                return;
            }
            cancel_note.set(String::new());
            let Some(move_val) = move_now.clone() else {
                return;
            };
            let held_now = cancel_held.read().clone();
            match plan_org_move_cancel(&held_now, &move_val, &want_now) {
                Some(draft) => {
                    cancel_held.set(Some(draft));
                    let mut r = cancelled_res;
                    r.restart();
                }
                None => {
                    cancel_note.set("Only a scheduled move can be cancelled.".to_owned());
                }
            }
        })
    };
    let retry_cancel = Callback::new(move |_: ()| {
        let mut r = cancelled;
        r.restart();
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Organization position move", &holding_slug)}
            section { class: "ppl-card", aria_label: "Organization position move record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(m)) => {
                        if !selected_org_move(m, &id) {
                            rsx! { p { class: "ppl-muted", "Loading…" } }
                        } else {
                            rsx! {
                                {org_move_detail(m)}
                                if can_cancel_org_move(m) {
                                    if !cancel_call_note.is_empty() {
                                        p { class: "ppl-error", role: "alert", "{cancel_call_note}" }
                                    }
                                    div { class: "ppl-form-actions",
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            disabled: cancelling,
                                            onclick: move |_| cancel_now.call(()),
                                            "Cancel move"
                                        }
                                    }
                                }
                                if let Some(done) = &cancel_done {
                                    p { class: "ppl-muted", aria_live: "polite", "Cancelled — {done.status} (version {done.version})" }
                                    button {
                                        class: "ppl-btn ppl-btn-ghost",
                                        onclick: move |_| retry.call(()),
                                        "Reload move"
                                    }
                                }
                                if let Some(error) = &cancel_error {
                                    {fail_block(error, retry_cancel)}
                                }
                            }
                        }
                    }
                    View::Ready(None) => not_found("Organization position move not found"),
                }
            }
        }
    }
}

pub fn roster_purchase_allows(purchase: Option<&RosterPurchase>, new_work: bool) -> bool {
    match purchase {
        None => true,
        Some(controls) => {
            if new_work {
                controls.new_work
            } else {
                controls.settle_existing
            }
        }
    }
}

pub fn roster_purchase_note(data: &RosterData) -> Option<String> {
    let controls = data.purchase.as_ref()?;
    if controls.new_work {
        None
    } else if controls.settle_existing {
        Some(
            "New roster work is unavailable under the current package. Existing roster work can still be settled."
                .to_owned(),
        )
    } else {
        Some(
            "Existing roster history remains available. This package is read only for rosters."
                .to_owned(),
        )
    }
}

pub fn can_manage_roster(data: &RosterData) -> bool {
    data.can_manage && roster_purchase_allows(data.purchase.as_ref(), true)
}

pub fn can_publish_roster(data: &RosterData) -> bool {
    can_manage_roster(data)
        && data
            .week
            .as_ref()
            .is_some_and(|week| week.state == "draft" && week.version >= 1)
}

pub fn can_cancel_roster_shift(data: &RosterData, shift: &RosterShift) -> bool {
    data.can_manage
        && roster_purchase_allows(data.purchase.as_ref(), false)
        && shift.state == "active"
        && shift.version >= 1
        && !shift.id.trim().is_empty()
}

pub fn can_create_roster_request(data: &RosterData) -> bool {
    data.self_roster_required
        && data.self_person_id.is_some()
        && roster_purchase_allows(data.purchase.as_ref(), true)
}

pub fn can_decide_roster(data: &RosterData, request: &RosterRequest, decision: &str) -> bool {
    ROSTER_DECISIONS.contains(&decision)
        && request.version >= 1
        && !request.id.trim().is_empty()
        && roster_purchase_allows(data.purchase.as_ref(), false)
        && request
            .permitted_actions
            .iter()
            .any(|action| action == decision)
}

pub fn roster_decide_actions(request: &RosterRequest) -> Vec<String> {
    request
        .permitted_actions
        .iter()
        .filter(|action| ROSTER_DECISIONS.contains(&action.as_str()))
        .cloned()
        .collect()
}

pub fn shifts_of_week(data: &RosterData, week_id: &str) -> Vec<RosterShift> {
    data.shifts
        .iter()
        .filter(|shift| shift.week_id == week_id)
        .cloned()
        .collect()
}

pub fn roster_shift_states_of(shifts: &[RosterShift]) -> Vec<String> {
    distinct(shifts.iter().map(|shift| shift.state.clone()))
}

pub fn filter_roster_shifts(shifts: &[RosterShift], query: &str, state: &str) -> Vec<RosterShift> {
    let needle = query.trim().to_lowercase();
    let state = state.trim();
    shifts
        .iter()
        .filter(|shift| state.is_empty() || shift.state.eq_ignore_ascii_case(state))
        .filter(|shift| {
            needle.is_empty()
                || [
                    shift.id.as_str(),
                    shift.name.as_str(),
                    shift.local_date.as_str(),
                    shift.week_id.as_str(),
                    shift.state.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn roster_shift_row(shift: &RosterShift, assignments: &[RosterAssignment]) -> Row {
    let assigned: Vec<&str> = assignments
        .iter()
        .filter(|a| a.shift_id == shift.id && a.state == "assigned")
        .map(|a| {
            if a.person_name.trim().is_empty() {
                a.person_id.as_str()
            } else {
                a.person_name.as_str()
            }
        })
        .collect();
    Row {
        id: shift.id.clone(),
        title: shift.name.clone(),
        sub: join_bits(&[
            &shift.local_date,
            &shift.start_time,
            &shift.end_time,
            &shift.state,
            &assigned.join(", "),
        ]),
        amount: format!("{}/{}", assigned.len(), shift.capacity),
    }
}

pub fn roster_shift_rows(shifts: &[RosterShift], assignments: &[RosterAssignment]) -> Vec<Row> {
    shifts
        .iter()
        .map(|s| roster_shift_row(s, assignments))
        .collect()
}

pub fn roster_request_row(request: &RosterRequest) -> Row {
    Row {
        id: request.id.clone(),
        title: join_bits(&[&request.kind, &request.state]),
        sub: join_bits(&[
            &request.requester_name,
            &request.target_shift_id,
            &request.reason,
        ]),
        amount: request.permitted_actions.join(" "),
    }
}

pub fn roster_request_rows(requests: &[RosterRequest]) -> Vec<Row> {
    requests.iter().map(roster_request_row).collect()
}

pub fn roster_template_rows(templates: &[RosterTemplate]) -> Vec<Row> {
    templates
        .iter()
        .map(|t| Row {
            id: t.id.clone(),
            title: t.name.clone(),
            sub: join_bits(&[&t.start_time, &t.end_time]),
            amount: format!("{}", t.capacity),
        })
        .collect()
}

fn roster_name_form_ok(value: &str) -> bool {
    (1..=80).contains(&value.trim().chars().count())
}

fn roster_capacity_text(value: &str) -> Option<i64> {
    positive_text(value).filter(|n| *n <= 100)
}

fn roster_opt_text(value: &str) -> Option<String> {
    let value = value.trim().to_owned();
    if value.is_empty() { None } else { Some(value) }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RosterTemplateForm {
    pub department_id: String,
    pub id: String,
    pub expected_version: String,
    pub name: String,
    pub start_time: String,
    pub end_time: String,
    pub capacity: String,
    pub active: String,
}

impl RosterTemplateForm {
    pub fn new() -> Self {
        Self {
            active: "true".to_owned(),
            ..Self::default()
        }
    }

    pub fn error(&self) -> Option<String> {
        if !id_text_ok(&self.department_id) {
            return Some("Choose a valid department.".to_owned());
        }
        if !self.id.trim().is_empty() && !id_text_ok(&self.id) {
            return Some("Choose a valid template.".to_owned());
        }
        if !self.expected_version.trim().is_empty()
            && positive_text(&self.expected_version).is_none()
        {
            return Some("Reload the template before saving it.".to_owned());
        }
        if !roster_name_form_ok(&self.name) {
            return Some("Enter a template name up to 80 characters.".to_owned());
        }
        if !clock_ok(self.start_time.trim()) || !clock_ok(self.end_time.trim()) {
            return Some("Set start and end times as HH:MM.".to_owned());
        }
        if roster_capacity_text(&self.capacity).is_none() {
            return Some("Set a capacity between 1 and 100.".to_owned());
        }
        if !matches!(self.active.trim(), "true" | "false") {
            return Some("Choose whether the template is active.".to_owned());
        }
        None
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self) -> RosterCommand {
        RosterCommand {
            action: "template.save".to_owned(),
            department_id: roster_opt_text(&self.department_id),
            id: roster_opt_text(&self.id),
            expected_version: positive_text(&self.expected_version),
            name: roster_opt_text(&self.name),
            start_time: roster_opt_text(&self.start_time),
            end_time: roster_opt_text(&self.end_time),
            capacity: roster_capacity_text(&self.capacity),
            active: Some(self.active.trim() == "true"),
            ..RosterCommand::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RosterWeekForm {
    pub department_id: String,
    pub week_start: String,
    pub timezone: String,
    pub copy_week_id: String,
}

impl RosterWeekForm {
    pub fn new() -> Self {
        Self {
            timezone: "Asia/Bangkok".to_owned(),
            ..Self::default()
        }
    }

    pub fn error(&self) -> Option<String> {
        if !id_text_ok(&self.department_id) {
            return Some("Choose a valid department.".to_owned());
        }
        if !valid_monday(self.week_start.trim()) {
            return Some("Choose a valid Monday.".to_owned());
        }
        let zone = self.timezone.trim();
        if zone.chars().count() > 80 || zone.contains(' ') {
            return Some("Use a valid timezone.".to_owned());
        }
        if !self.copy_week_id.trim().is_empty() && !id_text_ok(&self.copy_week_id) {
            return Some("Choose a valid week to copy.".to_owned());
        }
        None
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self) -> RosterCommand {
        RosterCommand {
            action: "week.create".to_owned(),
            department_id: roster_opt_text(&self.department_id),
            week_start: roster_opt_text(&self.week_start),
            timezone: roster_opt_text(&self.timezone),
            copy_week_id: roster_opt_text(&self.copy_week_id),
            ..RosterCommand::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RosterShiftForm {
    pub week_id: String,
    pub expected_version: String,
    pub id: String,
    pub template_id: String,
    pub date: String,
    pub name: String,
    pub start_time: String,
    pub end_time: String,
    pub capacity: String,
    pub person_ids: String,
    pub reason: String,
}

impl RosterShiftForm {
    pub fn persons(&self) -> Option<Vec<String>> {
        let text = self.person_ids.trim();
        if text.is_empty() {
            return Some(Vec::new());
        }
        let mut out: Vec<String> = Vec::new();
        for part in text.split(',') {
            let part = part.trim();
            if !id_text_ok(part) || out.iter().any(|seen| seen == part) {
                return None;
            }
            out.push(part.to_owned());
        }
        Some(out)
    }

    pub fn error(&self) -> Option<String> {
        if !id_text_ok(&self.week_id) {
            return Some("Choose a valid roster week.".to_owned());
        }
        if positive_text(&self.expected_version).is_none() {
            return Some("Reload the roster week before saving.".to_owned());
        }
        if !self.id.trim().is_empty() && !id_text_ok(&self.id) {
            return Some("Choose a valid shift.".to_owned());
        }
        if !self.template_id.trim().is_empty() && !id_text_ok(&self.template_id) {
            return Some("Choose a valid template.".to_owned());
        }
        if !valid_date(self.date.trim()) {
            return Some("Choose the shift date.".to_owned());
        }
        if !roster_name_form_ok(&self.name) {
            return Some("Enter a shift name up to 80 characters.".to_owned());
        }
        if !clock_ok(self.start_time.trim()) || !clock_ok(self.end_time.trim()) {
            return Some("Set start and end times as HH:MM.".to_owned());
        }
        let capacity = match roster_capacity_text(&self.capacity) {
            Some(capacity) => capacity,
            None => return Some("Set a capacity between 1 and 100.".to_owned()),
        };
        match self.persons() {
            Some(persons) if persons.len() as i64 <= capacity && persons.len() <= 100 => {}
            _ => {
                return Some(
                    "Assign each staff member once, within the shift capacity.".to_owned(),
                );
            }
        }
        if self.reason.trim().chars().count() > 1000 {
            return Some("Keep the reason up to 1000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self) -> RosterCommand {
        RosterCommand {
            action: "shift.save".to_owned(),
            id: roster_opt_text(&self.id),
            expected_version: positive_text(&self.expected_version),
            name: roster_opt_text(&self.name),
            start_time: roster_opt_text(&self.start_time),
            end_time: roster_opt_text(&self.end_time),
            capacity: roster_capacity_text(&self.capacity),
            week_id: roster_opt_text(&self.week_id),
            template_id: roster_opt_text(&self.template_id),
            date: roster_opt_text(&self.date),
            person_ids: self.persons().unwrap_or_default(),
            reason: roster_opt_text(&self.reason),
            ..RosterCommand::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RosterRequestForm {
    pub kind: String,
    pub source_assignment_id: String,
    pub target_shift_id: String,
    pub target_assignment_id: String,
    pub reason: String,
}

impl RosterRequestForm {
    pub fn new() -> Self {
        Self {
            kind: "extra".to_owned(),
            ..Self::default()
        }
    }

    pub fn error(&self) -> Option<String> {
        let kind = self.kind.trim();
        if !ROSTER_REQUEST_KINDS.contains(&kind) {
            return Some("Choose a valid roster request kind.".to_owned());
        }
        if !id_text_ok(&self.target_shift_id) {
            return Some("Choose a valid target shift.".to_owned());
        }
        if !self.source_assignment_id.trim().is_empty() && !id_text_ok(&self.source_assignment_id) {
            return Some("Choose your assignment on the source shift.".to_owned());
        }
        if !self.target_assignment_id.trim().is_empty() && !id_text_ok(&self.target_assignment_id) {
            return Some("Choose the coworker assignment to swap into.".to_owned());
        }
        if kind == "extra" && !self.source_assignment_id.trim().is_empty() {
            return Some("An extra shift request has no source assignment.".to_owned());
        }
        if kind != "extra" && self.source_assignment_id.trim().is_empty() {
            return Some("Choose your assignment on the source shift.".to_owned());
        }
        if kind == "swap" && self.target_assignment_id.trim().is_empty() {
            return Some("Choose the coworker assignment to swap into.".to_owned());
        }
        if !(3..=1000).contains(&self.reason.trim().chars().count()) {
            return Some("Enter a reason between 3 and 1000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self) -> RosterCommand {
        RosterCommand {
            action: "request.create".to_owned(),
            kind: roster_opt_text(&self.kind),
            source_assignment_id: roster_opt_text(&self.source_assignment_id),
            target_shift_id: roster_opt_text(&self.target_shift_id),
            target_assignment_id: roster_opt_text(&self.target_assignment_id),
            reason: roster_opt_text(&self.reason),
            ..RosterCommand::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterCommandDraft {
    pub req: RosterCommand,
    pub key: String,
}

pub fn plan_roster_command(
    current: &Option<RosterCommandDraft>,
    req: RosterCommand,
) -> Option<RosterCommandDraft> {
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-roster-cmd")?;
    Some(RosterCommandDraft { req, key })
}

pub fn plan_roster_template(
    current: &Option<RosterCommandDraft>,
    form: &RosterTemplateForm,
    data: &RosterData,
) -> Option<RosterCommandDraft> {
    if !can_manage_roster(data) || !form.ok() {
        return None;
    }
    plan_roster_command(current, form.request())
}

pub fn plan_roster_week_create(
    current: &Option<RosterCommandDraft>,
    form: &RosterWeekForm,
    data: &RosterData,
) -> Option<RosterCommandDraft> {
    if !can_manage_roster(data) || !form.ok() {
        return None;
    }
    plan_roster_command(current, form.request())
}

pub fn plan_roster_week_publish(
    current: &Option<RosterCommandDraft>,
    data: &RosterData,
) -> Option<RosterCommandDraft> {
    if !can_publish_roster(data) {
        return None;
    }
    let week = data.week.as_ref()?;
    plan_roster_command(
        current,
        RosterCommand {
            action: "week.publish".to_owned(),
            id: Some(week.id.clone()),
            expected_version: Some(week.version),
            ..RosterCommand::default()
        },
    )
}

pub fn plan_roster_shift_save(
    current: &Option<RosterCommandDraft>,
    form: &RosterShiftForm,
    data: &RosterData,
) -> Option<RosterCommandDraft> {
    if !can_manage_roster(data) || !form.ok() {
        return None;
    }
    plan_roster_command(current, form.request())
}

pub fn plan_roster_shift_cancel(
    current: &Option<RosterCommandDraft>,
    data: &RosterData,
    shift: &RosterShift,
    reason: &str,
) -> Option<RosterCommandDraft> {
    if !can_cancel_roster_shift(data, shift) {
        return None;
    }
    let reason = reason.trim();
    if reason.chars().count() > 1000 {
        return None;
    }
    if data
        .week
        .as_ref()
        .is_some_and(|week| week.state == "published")
        && reason.chars().count() < 3
    {
        return None;
    }
    plan_roster_command(
        current,
        RosterCommand {
            action: "shift.cancel".to_owned(),
            id: Some(shift.id.clone()),
            expected_version: Some(shift.version),
            reason: roster_opt_text(reason),
            ..RosterCommand::default()
        },
    )
}

pub fn plan_roster_request_create(
    current: &Option<RosterCommandDraft>,
    form: &RosterRequestForm,
    data: &RosterData,
) -> Option<RosterCommandDraft> {
    if !can_create_roster_request(data) || !form.ok() {
        return None;
    }
    plan_roster_command(current, form.request())
}

pub fn plan_roster_request_decide(
    current: &Option<RosterCommandDraft>,
    data: &RosterData,
    request: &RosterRequest,
    decision: &str,
    reason: &str,
) -> Option<RosterCommandDraft> {
    if !can_decide_roster(data, request, decision) {
        return None;
    }
    let reason = reason.trim();
    if reason.chars().count() > 1000 {
        return None;
    }
    if decision == "reject" && reason.chars().count() < 3 {
        return None;
    }
    plan_roster_command(
        current,
        RosterCommand {
            action: "request.decide".to_owned(),
            id: Some(request.id.clone()),
            expected_version: Some(request.version),
            decision: Some(decision.to_owned()),
            reason: roster_opt_text(reason),
            ..RosterCommand::default()
        },
    )
}

fn roster_decision_label(decision: &str) -> String {
    match decision {
        "accept" => "Accept".to_owned(),
        "approve" => "Approve".to_owned(),
        "reject" => "Reject".to_owned(),
        "withdraw" => "Withdraw".to_owned(),
        other => other.to_owned(),
    }
}

fn roster_text_field(
    label: &str,
    id: &str,
    value: &str,
    kind: &str,
    hint: &str,
    on: Callback<String>,
) -> Element {
    rsx! {
        div { class: "ppl-field",
            label { class: "ppl-label", r#for: "{id}", "{label}" }
            input {
                id: "{id}",
                class: "ppl-input",
                r#type: "{kind}",
                placeholder: "{hint}",
                value: "{value}",
                oninput: move |event| on.call(event.value()),
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RosterList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let mut query_held = use_signal(|| Some((String::new(), String::new())));
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move {
            match query_held.read().clone() {
                Some((department, week)) => Some(p.get_roster(&department, &week).await),
                None => None,
            }
        }
    });
    let mut dept_text = use_signal(String::new);
    let mut week_text = use_signal(String::new);
    let mut cmd_held = use_signal(|| None::<RosterCommandDraft>);
    let mut cmd_note = use_signal(String::new);
    let second = port.clone();
    let commanded = use_resource(move || {
        let p = second.clone();
        async move {
            match cmd_held.read().clone() {
                Some(draft) => {
                    let result = p.command_roster(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut search_text = use_signal(String::new);
    let mut state_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let mut t_dept = use_signal(String::new);
    let mut t_id = use_signal(String::new);
    let mut t_ver = use_signal(String::new);
    let mut t_name = use_signal(String::new);
    let mut t_start = use_signal(String::new);
    let mut t_end = use_signal(String::new);
    let mut t_cap = use_signal(String::new);
    let mut t_active = use_signal(|| "true".to_owned());
    let mut w_dept = use_signal(String::new);
    let mut w_start = use_signal(String::new);
    let mut w_zone = use_signal(|| "Asia/Bangkok".to_owned());
    let mut w_copy = use_signal(String::new);
    let mut s_week = use_signal(String::new);
    let mut s_ver = use_signal(String::new);
    let mut s_id = use_signal(String::new);
    let mut s_template = use_signal(String::new);
    let mut s_date = use_signal(String::new);
    let mut s_name = use_signal(String::new);
    let mut s_start = use_signal(String::new);
    let mut s_end = use_signal(String::new);
    let mut s_cap = use_signal(String::new);
    let mut s_persons = use_signal(String::new);
    let mut s_reason = use_signal(String::new);
    let mut cancel_reason = use_signal(String::new);
    let mut decide_reason = use_signal(String::new);
    let mut r_kind = use_signal(|| "extra".to_owned());
    let mut r_source = use_signal(String::new);
    let mut r_target_shift = use_signal(String::new);
    let mut r_target_assign = use_signal(String::new);
    let mut r_reason = use_signal(String::new);
    let got = loaded.read();
    let paired = (*got).clone().flatten();
    let loading = paired.is_none();
    let data_now: Option<RosterData> = match &paired {
        Some(Ok(data)) => Some(data.clone()),
        _ => None,
    };
    let load_error: Option<PeopleError> = match &paired {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let cmd_held_now = cmd_held.read().clone();
    let got_cmd = commanded.read();
    let cmd_paired = (*got_cmd).clone().flatten();
    let cmd_result = match (&cmd_paired, &cmd_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let cmd_busy = cmd_held_now.is_some() && cmd_result.is_none();
    let cmd_done = match &cmd_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let cmd_error = match &cmd_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let cmd_note_now = cmd_note.read().clone();
    let dept_default = data_now
        .as_ref()
        .and_then(|data| data.department_id.clone())
        .unwrap_or_default();
    let week_default: Option<RosterWeek> = data_now.as_ref().and_then(|data| data.week.clone());
    let week_id_default = week_default
        .as_ref()
        .map(|week| week.id.clone())
        .unwrap_or_default();
    let week_ver_default = week_default
        .as_ref()
        .map(|week| week.version.to_string())
        .unwrap_or_default();
    let week_start_default = data_now
        .as_ref()
        .map(|data| data.week_start.clone())
        .unwrap_or_default();
    let week_shifts: Vec<RosterShift> = match (&data_now, &week_default) {
        (Some(data), Some(week)) => shifts_of_week(data, &week.id),
        _ => Vec::new(),
    };
    let assignments_now: Vec<RosterAssignment> = data_now
        .as_ref()
        .map(|data| data.assignments.clone())
        .unwrap_or_default();
    let query_text = search_text.read().clone();
    let state_text = state_pick.read().clone();
    let filtered_shifts = filter_roster_shifts(&week_shifts, &query_text, &state_text);
    let filtered_total = filtered_shifts.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let shift_page = page_slice(&filtered_shifts, page_now);
    let shift_states = roster_shift_states_of(&week_shifts);
    let shifts_active = !query_text.trim().is_empty() || !state_text.trim().is_empty();
    let template_form = RosterTemplateForm {
        department_id: if t_dept.read().trim().is_empty() {
            dept_default.clone()
        } else {
            t_dept.read().clone()
        },
        id: t_id.read().clone(),
        expected_version: t_ver.read().clone(),
        name: t_name.read().clone(),
        start_time: t_start.read().clone(),
        end_time: t_end.read().clone(),
        capacity: t_cap.read().clone(),
        active: t_active.read().clone(),
    };
    let week_form = RosterWeekForm {
        department_id: if w_dept.read().trim().is_empty() {
            dept_default.clone()
        } else {
            w_dept.read().clone()
        },
        week_start: w_start.read().clone(),
        timezone: w_zone.read().clone(),
        copy_week_id: w_copy.read().clone(),
    };
    let shift_form = RosterShiftForm {
        week_id: if s_week.read().trim().is_empty() {
            week_id_default.clone()
        } else {
            s_week.read().clone()
        },
        expected_version: if s_ver.read().trim().is_empty() {
            week_ver_default.clone()
        } else {
            s_ver.read().clone()
        },
        id: s_id.read().clone(),
        template_id: s_template.read().clone(),
        date: if s_date.read().trim().is_empty() {
            week_start_default.clone()
        } else {
            s_date.read().clone()
        },
        name: s_name.read().clone(),
        start_time: s_start.read().clone(),
        end_time: s_end.read().clone(),
        capacity: s_cap.read().clone(),
        person_ids: s_persons.read().clone(),
        reason: s_reason.read().clone(),
    };
    let request_form = RosterRequestForm {
        kind: r_kind.read().clone(),
        source_assignment_id: r_source.read().clone(),
        target_shift_id: r_target_shift.read().clone(),
        target_assignment_id: r_target_assign.read().clone(),
        reason: r_reason.read().clone(),
    };
    let retry_load = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let retry_commanded = Callback::new(move |_: ()| {
        let mut r = commanded;
        r.restart();
    });
    let load_now = {
        let dept_val = dept_text.read().clone();
        let week_val = week_text.read().clone();
        let loaded_res = loaded;
        Callback::new(move |_: ()| {
            if (*loaded_res.read()).is_none() {
                return;
            }
            cmd_note.set(String::new());
            cmd_held.set(None);
            query_held.set(Some((dept_val.clone(), week_val.clone())));
            let mut r = loaded_res;
            r.restart();
        })
    };
    let submit_template = {
        let form_val = template_form.clone();
        let data_val = data_now.clone();
        let commanded_res = commanded;
        Callback::new(move |_: ()| {
            if cmd_held.read().is_some() && (*commanded_res.read()).is_none() {
                return;
            }
            cmd_note.set(String::new());
            let Some(data_ref) = data_val.as_ref() else {
                cmd_note.set("Load the roster first.".to_owned());
                return;
            };
            let held_now = cmd_held.read().clone();
            match plan_roster_template(&held_now, &form_val, data_ref) {
                Some(draft) => {
                    cmd_held.set(Some(draft));
                    let mut r = commanded_res;
                    r.restart();
                }
                None => {
                    cmd_note.set(form_val.error().unwrap_or_else(|| {
                        "Roster managers cannot save this template.".to_owned()
                    }));
                }
            }
        })
    };
    let submit_week =
        {
            let form_val = week_form.clone();
            let data_val = data_now.clone();
            let commanded_res = commanded;
            Callback::new(move |_: ()| {
                if cmd_held.read().is_some() && (*commanded_res.read()).is_none() {
                    return;
                }
                cmd_note.set(String::new());
                let Some(data_ref) = data_val.as_ref() else {
                    cmd_note.set("Load the roster first.".to_owned());
                    return;
                };
                let held_now = cmd_held.read().clone();
                match plan_roster_week_create(&held_now, &form_val, data_ref) {
                    Some(draft) => {
                        cmd_held.set(Some(draft));
                        let mut r = commanded_res;
                        r.restart();
                    }
                    None => {
                        cmd_note.set(form_val.error().unwrap_or_else(|| {
                            "Roster managers cannot create this week.".to_owned()
                        }));
                    }
                }
            })
        };
    let submit_publish = {
        let data_val = data_now.clone();
        let commanded_res = commanded;
        Callback::new(move |_: ()| {
            if cmd_held.read().is_some() && (*commanded_res.read()).is_none() {
                return;
            }
            cmd_note.set(String::new());
            let Some(data_ref) = data_val.as_ref() else {
                cmd_note.set("Load the roster first.".to_owned());
                return;
            };
            let held_now = cmd_held.read().clone();
            match plan_roster_week_publish(&held_now, data_ref) {
                Some(draft) => {
                    cmd_held.set(Some(draft));
                    let mut r = commanded_res;
                    r.restart();
                }
                None => {
                    cmd_note.set("Only a draft roster week can be published.".to_owned());
                }
            }
        })
    };
    let submit_shift =
        {
            let form_val = shift_form.clone();
            let data_val = data_now.clone();
            let commanded_res = commanded;
            Callback::new(move |_: ()| {
                if cmd_held.read().is_some() && (*commanded_res.read()).is_none() {
                    return;
                }
                cmd_note.set(String::new());
                let Some(data_ref) = data_val.as_ref() else {
                    cmd_note.set("Load the roster first.".to_owned());
                    return;
                };
                let held_now = cmd_held.read().clone();
                match plan_roster_shift_save(&held_now, &form_val, data_ref) {
                    Some(draft) => {
                        cmd_held.set(Some(draft));
                        let mut r = commanded_res;
                        r.restart();
                    }
                    None => {
                        cmd_note.set(form_val.error().unwrap_or_else(|| {
                            "Roster managers cannot save this shift.".to_owned()
                        }));
                    }
                }
            })
        };
    let submit_request = {
        let form_val = request_form.clone();
        let data_val = data_now.clone();
        let commanded_res = commanded;
        Callback::new(move |_: ()| {
            if cmd_held.read().is_some() && (*commanded_res.read()).is_none() {
                return;
            }
            cmd_note.set(String::new());
            let Some(data_ref) = data_val.as_ref() else {
                cmd_note.set("Load the roster first.".to_owned());
                return;
            };
            let held_now = cmd_held.read().clone();
            match plan_roster_request_create(&held_now, &form_val, data_ref) {
                Some(draft) => {
                    cmd_held.set(Some(draft));
                    let mut r = commanded_res;
                    r.restart();
                }
                None => {
                    cmd_note.set(form_val.error().unwrap_or_else(|| {
                        "Your assignment does not allow this request.".to_owned()
                    }));
                }
            }
        })
    };
    let cancel_shift = {
        let data_val = data_now.clone();
        let commanded_res = commanded;
        Callback::new(move |shift_id: String| {
            if cmd_held.read().is_some() && (*commanded_res.read()).is_none() {
                return;
            }
            cmd_note.set(String::new());
            let Some(data_ref) = data_val.as_ref() else {
                cmd_note.set("Load the roster first.".to_owned());
                return;
            };
            let Some(shift) = data_ref.shifts.iter().find(|s| s.id == shift_id) else {
                cmd_note.set("Reload the roster before cancelling a shift.".to_owned());
                return;
            };
            let reason_val = cancel_reason.read().clone();
            let held_now = cmd_held.read().clone();
            match plan_roster_shift_cancel(&held_now, data_ref, shift, &reason_val) {
                Some(draft) => {
                    cmd_held.set(Some(draft));
                    let mut r = commanded_res;
                    r.restart();
                }
                None => {
                    if data_ref
                        .week
                        .as_ref()
                        .is_some_and(|w| w.state == "published")
                        && reason_val.trim().chars().count() < 3
                    {
                        cmd_note.set("Explain the change to this published roster.".to_owned());
                    } else {
                        cmd_note.set("This shift cannot be cancelled.".to_owned());
                    }
                }
            }
        })
    };
    let decide_request = {
        let data_val = data_now.clone();
        let commanded_res = commanded;
        Callback::new(move |(request_id, decision): (String, String)| {
            if cmd_held.read().is_some() && (*commanded_res.read()).is_none() {
                return;
            }
            cmd_note.set(String::new());
            let Some(data_ref) = data_val.as_ref() else {
                cmd_note.set("Load the roster first.".to_owned());
                return;
            };
            let Some(request) = data_ref.requests.iter().find(|r| r.id == request_id) else {
                cmd_note.set("Reload the roster before deciding.".to_owned());
                return;
            };
            let reason_val = decide_reason.read().clone();
            let held_now = cmd_held.read().clone();
            match plan_roster_request_decide(&held_now, data_ref, request, &decision, &reason_val) {
                Some(draft) => {
                    cmd_held.set(Some(draft));
                    let mut r = commanded_res;
                    r.restart();
                }
                None => {
                    if decision == "reject" && reason_val.trim().chars().count() < 3 {
                        cmd_note.set("Give a reason for rejecting the request.".to_owned());
                    } else {
                        cmd_note.set("You cannot decide this request.".to_owned());
                    }
                }
            }
        })
    };
    let clear_shift_filters = Callback::new(move |_: ()| {
        search_text.set(String::new());
        state_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
    });
    let dept_now = dept_text.read().clone();
    let week_now = week_text.read().clone();
    let t_dept_now = t_dept.read().clone();
    let t_id_now = t_id.read().clone();
    let t_ver_now = t_ver.read().clone();
    let t_name_now = t_name.read().clone();
    let t_start_now = t_start.read().clone();
    let t_end_now = t_end.read().clone();
    let t_cap_now = t_cap.read().clone();
    let t_active_now = t_active.read().clone();
    let w_dept_now = w_dept.read().clone();
    let w_start_now = w_start.read().clone();
    let w_zone_now = w_zone.read().clone();
    let w_copy_now = w_copy.read().clone();
    let s_week_now = s_week.read().clone();
    let s_ver_now = s_ver.read().clone();
    let s_id_now = s_id.read().clone();
    let s_template_now = s_template.read().clone();
    let s_date_now = s_date.read().clone();
    let s_name_now = s_name.read().clone();
    let s_start_now = s_start.read().clone();
    let s_end_now = s_end.read().clone();
    let s_cap_now = s_cap.read().clone();
    let s_persons_now = s_persons.read().clone();
    let s_reason_now = s_reason.read().clone();
    let cancel_reason_now = cancel_reason.read().clone();
    let decide_reason_now = decide_reason.read().clone();
    let r_kind_now = r_kind.read().clone();
    let r_source_now = r_source.read().clone();
    let r_target_shift_now = r_target_shift.read().clone();
    let r_target_assign_now = r_target_assign.read().clone();
    let r_reason_now = r_reason.read().clone();
    let template_rows_now: Vec<Row> = data_now
        .as_ref()
        .map(|data| roster_template_rows(&data.templates))
        .unwrap_or_default();
    let cmd_done_text: Option<String> = cmd_done.as_ref().map(|done| match &done.state {
        Some(state) => format!(
            "Roster command completed — {} ({state}, version {})",
            done.id, done.version
        ),
        None => format!(
            "Roster command completed — {} (version {})",
            done.id, done.version
        ),
    });
    let week_state_text = week_default
        .as_ref()
        .map(|week| format!("{} (version {})", week.state, week.version))
        .unwrap_or_default();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Roster", &holding_slug)}
            section { class: "ppl-card", aria_label: "Load roster",
                h2 { class: "ppl-h2", "Roster week" }
                div { class: "ppl-fields",
                    {roster_text_field("Department (optional)", "ppl-roster-dept", &dept_now, "text", "Department id", Callback::new(move |v: String| dept_text.set(v)))}
                    {roster_text_field("Week Monday (optional)", "ppl-roster-week", &week_now, "text", "YYYY-MM-DD", Callback::new(move |v: String| week_text.set(v)))}
                }
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn",
                        disabled: loading,
                        onclick: move |_| load_now.call(()),
                        "Load roster"
                    }
                }
            }
            if loading {
                section { class: "ppl-card", aria_label: "Roster",
                    p { class: "ppl-muted", "Loading…" }
                }
            }
            if let Some(error) = &load_error {
                section { class: "ppl-card", aria_label: "Roster unavailable",
                    {fail_block(error, retry_load)}
                }
            }
            if let Some(data) = &data_now {
                section { class: "ppl-card", aria_label: "Roster summary",
                    dl { class: "ppl-fields",
                        div { class: "ppl-field", dt { "Department" } dd { "{dept_default}" } }
                        div { class: "ppl-field", dt { "Week" } dd { "{data.week_start}" } }
                        div { class: "ppl-field", dt { "Week state" } dd { "{week_state_text}" } }
                        div { class: "ppl-field", dt { "Shifts" } dd { "{week_shifts.len()}" } }
                        div { class: "ppl-field", dt { "Requests" } dd { "{data.requests.len()}" } }
                        div { class: "ppl-field", dt { "Access" } dd {
                            if data.can_manage {
                                "Roster manager"
                            } else if data.self_roster_required {
                                "Staff roster"
                            } else {
                                "Roster viewer"
                            }
                        } }
                    }
                    if let Some(note) = roster_purchase_note(data) {
                        p { class: "ppl-muted", "{note}" }
                    }
                    if can_publish_roster(data) {
                        div { class: "ppl-form-actions",
                            button {
                                class: "ppl-btn",
                                disabled: cmd_busy,
                                onclick: move |_| submit_publish.call(()),
                                "Publish week"
                            }
                        }
                    }
                    if !data.conflicts.is_empty() {
                        div { class: "ppl-notice", role: "alert",
                            for conflict in data.conflicts.clone() {
                                p { key: "{conflict.message}", class: "ppl-muted", "{conflict.message}" }
                            }
                        }
                    }
                }
                if can_manage_roster(data) {
                    section { class: "ppl-card", aria_label: "Shift template",
                        h2 { class: "ppl-h2", "Shift template" }
                        div { class: "ppl-fields",
                            {roster_text_field("Department", "ppl-roster-t-dept", &t_dept_now, "text", &dept_default, Callback::new(move |v: String| t_dept.set(v)))}
                            {roster_text_field("Template id (editing only)", "ppl-roster-t-id", &t_id_now, "text", "", Callback::new(move |v: String| t_id.set(v)))}
                            {roster_text_field("Expected version (editing only)", "ppl-roster-t-ver", &t_ver_now, "number", "", Callback::new(move |v: String| t_ver.set(v)))}
                            {roster_text_field("Name", "ppl-roster-t-name", &t_name_now, "text", "", Callback::new(move |v: String| t_name.set(v)))}
                            {roster_text_field("Start time", "ppl-roster-t-start", &t_start_now, "text", "HH:MM", Callback::new(move |v: String| t_start.set(v)))}
                            {roster_text_field("End time", "ppl-roster-t-end", &t_end_now, "text", "HH:MM", Callback::new(move |v: String| t_end.set(v)))}
                            {roster_text_field("Capacity", "ppl-roster-t-cap", &t_cap_now, "number", "", Callback::new(move |v: String| t_cap.set(v)))}
                            div { class: "ppl-field",
                                label { class: "ppl-label", r#for: "ppl-roster-t-active", "Active" }
                                select {
                                    id: "ppl-roster-t-active",
                                    class: "ppl-input",
                                    value: "{t_active_now}",
                                    onchange: move |event| t_active.set(event.value()),
                                    option { value: "true", "Active" }
                                    option { value: "false", "Inactive" }
                                }
                            }
                        }
                        div { class: "ppl-form-actions",
                            button {
                                class: "ppl-btn",
                                disabled: cmd_busy,
                                onclick: move |_| submit_template.call(()),
                                "Save template"
                            }
                        }
                    }
                    section { class: "ppl-card", aria_label: "Create roster week",
                        h2 { class: "ppl-h2", "Create week" }
                        div { class: "ppl-fields",
                            {roster_text_field("Department", "ppl-roster-w-dept", &w_dept_now, "text", &dept_default, Callback::new(move |v: String| w_dept.set(v)))}
                            {roster_text_field("Week Monday", "ppl-roster-w-start", &w_start_now, "text", "YYYY-MM-DD", Callback::new(move |v: String| w_start.set(v)))}
                            {roster_text_field("Timezone", "ppl-roster-w-zone", &w_zone_now, "text", "", Callback::new(move |v: String| w_zone.set(v)))}
                            {roster_text_field("Copy week id (optional)", "ppl-roster-w-copy", &w_copy_now, "text", "", Callback::new(move |v: String| w_copy.set(v)))}
                        }
                        div { class: "ppl-form-actions",
                            button {
                                class: "ppl-btn",
                                disabled: cmd_busy,
                                onclick: move |_| submit_week.call(()),
                                "Create week"
                            }
                        }
                    }
                    section { class: "ppl-card", aria_label: "Save shift",
                        h2 { class: "ppl-h2", "Save shift" }
                        div { class: "ppl-fields",
                            {roster_text_field("Roster week id", "ppl-roster-s-week", &s_week_now, "text", &week_id_default, Callback::new(move |v: String| s_week.set(v)))}
                            {roster_text_field("Expected week version", "ppl-roster-s-ver", &s_ver_now, "number", &week_ver_default, Callback::new(move |v: String| s_ver.set(v)))}
                            {roster_text_field("Shift id (editing only)", "ppl-roster-s-id", &s_id_now, "text", "", Callback::new(move |v: String| s_id.set(v)))}
                            {roster_text_field("Template id (optional)", "ppl-roster-s-template", &s_template_now, "text", "", Callback::new(move |v: String| s_template.set(v)))}
                            {roster_text_field("Date", "ppl-roster-s-date", &s_date_now, "text", &week_start_default, Callback::new(move |v: String| s_date.set(v)))}
                            {roster_text_field("Name", "ppl-roster-s-name", &s_name_now, "text", "", Callback::new(move |v: String| s_name.set(v)))}
                            {roster_text_field("Start time", "ppl-roster-s-start", &s_start_now, "text", "HH:MM", Callback::new(move |v: String| s_start.set(v)))}
                            {roster_text_field("End time", "ppl-roster-s-end", &s_end_now, "text", "HH:MM", Callback::new(move |v: String| s_end.set(v)))}
                            {roster_text_field("Capacity", "ppl-roster-s-cap", &s_cap_now, "number", "", Callback::new(move |v: String| s_cap.set(v)))}
                            {roster_text_field("Person ids (comma separated)", "ppl-roster-s-persons", &s_persons_now, "text", "", Callback::new(move |v: String| s_persons.set(v)))}
                            {roster_text_field("Reason (optional)", "ppl-roster-s-reason", &s_reason_now, "text", "", Callback::new(move |v: String| s_reason.set(v)))}
                        }
                        div { class: "ppl-form-actions",
                            button {
                                class: "ppl-btn",
                                disabled: cmd_busy,
                                onclick: move |_| submit_shift.call(()),
                                "Save shift"
                            }
                        }
                    }
                } else if !data.can_manage {
                    section { class: "ppl-card", aria_label: "Roster access",
                        p { class: "ppl-muted", "Managing this roster needs roster.manage access. Your visible weeks and requests stay available." }
                    }
                }
                section { class: "ppl-card", aria_label: "Roster shifts",
                    h2 { class: "ppl-h2", "Shifts" }
                    if week_default.is_none() {
                        p { class: "ppl-muted", "No roster week exists for this start yet." }
                    }
                    if !week_shifts.is_empty() {
                        div { class: "ppl-filters", role: "search",
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-roster-search", "Search shifts" }
                                input {
                                    id: "ppl-roster-search",
                                    class: "ppl-input",
                                    r#type: "search",
                                    placeholder: "Shift, date or state",
                                    value: "{query_text}",
                                    oninput: move |event| {
                                        search_text.set(event.value());
                                        page_no.set(0);
                                    },
                                }
                            }
                            if shift_states.len() > 1 {
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-roster-state", "State" }
                                    select {
                                        id: "ppl-roster-state",
                                        class: "ppl-input",
                                        value: "{state_text}",
                                        onchange: move |event| {
                                            state_pick.set(event.value());
                                            page_no.set(0);
                                        },
                                        option { value: "", "All states" }
                                        for state in shift_states.clone() {
                                            option { key: "{state}", value: "{state}", "{state}" }
                                        }
                                    }
                                }
                            }
                            if shifts_active {
                                button {
                                    class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                    onclick: move |_| clear_shift_filters.call(()),
                                    "Clear search"
                                }
                            }
                        }
                        p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {week_shifts.len()} shifts" }
                    }
                    if !week_shifts.is_empty() {
                        div { class: "ppl-fields",
                            {roster_text_field("Cancel reason (published weeks)", "ppl-roster-cancel-reason", &cancel_reason_now, "text", "", Callback::new(move |v: String| cancel_reason.set(v)))}
                        }
                    }
                    if !week_shifts.is_empty() && shift_page.is_empty() {
                        div { class: "ppl-empty",
                            p { class: "ppl-empty-title", "No shifts match" }
                            p { class: "ppl-muted", "Try a different search or clear the filters." }
                            button {
                                class: "ppl-btn ppl-btn-ghost",
                                onclick: move |_| clear_shift_filters.call(()),
                                "Clear search"
                            }
                        }
                    }
                    div { class: "ppl-rows",
                        for shift in shift_page.clone() {
                            {
                                let row = roster_shift_row(&shift, &assignments_now);
                                rsx! {
                                    div { key: "{shift.id}", class: "ppl-row",
                                        span {
                                            span { class: "ppl-row-title", "{row.title}" }
                                            span { class: "ppl-row-sub", "{row.sub}" }
                                        }
                                        span { class: "ppl-row-amount", "{row.amount}" }
                                        if can_cancel_roster_shift(data, &shift) {
                                            button {
                                                class: "ppl-btn ppl-btn-ghost",
                                                disabled: cmd_busy,
                                                onclick: move |_| cancel_shift.call(shift.id.clone()),
                                                "Cancel shift"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    {pager(filtered_total, page_now, prev_page, next_page)}
                }
                section { class: "ppl-card", aria_label: "Roster requests",
                    h2 { class: "ppl-h2", "Requests" }
                    if data.requests.is_empty() {
                        p { class: "ppl-muted", "No roster requests yet." }
                    }
                    if !data.requests.is_empty() {
                        div { class: "ppl-fields",
                            {roster_text_field("Decision reason", "ppl-roster-decide-reason", &decide_reason_now, "text", "", Callback::new(move |v: String| decide_reason.set(v)))}
                        }
                        div { class: "ppl-rows",
                            for request in data.requests.clone() {
                                {
                                    let actions = roster_decide_actions(&request);
                                    rsx! {
                                        div { key: "{request.id}", class: "ppl-row",
                                            span {
                                                span { class: "ppl-row-title", "{request.kind} · {request.state}" }
                                                span { class: "ppl-row-sub", "{request.requester_name} → {request.target_shift_id} · {request.reason}" }
                                            }
                                            span { class: "ppl-row-amount", "v{request.version}" }
                                            for action in actions {
                                                {
                                                    let request_id = request.id.clone();
                                                    let action_name = action.clone();
                                                    rsx! {
                                                        button {
                                                            key: "{action_name}",
                                                            class: "ppl-btn ppl-btn-ghost",
                                                            disabled: cmd_busy,
                                                            onclick: move |_| decide_request.call((request_id.clone(), action_name.clone())),
                                                            "{roster_decision_label(&action_name)}"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if can_create_roster_request(data) {
                        div { class: "ppl-fields",
                            div { class: "ppl-field",
                                label { class: "ppl-label", r#for: "ppl-roster-r-kind", "Kind" }
                                select {
                                    id: "ppl-roster-r-kind",
                                    class: "ppl-input",
                                    value: "{r_kind_now}",
                                    onchange: move |event| r_kind.set(event.value()),
                                    option { value: "extra", "Extra shift" }
                                    option { value: "move", "Move" }
                                    option { value: "swap", "Swap" }
                                }
                            }
                            {roster_text_field("Source assignment id", "ppl-roster-r-source", &r_source_now, "text", "", Callback::new(move |v: String| r_source.set(v)))}
                            {roster_text_field("Target shift id", "ppl-roster-r-target-shift", &r_target_shift_now, "text", "", Callback::new(move |v: String| r_target_shift.set(v)))}
                            {roster_text_field("Target assignment id (swap)", "ppl-roster-r-target-assign", &r_target_assign_now, "text", "", Callback::new(move |v: String| r_target_assign.set(v)))}
                            {roster_text_field("Reason", "ppl-roster-r-reason", &r_reason_now, "text", "", Callback::new(move |v: String| r_reason.set(v)))}
                        }
                        div { class: "ppl-form-actions",
                            button {
                                class: "ppl-btn",
                                disabled: cmd_busy,
                                onclick: move |_| submit_request.call(()),
                                "Create request"
                            }
                        }
                    }
                }
                if !template_rows_now.is_empty() {
                    section { class: "ppl-card", aria_label: "Shift templates",
                        h2 { class: "ppl-h2", "Templates" }
                        div { class: "ppl-rows",
                            for row in template_rows_now.clone() {
                                div { key: "{row.id}", class: "ppl-row",
                                    span {
                                        span { class: "ppl-row-title", "{row.title}" }
                                        span { class: "ppl-row-sub", "{row.sub}" }
                                    }
                                    span { class: "ppl-row-amount", "{row.amount}" }
                                }
                            }
                        }
                    }
                }
                if can_manage_roster(data) && !data.people.is_empty() {
                    section { class: "ppl-card", aria_label: "Roster people",
                        h2 { class: "ppl-h2", "Assignable people" }
                        div { class: "ppl-rows",
                            for person in data.people.clone() {
                                div { key: "{person.person_id}", class: "ppl-row",
                                    span {
                                        span { class: "ppl-row-title", "{person.legal_name}" }
                                        span { class: "ppl-row-sub", "{person.person_id}" }
                                    }
                                }
                            }
                        }
                    }
                }
                if !data.coverage_gaps.is_empty() {
                    section { class: "ppl-card", aria_label: "Coverage gaps",
                        h2 { class: "ppl-h2", "Coverage gaps" }
                        div { class: "ppl-rows",
                            for gap in data.coverage_gaps.clone() {
                                div { key: "{gap.person_id}-{gap.week_start}", class: "ppl-row",
                                    span {
                                        span { class: "ppl-row-title", "{gap.legal_name}" }
                                        span { class: "ppl-row-sub", "{gap.week_start} · {gap.person_id}" }
                                    }
                                }
                            }
                        }
                    }
                }
                if !data.history.is_empty() {
                    section { class: "ppl-card", aria_label: "Roster history",
                        h2 { class: "ppl-h2", "History" }
                        div { class: "ppl-rows",
                            for entry in data.history.clone() {
                                div { key: "{entry.id}", class: "ppl-row",
                                    span {
                                        span { class: "ppl-row-title", "{entry.action} · {entry.actor_name}" }
                                        span { class: "ppl-row-sub", "{entry.reason}" }
                                    }
                                    span { class: "ppl-row-amount", "{entry.record_id}" }
                                }
                            }
                        }
                    }
                }
            }
            section { class: "ppl-card", aria_label: "Roster command result",
                if !cmd_note_now.is_empty() {
                    p { class: "ppl-error", role: "alert", "{cmd_note_now}" }
                }
                if let Some(error) = &cmd_error {
                    {fail_block(error, retry_commanded)}
                }
                if let Some(text) = &cmd_done_text {
                    p { class: "ppl-muted", aria_live: "polite", "{text}" }
                    div { class: "ppl-form-actions",
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| retry_load.call(()),
                            "Reload roster"
                        }
                    }
                }
            }
        }
    }
}

pub fn relationship_subject_row(subject: &RelationshipSubject) -> Row {
    Row {
        id: subject.id.clone(),
        title: subject.name.clone(),
        sub: join_bits(&[
            &subject.classification,
            &subject.kind,
            &subject.status,
            subject.organization_id.as_deref().unwrap_or(""),
            subject.team_id.as_deref().unwrap_or(""),
        ]),
        amount: subject.email.clone(),
    }
}

pub fn relationship_subject_rows(subjects: &[RelationshipSubject]) -> Vec<Row> {
    subjects.iter().map(relationship_subject_row).collect()
}

pub fn relationship_organization_row(org: &RelationshipOrganization) -> Row {
    Row {
        id: org.id.clone(),
        title: org.name.clone(),
        sub: org.kind.clone(),
        amount: format!("v{}", org.version),
    }
}

pub fn relationship_team_row(team: &RelationshipTeam) -> Row {
    Row {
        id: team.id.clone(),
        title: team.name.clone(),
        sub: join_bits(&[
            &team.organization_id,
            team.department_id.as_deref().unwrap_or(""),
        ]),
        amount: format!("v{}", team.version),
    }
}

pub fn relationship_unit_row(unit: &crate::port::RelationshipUnit) -> Row {
    Row {
        id: unit.id.clone(),
        title: unit.name.clone(),
        sub: join_bits(&[&unit.kind, unit.branch_id.as_deref().unwrap_or("")]),
        amount: unit.id.clone(),
    }
}

pub fn classifications_of(snapshot: &RelationshipsSnapshot) -> Vec<String> {
    distinct(
        snapshot
            .subjects
            .iter()
            .map(|subject| subject.classification.clone()),
    )
}

pub fn filter_relationships(
    subjects: &[RelationshipSubject],
    query: &str,
    classification: &str,
) -> Vec<RelationshipSubject> {
    let needle = query.trim().to_lowercase();
    let classification = classification.trim();
    subjects
        .iter()
        .filter(|subject| {
            classification.is_empty() || subject.classification.eq_ignore_ascii_case(classification)
        })
        .filter(|subject| {
            needle.is_empty()
                || [
                    subject.id.as_str(),
                    subject.name.as_str(),
                    subject.email.as_str(),
                    subject.kind.as_str(),
                    subject.classification.as_str(),
                    subject.status.as_str(),
                    subject.organization_id.as_deref().unwrap_or(""),
                    subject.team_id.as_deref().unwrap_or(""),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_relationship_subject(subject: &RelationshipSubject, id: &str) -> bool {
    subject.id == id
}

pub fn can_manage_relationships(snapshot: &RelationshipsSnapshot) -> bool {
    snapshot.can_manage
}

pub fn can_edit_relationship_subject(subject: &RelationshipSubject) -> bool {
    matches!(subject.classification.as_str(), "external" | "unclassified")
        && !subject.id.trim().is_empty()
        && subject.version >= 0
}

pub fn can_submit_relationship(change: &RelationshipChange, preview: &RelationshipPreview) -> bool {
    !preview.token.trim().is_empty()
        && preview.operation == change.operation
        && preview.name == change.name.trim()
        && preview.expected_version == change.expected_version
        && preview.expires_at >= 1
}

pub fn relationship_preview_note(preview: &RelationshipPreview) -> String {
    preview.summary.clone()
}

fn version_text(value: &str) -> Option<i64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    value.parse::<i64>().ok().filter(|number| *number >= 0)
}

fn rel_form_email_ok(value: &str) -> bool {
    let value = value.trim();
    let mut parts = value.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !value.chars().any(char::is_whitespace)
        && value.chars().count() <= 254
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RelationshipForm {
    pub operation: String,
    pub id: String,
    pub expected_version: String,
    pub name: String,
    pub kind: String,
    pub organization_id: String,
    pub department_id: String,
    pub email: String,
    pub team_id: String,
    pub sponsor_person_id: String,
    pub expires_at: String,
    pub status: String,
    pub reason: String,
}

impl RelationshipForm {
    pub fn new() -> Self {
        Self {
            operation: "organization".to_owned(),
            expected_version: "0".to_owned(),
            kind: "organization".to_owned(),
            status: "active".to_owned(),
            ..Self::default()
        }
    }

    pub fn error(&self) -> Option<String> {
        let operation = self.operation.trim();
        if !RELATIONSHIP_OPERATIONS.contains(&operation) {
            return Some("Choose a valid relationship change.".to_owned());
        }
        if version_text(&self.expected_version).is_none() {
            return Some("Reload this record before previewing.".to_owned());
        }
        let id = self.id.trim();
        if !id.is_empty() && !id_text_ok(id) {
            return Some("Choose a valid record.".to_owned());
        }
        if !(2..=150).contains(&self.name.trim().chars().count()) {
            return Some("Enter a name between 2 and 150 characters.".to_owned());
        }
        if !(3..=1000).contains(&self.reason.trim().chars().count()) {
            return Some("Enter a reason between 3 and 1000 characters.".to_owned());
        }
        match operation {
            "organization" => {
                if !RELATIONSHIP_ORG_KINDS.contains(&self.kind.trim()) {
                    return Some("Choose a valid organization kind.".to_owned());
                }
            }
            "team" => {
                if !id_text_ok(&self.organization_id) {
                    return Some("Choose a valid organization.".to_owned());
                }
                let department = self.department_id.trim();
                if !department.is_empty() && !id_text_ok(department) {
                    return Some("Choose a valid department.".to_owned());
                }
            }
            _ => {
                if !rel_form_email_ok(&self.email) {
                    return Some("Enter a valid email address.".to_owned());
                }
                if !id_text_ok(&self.organization_id) {
                    return Some("Choose a valid organization.".to_owned());
                }
                let team = self.team_id.trim();
                if !team.is_empty() && !id_text_ok(team) {
                    return Some("Choose a valid team.".to_owned());
                }
                let sponsor = self.sponsor_person_id.trim();
                if !sponsor.is_empty() && !id_text_ok(sponsor) {
                    return Some("Choose a valid sponsor.".to_owned());
                }
                if !RELATIONSHIP_SUBJECT_STATUSES.contains(&self.status.trim()) {
                    return Some("Choose a valid status.".to_owned());
                }
                let expires = self.expires_at.trim();
                if !expires.is_empty() && positive_text(expires).is_none() {
                    return Some("Choose a valid expiry.".to_owned());
                }
            }
        }
        None
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    fn opt(value: &str) -> Option<String> {
        let value = value.trim();
        if value.is_empty() {
            None
        } else {
            Some(value.to_owned())
        }
    }

    pub fn request(&self) -> RelationshipChange {
        RelationshipChange {
            operation: self.operation.trim().to_owned(),
            id: Self::opt(&self.id),
            expected_version: version_text(&self.expected_version).unwrap_or(0),
            name: self.name.trim().to_owned(),
            kind: self.kind.trim().to_owned(),
            organization_id: self.organization_id.trim().to_owned(),
            department_id: Self::opt(&self.department_id),
            email: self.email.trim().to_owned(),
            team_id: Self::opt(&self.team_id),
            sponsor_person_id: Self::opt(&self.sponsor_person_id),
            expires_at: positive_text(self.expires_at.trim()).filter(|value| *value >= 1),
            status: self.status.trim().to_owned(),
            reason: self.reason.trim().to_owned(),
        }
    }
}

pub fn plan_relationship_preview(form: &RelationshipForm) -> Option<RelationshipChange> {
    if !form.ok() {
        return None;
    }
    Some(form.request())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationshipApplyDraft {
    pub req: RelationshipApply,
    pub key: String,
}

pub fn plan_relationship_apply(
    current: &Option<RelationshipApplyDraft>,
    change: &RelationshipChange,
    preview: &RelationshipPreview,
) -> Option<RelationshipApplyDraft> {
    if !can_submit_relationship(change, preview) {
        return None;
    }
    let req = RelationshipApply {
        token: preview.token.clone(),
        operation: change.operation.clone(),
        expected_version: change.expected_version,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-relationship-apply")?;
    Some(RelationshipApplyDraft { req, key })
}

#[allow(non_snake_case)]
pub fn RelationshipsList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move { p.get_relationships().await }
    });
    let mut query = use_signal(String::new);
    let mut class_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let mut op_pick = use_signal(|| "organization".to_owned());
    let mut id_text = use_signal(String::new);
    let mut ver_text = use_signal(|| "0".to_owned());
    let mut name_text = use_signal(String::new);
    let mut kind_pick = use_signal(|| "organization".to_owned());
    let mut org_text = use_signal(String::new);
    let mut dept_text = use_signal(String::new);
    let mut email_text = use_signal(String::new);
    let mut team_text = use_signal(String::new);
    let mut sponsor_text = use_signal(String::new);
    let mut expires_text = use_signal(String::new);
    let mut status_pick = use_signal(|| "active".to_owned());
    let mut reason_text = use_signal(String::new);
    let mut preview_held = use_signal(|| None::<RelationshipChange>);
    let mut preview_note = use_signal(String::new);
    let second = port.clone();
    let previewed = use_resource(move || {
        let p = second.clone();
        async move {
            match preview_held.read().clone() {
                Some(change) => {
                    let result = p.preview_relationship(&change).await;
                    Some((change, result))
                }
                None => None,
            }
        }
    });
    let mut submit_held = use_signal(|| None::<RelationshipApplyDraft>);
    let mut submit_note = use_signal(String::new);
    let third = port.clone();
    let submitted = use_resource(move || {
        let p = third.clone();
        async move {
            match submit_held.read().clone() {
                Some(draft) => {
                    let result = p.apply_relationship(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = loaded.read();
    let snapshot_now = match view((*got).as_ref()) {
        View::Ready(snapshot) => Some(snapshot.clone()),
        _ => None,
    };
    let can_manage_now = snapshot_now.as_ref().is_some_and(can_manage_relationships);
    let empty_snapshot = RelationshipsSnapshot {
        can_manage: false,
        subjects: Vec::new(),
        organizations: Vec::new(),
        teams: Vec::new(),
        units: Vec::new(),
    };
    let snapshot_ref = snapshot_now.as_ref().unwrap_or(&empty_snapshot);
    let total = snapshot_ref.subjects.len();
    let query_text = query.read().clone();
    let class_text = class_pick.read().clone();
    let filtered = filter_relationships(&snapshot_ref.subjects, &query_text, &class_text);
    let filtered_total = filtered.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let page_subjects = page_slice(&filtered, page_now);
    let class_options = classifications_of(snapshot_ref);
    let filtered_active = !query_text.trim().is_empty() || !class_text.trim().is_empty();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        class_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let form_now = RelationshipForm {
        operation: op_pick.read().clone(),
        id: id_text.read().clone(),
        expected_version: ver_text.read().clone(),
        name: name_text.read().clone(),
        kind: kind_pick.read().clone(),
        organization_id: org_text.read().clone(),
        department_id: dept_text.read().clone(),
        email: email_text.read().clone(),
        team_id: team_text.read().clone(),
        sponsor_person_id: sponsor_text.read().clone(),
        expires_at: expires_text.read().clone(),
        status: status_pick.read().clone(),
        reason: reason_text.read().clone(),
    };
    let preview_held_now = preview_held.read().clone();
    let got_preview = previewed.read();
    let preview_paired = (*got_preview).clone().flatten();
    let preview_result = match (&preview_paired, &preview_held_now) {
        (Some((change, result)), Some(held)) if change == held => Some(result.clone()),
        _ => None,
    };
    let previewing = preview_held_now.is_some() && preview_result.is_none();
    let preview_done = match &preview_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let preview_error = match &preview_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let preview_call_note = preview_note.read().clone();
    let submit_held_now = submit_held.read().clone();
    let got_submit = submitted.read();
    let submit_paired = (*got_submit).clone().flatten();
    let submit_result = match (&submit_paired, &submit_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let submitting = submit_held_now.is_some() && submit_result.is_none();
    let submit_done = match &submit_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let submit_error = match &submit_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let submit_call_note = submit_note.read().clone();
    let preview_now = {
        let form_val = form_now.clone();
        let previewed_res = previewed;
        Callback::new(move |_: ()| {
            if preview_held.read().is_some() && (*previewed_res.read()).is_none() {
                return;
            }
            preview_note.set(String::new());
            match plan_relationship_preview(&form_val) {
                Some(change) => {
                    submit_held.set(None);
                    preview_held.set(Some(change));
                    let mut r = previewed_res;
                    r.restart();
                }
                None => {
                    preview_note.set(
                        form_val
                            .error()
                            .unwrap_or_else(|| "Review this change and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_now = {
        let change_val = preview_held_now.clone();
        let preview_val = preview_done.clone();
        let submitted_res = submitted;
        Callback::new(move |_: ()| {
            if submit_held.read().is_some() && (*submitted_res.read()).is_none() {
                return;
            }
            submit_note.set(String::new());
            let (Some(change_val), Some(preview_val)) = (change_val.clone(), preview_val.clone())
            else {
                return;
            };
            let held_now = submit_held.read().clone();
            match plan_relationship_apply(&held_now, &change_val, &preview_val) {
                Some(draft) => {
                    submit_held.set(Some(draft));
                    let mut r = submitted_res;
                    r.restart();
                }
                None => {
                    submit_note.set("Preview this change before applying.".to_owned());
                }
            }
        })
    };
    let retry_preview = Callback::new(move |_: ()| {
        let mut r = previewed;
        r.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut r = submitted;
        r.restart();
    });
    let can_submit_now = match (&preview_held_now, &preview_done) {
        (Some(change), Some(preview)) => can_submit_relationship(change, preview),
        _ => false,
    };
    let organizations_now = snapshot_ref.organizations.clone();
    let teams_now = snapshot_ref.teams.clone();
    let units_now = snapshot_ref.units.clone();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("External relationships", &holding_slug)}
            if snapshot_now.is_some() && !can_manage_now {
                section { class: "ppl-card", aria_label: "Relationship access",
                    p { class: "ppl-muted", role: "note", "Your role can view relationships but cannot change them." }
                }
            }
            if can_manage_now {
                section { class: "ppl-card", aria_label: "Relationship change",
                    h2 { class: "ppl-h2", "Preview a relationship change" }
                    div { class: "ppl-fields",
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "ppl-rel-op", "Change" }
                            select {
                                id: "ppl-rel-op",
                                class: "ppl-input",
                                value: "{form_now.operation}",
                                onchange: move |event| op_pick.set(event.value()),
                                option { value: "organization", "Organization" }
                                option { value: "team", "Team" }
                                option { value: "subject", "Subject" }
                            }
                        }
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "ppl-rel-id", "Record (optional)" }
                            input {
                                id: "ppl-rel-id",
                                class: "ppl-input",
                                placeholder: "Leave blank to create",
                                value: "{form_now.id}",
                                oninput: move |event| id_text.set(event.value()),
                            }
                        }
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "ppl-rel-ver", "Expected version" }
                            input {
                                id: "ppl-rel-ver",
                                class: "ppl-input",
                                r#type: "number",
                                min: "0",
                                value: "{form_now.expected_version}",
                                oninput: move |event| ver_text.set(event.value()),
                            }
                        }
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "ppl-rel-name", "Name" }
                            input {
                                id: "ppl-rel-name",
                                class: "ppl-input",
                                value: "{form_now.name}",
                                oninput: move |event| name_text.set(event.value()),
                            }
                        }
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "ppl-rel-kind", "Organization kind" }
                            select {
                                id: "ppl-rel-kind",
                                class: "ppl-input",
                                value: "{form_now.kind}",
                                onchange: move |event| kind_pick.set(event.value()),
                                option { value: "organization", "Organization" }
                                option { value: "independent", "Independent" }
                            }
                        }
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "ppl-rel-org", "Organization" }
                            input {
                                id: "ppl-rel-org",
                                class: "ppl-input",
                                value: "{form_now.organization_id}",
                                oninput: move |event| org_text.set(event.value()),
                            }
                        }
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "ppl-rel-dept", "Department (team only)" }
                            input {
                                id: "ppl-rel-dept",
                                class: "ppl-input",
                                value: "{form_now.department_id}",
                                oninput: move |event| dept_text.set(event.value()),
                            }
                        }
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "ppl-rel-email", "Email (subject only)" }
                            input {
                                id: "ppl-rel-email",
                                class: "ppl-input",
                                r#type: "email",
                                value: "{form_now.email}",
                                oninput: move |event| email_text.set(event.value()),
                            }
                        }
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "ppl-rel-team", "Team (subject only)" }
                            input {
                                id: "ppl-rel-team",
                                class: "ppl-input",
                                value: "{form_now.team_id}",
                                oninput: move |event| team_text.set(event.value()),
                            }
                        }
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "ppl-rel-sponsor", "Sponsor person (subject only)" }
                            input {
                                id: "ppl-rel-sponsor",
                                class: "ppl-input",
                                value: "{form_now.sponsor_person_id}",
                                oninput: move |event| sponsor_text.set(event.value()),
                            }
                        }
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "ppl-rel-expires", "Expires at (epoch ms, subject only)" }
                            input {
                                id: "ppl-rel-expires",
                                class: "ppl-input",
                                r#type: "number",
                                min: "1",
                                value: "{form_now.expires_at}",
                                oninput: move |event| expires_text.set(event.value()),
                            }
                        }
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "ppl-rel-status", "Status (subject only)" }
                            select {
                                id: "ppl-rel-status",
                                class: "ppl-input",
                                value: "{form_now.status}",
                                onchange: move |event| status_pick.set(event.value()),
                                option { value: "active", "Active" }
                                option { value: "suspended", "Suspended" }
                            }
                        }
                        div { class: "ppl-field",
                            label { class: "ppl-label", r#for: "ppl-rel-reason", "Reason" }
                            input {
                                id: "ppl-rel-reason",
                                class: "ppl-input",
                                value: "{form_now.reason}",
                                oninput: move |event| reason_text.set(event.value()),
                            }
                        }
                    }
                    div { class: "ppl-form-actions",
                        button {
                            class: "ppl-btn",
                            disabled: previewing,
                            onclick: move |_| preview_now.call(()),
                            "Preview change"
                        }
                    }
                    if !preview_call_note.is_empty() {
                        p { class: "ppl-error", role: "alert", "{preview_call_note}" }
                    }
                    if let Some(error) = &preview_error {
                        {fail_block(error, retry_preview)}
                    }
                    if let Some(done) = &preview_done {
                        dl { class: "ppl-fields",
                            div { class: "ppl-field", dt { "Preview" } dd { "{relationship_preview_note(done)}" } }
                            div { class: "ppl-field", dt { "Change" } dd { "{done.operation}" } }
                            div { class: "ppl-field", dt { "Name" } dd { "{done.name}" } }
                            div { class: "ppl-field", dt { "Expected version" } dd { "{done.expected_version}" } }
                            div { class: "ppl-field", dt { "Expires at" } dd { "{done.expires_at}" } }
                        }
                    }
                    if can_submit_now {
                        if !submit_call_note.is_empty() {
                            p { class: "ppl-error", role: "alert", "{submit_call_note}" }
                        }
                        div { class: "ppl-form-actions",
                            button {
                                class: "ppl-btn",
                                disabled: submitting,
                                onclick: move |_| submit_now.call(()),
                                "Apply change"
                            }
                        }
                    }
                    if let Some(done) = &submit_done {
                        p { class: "ppl-muted", aria_live: "polite", "Applied {done.operation} {done.id} (version {done.version})" }
                        button {
                            class: "ppl-btn ppl-btn-ghost",
                            onclick: move |_| retry_list.call(()),
                            "Reload relationships"
                        }
                    }
                    if let Some(error) = &submit_error {
                        {fail_block(error, retry_submit)}
                    }
                }
            }
            section { class: "ppl-card", aria_label: "People relationships",
                h2 { class: "ppl-h2", "Subjects" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_list),
                    View::Ready(_) => rsx! {
                        if total > 0 {
                            div { class: "ppl-filters", role: "search",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-rel-search", "Search subjects" }
                                    input {
                                        id: "ppl-rel-search",
                                        class: "ppl-input",
                                        r#type: "search",
                                        placeholder: "Name, email, state or organization",
                                        value: "{query_text}",
                                        oninput: move |event| {
                                            query.set(event.value());
                                            page_no.set(0);
                                        },
                                    }
                                }
                                if class_options.len() > 1 {
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-rel-class", "Classification" }
                                        select {
                                            id: "ppl-rel-class",
                                            class: "ppl-input",
                                            value: "{class_text}",
                                            onchange: move |event| {
                                                class_pick.set(event.value());
                                                page_no.set(0);
                                            },
                                            option { value: "", "All classifications" }
                                            for classification in class_options.clone() {
                                                option { key: "{classification}", value: "{classification}", "{classification}" }
                                            }
                                        }
                                    }
                                }
                                if filtered_active {
                                    button {
                                        class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                        onclick: move |_| clear_filters.call(()),
                                        "Clear search"
                                    }
                                }
                            }
                            p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} subjects" }
                        }
                        if total == 0 {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No subjects yet" }
                                p { class: "ppl-muted", "External and unclassified subjects will appear here as soon as they arrive." }
                            }
                        }
                        if total > 0 && page_subjects.is_empty() {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No subjects match" }
                                p { class: "ppl-muted", "Try a different search or clear the filters." }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    onclick: move |_| clear_filters.call(()),
                                    "Clear search"
                                }
                            }
                        }
                        div { class: "ppl-rows",
                            for subject in page_subjects.clone() {
                                {
                                    let row = relationship_subject_row(&subject);
                                    let editable = can_manage_now && can_edit_relationship_subject(&subject);
                                    rsx! {
                                        div { key: "{row.id}", class: "ppl-row",
                                            span {
                                                span { class: "ppl-row-title", "{row.title}" }
                                                span { class: "ppl-row-sub", "{row.sub}" }
                                            }
                                            span { class: "ppl-row-amount", "{row.amount}" }
                                            if editable {
                                                button {
                                                    class: "ppl-btn ppl-btn-ghost",
                                                    onclick: move |_| {
                                                        op_pick.set("subject".to_owned());
                                                        id_text.set(subject.id.clone());
                                                        ver_text.set(subject.version.to_string());
                                                        name_text.set(subject.name.clone());
                                                        org_text.set(subject.organization_id.clone().unwrap_or_default());
                                                        email_text.set(subject.email.clone());
                                                        team_text.set(subject.team_id.clone().unwrap_or_default());
                                                        sponsor_text.set(subject.sponsor_person_id.clone().unwrap_or_default());
                                                        expires_text.set(subject.expires_at.map(|value| value.to_string()).unwrap_or_default());
                                                        status_pick.set(if subject.status == "suspended" { "suspended".to_owned() } else { "active".to_owned() });
                                                        reason_text.set(String::new());
                                                        preview_held.set(None);
                                                        submit_held.set(None);
                                                    },
                                                    "Edit"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        {pager(filtered_total, page_now, prev_page, next_page)}
                    },
                }
            }
            if !organizations_now.is_empty() {
                section { class: "ppl-card", aria_label: "External organizations",
                    h2 { class: "ppl-h2", "Organizations" }
                    div { class: "ppl-rows",
                        for org in organizations_now.clone() {
                            {
                                let row = relationship_organization_row(&org);
                                rsx! {
                                    div { key: "{row.id}", class: "ppl-row",
                                        span {
                                            span { class: "ppl-row-title", "{row.title}" }
                                            span { class: "ppl-row-sub", "{row.sub}" }
                                        }
                                        span { class: "ppl-row-amount", "{row.amount}" }
                                        if can_manage_now {
                                            button {
                                                class: "ppl-btn ppl-btn-ghost",
                                                onclick: move |_| {
                                                    op_pick.set("organization".to_owned());
                                                    id_text.set(org.id.clone());
                                                    ver_text.set(org.version.to_string());
                                                    name_text.set(org.name.clone());
                                                    kind_pick.set(if org.kind == "independent" { "independent".to_owned() } else { "organization".to_owned() });
                                                    org_text.set(String::new());
                                                    dept_text.set(String::new());
                                                    email_text.set(String::new());
                                                    team_text.set(String::new());
                                                    sponsor_text.set(String::new());
                                                    expires_text.set(String::new());
                                                    status_pick.set("active".to_owned());
                                                    reason_text.set(String::new());
                                                    preview_held.set(None);
                                                    submit_held.set(None);
                                                },
                                                "Edit"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !teams_now.is_empty() {
                section { class: "ppl-card", aria_label: "External teams",
                    h2 { class: "ppl-h2", "Teams" }
                    div { class: "ppl-rows",
                        for team in teams_now.clone() {
                            {
                                let row = relationship_team_row(&team);
                                rsx! {
                                    div { key: "{row.id}", class: "ppl-row",
                                        span {
                                            span { class: "ppl-row-title", "{row.title}" }
                                            span { class: "ppl-row-sub", "{row.sub}" }
                                        }
                                        span { class: "ppl-row-amount", "{row.amount}" }
                                        if can_manage_now {
                                            button {
                                                class: "ppl-btn ppl-btn-ghost",
                                                onclick: move |_| {
                                                    op_pick.set("team".to_owned());
                                                    id_text.set(team.id.clone());
                                                    ver_text.set(team.version.to_string());
                                                    name_text.set(team.name.clone());
                                                    org_text.set(team.organization_id.clone());
                                                    dept_text.set(team.department_id.clone().unwrap_or_default());
                                                    email_text.set(String::new());
                                                    team_text.set(String::new());
                                                    sponsor_text.set(String::new());
                                                    expires_text.set(String::new());
                                                    status_pick.set("active".to_owned());
                                                    reason_text.set(String::new());
                                                    preview_held.set(None);
                                                    submit_held.set(None);
                                                },
                                                "Edit"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !units_now.is_empty() {
                section { class: "ppl-card", aria_label: "Company units",
                    h2 { class: "ppl-h2", "Units" }
                    div { class: "ppl-rows",
                        for unit in units_now.clone() {
                            {
                                let row = relationship_unit_row(&unit);
                                rsx! {
                                    div { key: "{row.id}", class: "ppl-row",
                                        span {
                                            span { class: "ppl-row-title", "{row.title}" }
                                            span { class: "ppl-row-sub", "{row.sub}" }
                                        }
                                        span { class: "ppl-row-amount", "{row.amount}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn hire_handoff_row(row: &HireHandoffQueueRow) -> Row {
    let state = if row.receipt_id.is_some() {
        "consumed"
    } else {
        row.candidate_status.as_str()
    };
    Row {
        id: row.id.clone(),
        title: row.legal_name.clone(),
        sub: join_bits(&[&row.job_title, &row.status, state]),
        amount: money(row.base_amount_minor, &row.currency),
    }
}

pub fn hire_handoff_rows(rows: &[HireHandoffQueueRow]) -> Vec<Row> {
    rows.iter().map(hire_handoff_row).collect()
}

pub fn hire_handoff_states_of(rows: &[HireHandoffQueueRow]) -> Vec<String> {
    distinct(rows.iter().map(|row| row.status.clone()))
}

pub fn filter_hire_handoffs(
    rows: &[HireHandoffQueueRow],
    query: &str,
    state: &str,
) -> Vec<HireHandoffQueueRow> {
    let needle = query.trim().to_lowercase();
    rows.iter()
        .filter(|row| {
            (state.trim().is_empty() || row.status == state)
                && (needle.is_empty()
                    || row.legal_name.to_lowercase().contains(&needle)
                    || row.job_title.to_lowercase().contains(&needle)
                    || row.candidate_status.to_lowercase().contains(&needle)
                    || row.currency.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_hire_handoff(workspace: &HireWorkspace, id: &str) -> bool {
    workspace.handoff.id == id
}

pub fn hire_purchase_allows(purchase: Option<&HirePurchase>, new_work: bool) -> bool {
    match purchase {
        None => true,
        Some(controls) => {
            if new_work {
                controls.new_work
            } else {
                controls.settle_existing
            }
        }
    }
}

pub fn hire_purchase_note(purchase: Option<&HirePurchase>) -> Option<String> {
    let controls = purchase?;
    if controls.new_work {
        None
    } else if controls.settle_existing {
        Some(
            "Recruitment history remains available. Existing handoffs can be reviewed, but new onboarding work is unavailable under this package."
                .to_owned(),
        )
    } else {
        Some(
            "Recruitment history remains available. This package is read only for hire handoffs."
                .to_owned(),
        )
    }
}

pub fn can_create_hire_pay_group(workspace: &HireWorkspace) -> bool {
    workspace.can_create_pay_group == Some(true)
        && workspace.receipt.is_none()
        && workspace.pay_groups.is_empty()
        && hire_purchase_allows(workspace.purchase.as_ref(), true)
}

pub fn can_consume_hire_handoff(workspace: &HireWorkspace) -> bool {
    workspace.can_consume
        && workspace.receipt.is_none()
        && hire_purchase_allows(workspace.purchase.as_ref(), true)
}

pub fn hire_pay_group_row(group: &HirePayGroupOption) -> Row {
    Row {
        id: group.id.clone(),
        title: group.name.clone(),
        sub: group.frequency.clone(),
        amount: group.currency.clone(),
    }
}

pub fn hire_person_row(person: &HirePersonMatch) -> Row {
    Row {
        id: person.id.clone(),
        title: person.legal_name.clone(),
        sub: join_bits(&[&person.status, &format!("version {}", person.version)]),
        amount: String::new(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HirePayGroupForm {
    pub name: String,
    pub country_code: String,
    pub currency: String,
    pub frequency: String,
    pub timezone: String,
    pub overtime_bps: String,
    pub proration_method: String,
}

impl HirePayGroupForm {
    pub fn error(&self, workspace: &HireWorkspace) -> Option<String> {
        if !can_create_hire_pay_group(workspace) {
            return Some("This handoff cannot create a pay group.".to_owned());
        }
        let name_ok = !self.name.trim().is_empty() && self.name.trim().chars().count() <= 120;
        if !name_ok {
            return Some("Enter a pay group name between 1 and 120 characters.".to_owned());
        }
        let country = self.country_code.trim();
        if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return Some("Enter a two-letter country code.".to_owned());
        }
        if !self
            .currency
            .trim()
            .eq_ignore_ascii_case(&workspace.handoff.currency)
        {
            return Some("Enter the handoff currency.".to_owned());
        }
        if !HIRE_PAY_GROUP_FREQUENCIES.contains(&self.frequency.trim()) {
            return Some("Choose a valid pay frequency.".to_owned());
        }
        let tz = self.timezone.trim();
        if !tz.is_empty() && (tz.chars().count() > 80 || tz.chars().any(char::is_control)) {
            return Some("Enter a valid timezone.".to_owned());
        }
        let bps = self.overtime_bps.trim();
        if !bps.is_empty() {
            match bps.parse::<i64>() {
                Ok(value) if (10_000..=50_000).contains(&value) => {}
                _ => {
                    return Some(
                        "Enter an overtime multiplier between 10000 and 50000.".to_owned(),
                    );
                }
            }
        }
        let method = self.proration_method.trim();
        if !method.is_empty() && !HIRE_PRORATION_METHODS.contains(&method) {
            return Some("Choose a valid proration method.".to_owned());
        }
        None
    }

    pub fn ok(&self, workspace: &HireWorkspace) -> bool {
        self.error(workspace).is_none()
    }

    pub fn request(&self, workspace: &HireWorkspace) -> Option<HirePayGroupCreate> {
        if !self.ok(workspace) {
            return None;
        }
        Some(HirePayGroupCreate {
            handoff_id: workspace.handoff.id.clone(),
            expected_offer_version: workspace.handoff.offer_version,
            expected_candidate_version: workspace.handoff.candidate_version,
            name: self.name.trim().to_owned(),
            country_code: self.country_code.trim().to_owned(),
            currency: self.currency.trim().to_owned(),
            frequency: self.frequency.trim().to_owned(),
            timezone: (!self.timezone.trim().is_empty()).then(|| self.timezone.trim().to_owned()),
            overtime_multiplier_bps: (!self.overtime_bps.trim().is_empty())
                .then(|| self.overtime_bps.trim().parse().ok())
                .flatten(),
            proration_method: (!self.proration_method.trim().is_empty())
                .then(|| self.proration_method.trim().to_owned()),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirePayGroupDraft {
    pub req: HirePayGroupCreate,
    pub key: String,
}

pub fn plan_hire_pay_group_create(
    current: &Option<HirePayGroupDraft>,
    workspace: &HireWorkspace,
    form: &HirePayGroupForm,
) -> Option<HirePayGroupDraft> {
    let req = form.request(workspace)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-hire-pay-group")?;
    Some(HirePayGroupDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HireConsumeForm {
    pub pay_group_id: String,
    pub country_code: String,
    pub reconcile_person_id: String,
    pub evidence_ref: String,
}

impl HireConsumeForm {
    pub fn person<'a>(&self, workspace: &'a HireWorkspace) -> Option<&'a HirePersonMatch> {
        let wanted = self.reconcile_person_id.trim();
        if wanted.is_empty() {
            return None;
        }
        workspace.people.iter().find(|person| person.id == wanted)
    }

    pub fn error(&self, workspace: &HireWorkspace) -> Option<String> {
        if !can_consume_hire_handoff(workspace) {
            return Some("This handoff cannot be consumed.".to_owned());
        }
        let group = self.pay_group_id.trim();
        if group.is_empty() || !workspace.pay_groups.iter().any(|found| found.id == group) {
            return Some("Choose an active same-currency company pay group.".to_owned());
        }
        let country = self.country_code.trim();
        if !country.is_empty()
            && (country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()))
        {
            return Some("Enter a two-letter country code.".to_owned());
        }
        if !workspace.people.is_empty() {
            match self.person(workspace) {
                Some(person) if person.status == "active" && person.merged_into_id.is_none() => {}
                _ => {
                    return Some(
                        "Reconcile the existing HR identity for this email before consuming."
                            .to_owned(),
                    );
                }
            }
        } else if !self.reconcile_person_id.trim().is_empty() {
            return Some("Reload this handoff before reconciling an identity.".to_owned());
        }
        let evidence = self.evidence_ref.trim();
        if !(8..=2000).contains(&evidence.chars().count()) {
            return Some(
                "Enter identity, acceptance and onboarding review evidence of at least 8 characters."
                    .to_owned(),
            );
        }
        None
    }

    pub fn ok(&self, workspace: &HireWorkspace) -> bool {
        self.error(workspace).is_none()
    }

    pub fn request(&self, workspace: &HireWorkspace) -> Option<HireConsume> {
        if !self.ok(workspace) {
            return None;
        }
        let person = self.person(workspace);
        Some(HireConsume {
            handoff_id: workspace.handoff.id.clone(),
            expected_offer_version: workspace.handoff.offer_version,
            expected_candidate_version: workspace.handoff.candidate_version,
            country_code: self.country_code.trim().to_owned(),
            pay_group_id: self.pay_group_id.trim().to_owned(),
            reconcile_person_id: person.map(|found| found.id.clone()),
            expected_person_version: person.map(|found| found.version),
            evidence_ref: self.evidence_ref.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireConsumeDraft {
    pub req: HireConsume,
    pub key: String,
}

pub fn plan_hire_consume(
    current: &Option<HireConsumeDraft>,
    workspace: &HireWorkspace,
    form: &HireConsumeForm,
) -> Option<HireConsumeDraft> {
    let req = form.request(workspace)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-hire-consume")?;
    Some(HireConsumeDraft { req, key })
}

fn hire_workspace_detail(workspace: &HireWorkspace) -> Element {
    let handoff = &workspace.handoff;
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Candidate" } dd { "{handoff.legal_name}" } }
            div { class: "ppl-field", dt { "Email" } dd { "{handoff.email}" } }
            div { class: "ppl-field", dt { "Job" } dd { "{handoff.job_title}" } }
            div {
                class: "ppl-field",
                dt { "Offer" }
                dd { "{money(handoff.base_amount_minor, &handoff.currency)} · start {handoff.start_date}" }
            }
            div {
                class: "ppl-field",
                dt { "Versions" }
                dd { "Offer v{handoff.offer_version} · Candidate v{handoff.candidate_version}" }
            }
            if let Some(receipt) = &workspace.receipt {
                div {
                    class: "ppl-field",
                    dt { "Consumption receipt" }
                    dd { "Consumed · person {receipt.person_id} · engagement {receipt.engagement_id}" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HireHandoffList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move { p.list_hire_handoffs().await }
    });
    let mut query = use_signal(String::new);
    let mut status_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let got = loaded.read();
    let rows_now = match view((*got).as_ref()) {
        View::Ready(rows) => rows.clone(),
        _ => Vec::new(),
    };
    let total = rows_now.len();
    let query_text = query.read().clone();
    let status_text = status_pick.read().clone();
    let filtered = filter_hire_handoffs(&rows_now, &query_text, &status_text);
    let filtered_total = filtered.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let page_rows = page_slice(&hire_handoff_rows(&filtered), page_now);
    let status_options = hire_handoff_states_of(&rows_now);
    let filtered_active = !query_text.trim().is_empty() || !status_text.trim().is_empty();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        status_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Accepted offers and HR onboarding", &holding_slug)}
            section { class: "ppl-card", aria_label: "Hire handoffs",
                h2 { class: "ppl-h2", "Hire handoffs" }
                p {
                    class: "ppl-muted",
                    "Review each accepted offer, choose a company pay group, and consume it into HR onboarding once. The original handoff and its consumption receipt stay immutable."
                }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_list),
                    View::Ready(_) => rsx! {
                        if total > 0 {
                            div { class: "ppl-filters", role: "search",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-hire-search", "Search handoffs" }
                                    input {
                                        id: "ppl-hire-search",
                                        class: "ppl-input",
                                        r#type: "search",
                                        placeholder: "Name, job, state or currency",
                                        value: "{query_text}",
                                        oninput: move |event| {
                                            query.set(event.value());
                                            page_no.set(0);
                                        },
                                    }
                                }
                                if status_options.len() > 1 {
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-hire-state", "State" }
                                        select {
                                            id: "ppl-hire-state",
                                            class: "ppl-input",
                                            value: "{status_text}",
                                            onchange: move |event| {
                                                status_pick.set(event.value());
                                                page_no.set(0);
                                            },
                                            option { value: "", "All states" }
                                            for state in status_options.clone() {
                                                option { key: "{state}", value: "{state}", "{state}" }
                                            }
                                        }
                                    }
                                }
                                if filtered_active {
                                    button {
                                        class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                        onclick: move |_| clear_filters.call(()),
                                        "Clear search"
                                    }
                                }
                            }
                            p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} handoffs" }
                        }
                        if total == 0 {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No accepted offers yet" }
                                p { class: "ppl-muted", "Accepted Talent offers awaiting HR consumption will appear here." }
                            }
                        }
                        if total > 0 && page_rows.is_empty() {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No handoffs match" }
                                p { class: "ppl-muted", "Try a different search or clear the filters." }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    onclick: move |_| clear_filters.call(()),
                                    "Clear search"
                                }
                            }
                        }
                        div { class: "ppl-rows",
                            for row in page_rows.clone() {
                                div { key: "{row.id}", class: "ppl-row",
                                    span {
                                        span { class: "ppl-row-title", "{row.title}" }
                                        span { class: "ppl-row-sub", "{row.sub}" }
                                    }
                                    span { class: "ppl-row-amount", "{row.amount}" }
                                }
                            }
                        }
                        {pager(filtered_total, page_now, prev_page, next_page)}
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HireHandoffRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_hire_workspace(&want).await }
    });
    let mut pg_name = use_signal(String::new);
    let mut pg_country = use_signal(|| "TH".to_owned());
    let mut pg_freq = use_signal(|| "monthly".to_owned());
    let mut pg_tz = use_signal(String::new);
    let mut pg_bps = use_signal(String::new);
    let mut pg_method = use_signal(String::new);
    let mut pg_held = use_signal(|| None::<HirePayGroupDraft>);
    let mut pg_note = use_signal(String::new);
    let second = port.clone();
    let created = use_resource(move || {
        let p = second.clone();
        async move {
            match pg_held.read().clone() {
                Some(draft) => {
                    let result = p.create_hire_pay_group(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut cs_group = use_signal(String::new);
    let mut cs_country = use_signal(|| "TH".to_owned());
    let mut cs_person = use_signal(String::new);
    let mut cs_evidence = use_signal(String::new);
    let mut cs_held = use_signal(|| None::<HireConsumeDraft>);
    let mut cs_note = use_signal(String::new);
    let third = port.clone();
    let consumed = use_resource(move || {
        let p = third.clone();
        async move {
            match cs_held.read().clone() {
                Some(draft) => {
                    let result = p.consume_hire_handoff(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let workspace_now = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let pg_held_now = pg_held.read().clone();
    let got_pg = created.read();
    let pg_paired = (*got_pg).clone().flatten();
    let pg_result = match (&pg_paired, &pg_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let pg_busy = pg_held_now.is_some() && pg_result.is_none();
    let pg_done = match &pg_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let pg_error = match &pg_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let pg_call_note = pg_note.read().clone();
    let cs_held_now = cs_held.read().clone();
    let got_cs = consumed.read();
    let cs_paired = (*got_cs).clone().flatten();
    let cs_result = match (&cs_paired, &cs_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let cs_busy = cs_held_now.is_some() && cs_result.is_none();
    let cs_done = match &cs_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let cs_error = match &cs_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let cs_call_note = cs_note.read().clone();
    let create_now = {
        let workspace_snap = workspace_now.clone();
        let created_res = created;
        Callback::new(move |_: ()| {
            if pg_held.read().is_some() && (*created_res.read()).is_none() {
                return;
            }
            pg_note.set(String::new());
            let Some(found) = workspace_snap.clone() else {
                return;
            };
            let mut form = HirePayGroupForm {
                name: pg_name.read().clone(),
                country_code: pg_country.read().clone(),
                currency: found.handoff.currency.clone(),
                frequency: pg_freq.read().clone(),
                timezone: pg_tz.read().clone(),
                overtime_bps: pg_bps.read().clone(),
                proration_method: pg_method.read().clone(),
            };
            let pg_held_now = pg_held.read().clone();
            match plan_hire_pay_group_create(&pg_held_now, &found, &form) {
                Some(draft) => {
                    pg_held.set(Some(draft));
                    let mut r = created_res;
                    r.restart();
                }
                None => {
                    form.currency = found.handoff.currency.clone();
                    pg_note.set(
                        form.error(&found)
                            .unwrap_or_else(|| "Review this pay group and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let consume_now = {
        let workspace_snap = workspace_now.clone();
        let consumed_res = consumed;
        Callback::new(move |_: ()| {
            if cs_held.read().is_some() && (*consumed_res.read()).is_none() {
                return;
            }
            cs_note.set(String::new());
            let Some(found) = workspace_snap.clone() else {
                return;
            };
            let form = HireConsumeForm {
                pay_group_id: cs_group.read().clone(),
                country_code: cs_country.read().clone(),
                reconcile_person_id: cs_person.read().clone(),
                evidence_ref: cs_evidence.read().clone(),
            };
            let cs_held_now = cs_held.read().clone();
            match plan_hire_consume(&cs_held_now, &found, &form) {
                Some(draft) => {
                    cs_held.set(Some(draft));
                    let mut r = consumed_res;
                    r.restart();
                }
                None => {
                    cs_note.set(
                        form.error(&found)
                            .unwrap_or_else(|| "Review this handoff and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let retry_pg = Callback::new(move |_: ()| {
        let mut r = created;
        r.restart();
    });
    let retry_cs = Callback::new(move |_: ()| {
        let mut r = consumed;
        r.restart();
    });
    let pg_name_text = pg_name.read().clone();
    let pg_country_text = pg_country.read().clone();
    let pg_freq_text = pg_freq.read().clone();
    let pg_tz_text = pg_tz.read().clone();
    let pg_bps_text = pg_bps.read().clone();
    let pg_method_text = pg_method.read().clone();
    let cs_group_text = cs_group.read().clone();
    let cs_country_text = cs_country.read().clone();
    let cs_person_text = cs_person.read().clone();
    let cs_evidence_text = cs_evidence.read().clone();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Accepted offer onboarding", &holding_slug)}
            section { class: "ppl-card", aria_label: "Hire handoff record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(found) => {
                        if !selected_hire_handoff(found, &id) {
                            rsx! { p { class: "ppl-muted", "Loading…" } }
                        } else {
                            rsx! {
                                {hire_workspace_detail(found)}
                                if let Some(note) = hire_purchase_note(found.purchase.as_ref()) {
                                    p { class: "ppl-muted", role: "note", "{note}" }
                                }
                                if !found.pay_groups.is_empty() {
                                    h3 { class: "ppl-h2", "Company pay groups" }
                                    div { class: "ppl-rows",
                                        for group in found.pay_groups.clone() {
                                            {
                                                let row = hire_pay_group_row(&group);
                                                rsx! {
                                                    div { key: "{row.id}", class: "ppl-row",
                                                        span {
                                                            span { class: "ppl-row-title", "{row.title}" }
                                                            span { class: "ppl-row-sub", "{row.sub}" }
                                                        }
                                                        span { class: "ppl-row-amount", "{row.amount}" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                if !found.people.is_empty() {
                                    h3 { class: "ppl-h2", "Matching HR identities" }
                                    div { class: "ppl-rows",
                                        for person in found.people.clone() {
                                            {
                                                let row = hire_person_row(&person);
                                                rsx! {
                                                    div { key: "{row.id}", class: "ppl-row",
                                                        span {
                                                            span { class: "ppl-row-title", "{row.title}" }
                                                            span { class: "ppl-row-sub", "{row.sub}" }
                                                        }
                                                        span { class: "ppl-row-amount", "{row.amount}" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                if can_create_hire_pay_group(found) {
                                    h3 { class: "ppl-h2", "Create the company pay group" }
                                    p { class: "ppl-muted", "No same-currency pay group exists yet. Creating one uses the handoff currency ({found.handoff.currency})." }
                                    div { class: "ppl-fields",
                                        div { class: "ppl-field",
                                            label { class: "ppl-label", r#for: "ppl-hire-pg-name", "Pay group name" }
                                            input {
                                                id: "ppl-hire-pg-name",
                                                class: "ppl-input",
                                                value: "{pg_name_text}",
                                                oninput: move |event| pg_name.set(event.value()),
                                            }
                                        }
                                        div { class: "ppl-field",
                                            label { class: "ppl-label", r#for: "ppl-hire-pg-country", "Country code" }
                                            input {
                                                id: "ppl-hire-pg-country",
                                                class: "ppl-input",
                                                value: "{pg_country_text}",
                                                oninput: move |event| pg_country.set(event.value()),
                                            }
                                        }
                                        div { class: "ppl-field",
                                            label { class: "ppl-label", r#for: "ppl-hire-pg-freq", "Frequency" }
                                            select {
                                                id: "ppl-hire-pg-freq",
                                                class: "ppl-input",
                                                value: "{pg_freq_text}",
                                                onchange: move |event| pg_freq.set(event.value()),
                                                option { value: "weekly", "Weekly" }
                                                option { value: "fortnightly", "Fortnightly" }
                                                option { value: "semimonthly", "Semimonthly" }
                                                option { value: "monthly", "Monthly" }
                                            }
                                        }
                                        div { class: "ppl-field",
                                            label { class: "ppl-label", r#for: "ppl-hire-pg-tz", "Timezone (optional)" }
                                            input {
                                                id: "ppl-hire-pg-tz",
                                                class: "ppl-input",
                                                placeholder: "Asia/Bangkok",
                                                value: "{pg_tz_text}",
                                                oninput: move |event| pg_tz.set(event.value()),
                                            }
                                        }
                                        div { class: "ppl-field",
                                            label { class: "ppl-label", r#for: "ppl-hire-pg-bps", "Overtime multiplier bps (optional)" }
                                            input {
                                                id: "ppl-hire-pg-bps",
                                                class: "ppl-input",
                                                r#type: "number",
                                                min: "10000",
                                                max: "50000",
                                                value: "{pg_bps_text}",
                                                oninput: move |event| pg_bps.set(event.value()),
                                            }
                                        }
                                        div { class: "ppl-field",
                                            label { class: "ppl-label", r#for: "ppl-hire-pg-method", "Proration (optional)" }
                                            select {
                                                id: "ppl-hire-pg-method",
                                                class: "ppl-input",
                                                value: "{pg_method_text}",
                                                onchange: move |event| pg_method.set(event.value()),
                                                option { value: "", "Server default" }
                                                option { value: "calendar_days", "Calendar days" }
                                                option { value: "none", "None" }
                                            }
                                        }
                                    }
                                    if !pg_call_note.is_empty() {
                                        p { class: "ppl-error", role: "alert", "{pg_call_note}" }
                                    }
                                    div { class: "ppl-form-actions",
                                        button {
                                            class: "ppl-btn",
                                            disabled: pg_busy,
                                            onclick: move |_| create_now.call(()),
                                            "Create pay group"
                                        }
                                    }
                                    if let Some(done) = &pg_done {
                                        p { class: "ppl-muted", aria_live: "polite", "Created pay group {done.id} ({done.currency})" }
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            onclick: move |_| retry.call(()),
                                            "Reload handoff"
                                        }
                                    }
                                    if let Some(error) = &pg_error {
                                        {fail_block(error, retry_pg)}
                                    }
                                }
                                if can_consume_hire_handoff(found) {
                                    h3 { class: "ppl-h2", "Consume into HR onboarding" }
                                    div { class: "ppl-fields",
                                        div { class: "ppl-field",
                                            label { class: "ppl-label", r#for: "ppl-hire-cs-group", "Company pay group" }
                                            select {
                                                id: "ppl-hire-cs-group",
                                                class: "ppl-input",
                                                value: "{cs_group_text}",
                                                onchange: move |event| cs_group.set(event.value()),
                                                option { value: "", "Choose a same-currency pay group" }
                                                for group in found.pay_groups.clone() {
                                                    option { key: "{group.id}", value: "{group.id}", "{group.name} · {group.frequency}" }
                                                }
                                            }
                                        }
                                        div { class: "ppl-field",
                                            label { class: "ppl-label", r#for: "ppl-hire-cs-country", "Country code" }
                                            input {
                                                id: "ppl-hire-cs-country",
                                                class: "ppl-input",
                                                value: "{cs_country_text}",
                                                oninput: move |event| cs_country.set(event.value()),
                                            }
                                        }
                                        div { class: "ppl-field",
                                            label { class: "ppl-label", r#for: "ppl-hire-cs-person", "HR identity reconciliation" }
                                            select {
                                                id: "ppl-hire-cs-person",
                                                class: "ppl-input",
                                                value: "{cs_person_text}",
                                                onchange: move |event| cs_person.set(event.value()),
                                                if found.people.is_empty() {
                                                    option { value: "", "Create a new HR identity" }
                                                }
                                                for person in found.people.clone() {
                                                    option { key: "{person.id}", value: "{person.id}", "{person.legal_name} · v{person.version}" }
                                                }
                                            }
                                        }
                                        div { class: "ppl-field",
                                            label { class: "ppl-label", r#for: "ppl-hire-cs-evidence", "Identity, acceptance and onboarding review evidence" }
                                            textarea {
                                                id: "ppl-hire-cs-evidence",
                                                class: "ppl-input",
                                                value: "{cs_evidence_text}",
                                                oninput: move |event| cs_evidence.set(event.value()),
                                            }
                                        }
                                    }
                                    if !cs_call_note.is_empty() {
                                        p { class: "ppl-error", role: "alert", "{cs_call_note}" }
                                    }
                                    div { class: "ppl-form-actions",
                                        button {
                                            class: "ppl-btn",
                                            disabled: cs_busy,
                                            onclick: move |_| consume_now.call(()),
                                            "Consume accepted offer"
                                        }
                                    }
                                    if let Some(done) = &cs_done {
                                        p { class: "ppl-muted", aria_live: "polite", "Consumed — person {done.person_id} · engagement {done.engagement_id}" }
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            onclick: move |_| retry.call(()),
                                            "Reload handoff"
                                        }
                                    }
                                    if let Some(error) = &cs_error {
                                        {fail_block(error, retry_cs)}
                                    }
                                }
                                if found.receipt.is_none()
                                    && !can_create_hire_pay_group(found)
                                    && !can_consume_hire_handoff(found)
                                {
                                    p { class: "ppl-muted", role: "note", "This handoff cannot be consumed yet. Its offer, candidate consent, retention or pay-group setup may still be incomplete." }
                                }
                            }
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

    fn facts(status: &str, engagement_status: Option<&str>) -> PersonDirectoryFacts {
        PersonDirectoryFacts {
            person_id: "person-1".to_owned(),
            version: 3,
            status: status.to_owned(),
            engagement_id: Some("eng-1".to_owned()),
            engagement_version: Some(2),
            engagement_status: engagement_status.map(str::to_owned),
            legal_name: "Ada Lovelace".to_owned(),
            preferred_name: Some("Ada".to_owned()),
            email: "ada@example.test".to_owned(),
            phone: None,
            work_email: Some("ada.work@example.test".to_owned()),
            work_phone: None,
            country_code: "TH".to_owned(),
            branch_id: "branch-1".to_owned(),
            department_id: Some("dep-1".to_owned()),
            job_title: "Engineer".to_owned(),
            worker_type: "employee".to_owned(),
            employment_type: "salaried".to_owned(),
            start_date: "2026-01-15".to_owned(),
            currency: "THB".to_owned(),
            manager_person_id: Some("person-9".to_owned()),
            level_id: Some("level-2".to_owned()),
            position_id: None,
        }
    }

    fn valid_form() -> PersonForm {
        PersonForm {
            legal_name: "Ada Lovelace".to_owned(),
            email: "ada@example.test".to_owned(),
            country_code: "TH".to_owned(),
            branch_id: "branch-1".to_owned(),
            job_title: "Engineer".to_owned(),
            worker_type: "employee".to_owned(),
            employment_type: "salaried".to_owned(),
            start_date: "2026-01-15".to_owned(),
            currency: "THB".to_owned(),
            ..PersonForm::default()
        }
    }

    #[test]
    fn person_form_from_facts_and_request() {
        let form = PersonForm::from_facts(&facts("active", Some("active")));
        assert!(form.ok(), "facts form must be valid: {:?}", form.error());
        let req = form.request();
        assert_eq!(req.legal_name, "Ada Lovelace");
        assert_eq!(req.work_email.as_deref(), Some("ada.work@example.test"));
        assert_eq!(req.position_id, None);
        assert_eq!(req.reason, None);
    }

    #[test]
    fn person_form_gates_match_server() {
        assert!(valid_form().ok());
        let mut form = valid_form();
        form.worker_type = "contractor".to_owned();
        assert!(!form.ok());
        let mut form = valid_form();
        form.employment_type = "contractor".to_owned();
        assert!(!form.ok());
        let mut form = valid_form();
        form.email = "ada@example".to_owned();
        assert!(!form.ok());
        let mut form = valid_form();
        form.reason = "No".to_owned();
        assert!(!form.ok());
        let mut form = valid_form();
        form.start_date = "2026-02-30".to_owned();
        assert!(!form.ok());
    }

    #[test]
    fn person_status_gates_match_non_beta_server_rules() {
        let active = facts("active", Some("active"));
        assert!(person_status_actions(&active).is_empty());
        assert!(!can_set_person_status(&active, "inactive"));
        assert!(!can_set_person_status(&active, "archived"));
        assert!(!can_set_person_status(&active, "active"));

        let ended = facts("active", Some("ended"));
        assert_eq!(person_status_actions(&ended), vec!["archived"]);

        let inactive = facts("inactive", Some("suspended"));
        assert_eq!(person_status_actions(&inactive), vec!["active"]);

        let archived = facts("archived", Some("ended"));
        assert_eq!(person_status_actions(&archived), vec!["active"]);

        let mut denied = facts("active", Some("ended"));
        denied.version = 0;
        assert!(!can_manage_person_directory(&denied));
        assert!(person_status_actions(&denied).is_empty());
    }

    #[test]
    fn plan_person_create_reuses_key_until_input_changes() {
        let form = valid_form();
        let first = plan_person_create(&None, &form).expect("draft");
        assert!(key_ok(&first.key));
        let again = plan_person_create(&Some(first.clone()), &form).expect("draft");
        assert_eq!(again.key, first.key);
        let mut changed = valid_form();
        changed.job_title = "Manager".to_owned();
        let reminted = plan_person_create(&Some(first.clone()), &changed).expect("draft");
        assert_ne!(reminted.key, first.key);
        let mut invalid = valid_form();
        invalid.email = "bad".to_owned();
        assert!(plan_person_create(&None, &invalid).is_none());
    }

    #[test]
    fn plan_person_update_gates() {
        let facts = facts("active", Some("active"));
        let form = PersonForm::from_facts(&facts);
        let draft = plan_person_update(&None, &facts, &form, "person-1").expect("draft");
        assert_eq!(draft.req.expected_version, 3);
        assert_eq!(draft.req.engagement_id.as_deref(), Some("eng-1"));
        assert_eq!(draft.req.expected_engagement_version, Some(2));
        assert!(plan_person_update(&None, &facts, &form, "person-2").is_none());

        let mut self_manager = form.clone();
        self_manager.manager_person_id = "person-1".to_owned();
        assert!(plan_person_update(&None, &facts, &self_manager, "person-1").is_none());

        let mut no_level_facts = facts.clone();
        no_level_facts.level_id = None;
        let mut no_level_form = PersonForm::from_facts(&no_level_facts);
        no_level_form.level_id = String::new();
        assert!(plan_person_update(&None, &no_level_facts, &no_level_form, "person-1").is_none());
        no_level_form.level_id = "level-9".to_owned();
        assert!(plan_person_update(&None, &no_level_facts, &no_level_form, "person-1").is_some());

        let again =
            plan_person_update(&Some(draft.clone()), &facts, &form, "person-1").expect("draft");
        assert_eq!(again.key, draft.key);
    }

    #[test]
    fn plan_person_status_gates() {
        let facts = facts("active", Some("ended"));
        let draft = plan_person_status(&None, &facts, "archived", "person-1").expect("draft");
        assert_eq!(draft.req.expected_version, 3);
        let again = plan_person_status(&Some(draft.clone()), &facts, "archived", "person-1")
            .expect("draft");
        assert_eq!(again.key, draft.key);
        assert!(plan_person_status(&None, &facts, "inactive", "person-1").is_none());
        assert!(plan_person_status(&None, &facts, "active", "person-1").is_none());
        assert!(plan_person_status(&None, &facts, "archived", "person-2").is_none());
    }

    fn hire_workspace(can_create: Option<bool>, with_group: bool) -> HireWorkspace {
        HireWorkspace {
            company_id: "co1".to_owned(),
            handoff: crate::port::HireHandoffDetail {
                id: "handoff-1".to_owned(),
                application_id: Some("app-1".to_owned()),
                offer_version: 2,
                candidate_version: 3,
                legal_name: "Ada Lovelace".to_owned(),
                email: "ada@example.test".to_owned(),
                job_title: "Engineer".to_owned(),
                currency: "THB".to_owned(),
                base_amount_minor: 5_000_000,
                start_date: "2026-02-01".to_owned(),
            },
            receipt: None,
            pay_groups: if with_group {
                vec![HirePayGroupOption {
                    id: "pg-1".to_owned(),
                    name: "Standard".to_owned(),
                    currency: "THB".to_owned(),
                    frequency: "monthly".to_owned(),
                }]
            } else {
                Vec::new()
            },
            people: vec![HirePersonMatch {
                id: "person-1".to_owned(),
                legal_name: "Ada Lovelace".to_owned(),
                version: 4,
                status: "active".to_owned(),
                merged_into_id: None,
            }],
            can_consume: true,
            can_create_pay_group: can_create,
            purchase: None,
        }
    }

    fn hire_pg_form() -> HirePayGroupForm {
        HirePayGroupForm {
            name: "Standard THB".to_owned(),
            country_code: "TH".to_owned(),
            currency: "THB".to_owned(),
            frequency: "monthly".to_owned(),
            ..HirePayGroupForm::default()
        }
    }

    fn hire_consume_form() -> HireConsumeForm {
        HireConsumeForm {
            pay_group_id: "pg-1".to_owned(),
            country_code: "TH".to_owned(),
            reconcile_person_id: "person-1".to_owned(),
            evidence_ref: "identity acceptance onboarding evidence".to_owned(),
        }
    }

    #[test]
    fn hire_gate_and_plan_matrix() {
        let no_group = hire_workspace(Some(true), false);
        assert!(can_create_hire_pay_group(&no_group));
        assert!(can_consume_hire_handoff(&no_group));
        let grouped = hire_workspace(Some(true), true);
        assert!(!can_create_hire_pay_group(&grouped));
        assert!(can_consume_hire_handoff(&grouped));
        assert!(!can_create_hire_pay_group(&hire_workspace(None, false)));
        assert!(!can_create_hire_pay_group(&hire_workspace(
            Some(false),
            false
        )));

        let mut read_only = hire_workspace(Some(true), false);
        read_only.purchase = Some(HirePurchase {
            new_work: false,
            settle_existing: true,
            history: true,
            revision: "rev-1".to_owned(),
        });
        assert!(!can_create_hire_pay_group(&read_only));
        assert!(hire_purchase_note(read_only.purchase.as_ref()).is_some());

        let form = hire_pg_form();
        let draft = plan_hire_pay_group_create(&None, &no_group, &form).expect("draft");
        assert_eq!(draft.req.expected_offer_version, 2);
        assert_eq!(draft.req.expected_candidate_version, 3);
        let again = plan_hire_pay_group_create(&Some(draft.clone()), &no_group, &form)
            .expect("replay draft");
        assert_eq!(again.key, draft.key);
        let mut changed = form.clone();
        changed.name = "Other THB".to_owned();
        let reminted = plan_hire_pay_group_create(&Some(draft.clone()), &no_group, &changed)
            .expect("changed draft");
        assert_ne!(reminted.key, draft.key);

        let mut bad = form.clone();
        bad.currency = "EUR".to_owned();
        assert!(plan_hire_pay_group_create(&None, &no_group, &bad).is_none());
        let mut bad = form.clone();
        bad.overtime_bps = "9000".to_owned();
        assert!(plan_hire_pay_group_create(&None, &no_group, &bad).is_none());
        assert!(plan_hire_pay_group_create(&None, &grouped, &form).is_none());

        let consume_form = hire_consume_form();
        assert!(plan_hire_consume(&None, &grouped, &consume_form).is_some());
        let draft = plan_hire_consume(&None, &grouped, &consume_form).expect("consume draft");
        assert_eq!(draft.req.expected_person_version, Some(4));
        let again = plan_hire_consume(&Some(draft.clone()), &grouped, &consume_form)
            .expect("consume replay");
        assert_eq!(again.key, draft.key);

        let mut unreconciled = consume_form.clone();
        unreconciled.reconcile_person_id = String::new();
        assert!(plan_hire_consume(&None, &grouped, &unreconciled).is_none());

        let mut short_evidence = consume_form.clone();
        short_evidence.evidence_ref = "short".to_owned();
        assert!(plan_hire_consume(&None, &grouped, &short_evidence).is_none());

        let consumed = {
            let mut ws = hire_workspace(Some(true), true);
            ws.receipt = Some(crate::port::HireReceipt {
                id: "receipt-1".to_owned(),
                person_id: "person-1".to_owned(),
                engagement_id: "eng-1".to_owned(),
                compensation_id: "comp-1".to_owned(),
                source_offer_version: 2,
                source_candidate_version: 3,
                created_at: 1796400000000,
            });
            ws.can_consume = false;
            ws
        };
        assert!(!can_consume_hire_handoff(&consumed));
        assert!(plan_hire_consume(&None, &consumed, &consume_form).is_none());
    }

    #[test]
    fn hire_queue_rows_and_filter() {
        let row = crate::port::HireHandoffQueueRow {
            id: "handoff-1".to_owned(),
            offer_id: "offer-1".to_owned(),
            company_id: "co1".to_owned(),
            branch_id: "branch-1".to_owned(),
            department_id: None,
            candidate_id: "cand-1".to_owned(),
            source_offer_version: 2,
            status: "accepted".to_owned(),
            created_at: 1796400000000,
            application_id: "app-1".to_owned(),
            currency: "THB".to_owned(),
            base_amount_minor: 5_000_000,
            start_date: "2026-02-01".to_owned(),
            offer_version: 2,
            legal_name: "Ada Lovelace".to_owned(),
            candidate_version: 3,
            candidate_status: "active".to_owned(),
            job_title: "Engineer".to_owned(),
            receipt_id: None,
            person_id: None,
            engagement_id: None,
        };
        let rendered = hire_handoff_row(&row);
        assert_eq!(rendered.title, "Ada Lovelace");
        assert_eq!(rendered.amount, "50,000.00 THB");
        assert_eq!(filter_hire_handoffs(&[row.clone()], "ada", "").len(), 1);
        assert_eq!(
            filter_hire_handoffs(&[row.clone()], "ada", "pending").len(),
            0
        );
        assert_eq!(hire_handoff_states_of(&[row]), vec!["accepted".to_owned()]);
    }

    fn pack(status: &str, version: i64) -> CountryPack {
        CountryPack {
            id: "pack-1".to_owned(),
            country_code: "TH".to_owned(),
            version: "TH-2026-10-02-r1".to_owned(),
            status: status.to_owned(),
            effective_from: Some("2026-01-01".to_owned()),
            effective_to: Some("2026-12-31".to_owned()),
            adapter_id: Some("thai-payroll-v1".to_owned()),
            source_digest: None,
            record_version: version,
            export_formats: vec!["csv".to_owned()],
            validated_by: None,
            updated_at: "2026-10-02T00:00:00Z".to_owned(),
        }
    }

    fn pack_create_form() -> CountryPackCreateForm {
        CountryPackCreateForm {
            country_code: " th ".to_owned(),
            version: " TH-2026-10-02-r1 ".to_owned(),
            rules: r#"{"a":1}"#.to_owned(),
            export_formats: "csv, xml".to_owned(),
        }
    }

    #[test]
    fn country_pack_gate_and_plan_matrix() {
        let testing = pack("testing", 1);
        assert_eq!(country_pack_next_status(&testing), Some("validated"));
        assert!(can_transition_country_pack(&testing, "validated"));
        assert!(!can_transition_country_pack(&testing, "active"));
        assert!(!can_transition_country_pack(&testing, "superseded"));
        assert!(!can_transition_country_pack(&testing, "testing"));
        let active = pack("active", 3);
        assert_eq!(country_pack_next_status(&active), Some("superseded"));
        assert!(can_transition_country_pack(&active, "superseded"));
        let done = pack("superseded", 4);
        assert_eq!(country_pack_next_status(&done), None);
        assert!(!can_transition_country_pack(&done, "active"));

        let form = pack_create_form();
        assert!(form.ok());
        let req = form.request().expect("request");
        assert_eq!(req.country_code, "TH");
        assert_eq!(req.version, "TH-2026-10-02-r1");
        assert_eq!(req.export_formats, vec!["csv".to_owned(), "xml".to_owned()]);

        let mut bad = pack_create_form();
        bad.country_code = "THA".to_owned();
        assert!(bad.error().is_some());
        let mut bad = pack_create_form();
        bad.rules = "[1]".to_owned();
        assert!(bad.error().is_some());
        let mut bad = pack_create_form();
        bad.rules = "not json".to_owned();
        assert!(bad.error().is_some());
        let mut bad = pack_create_form();
        bad.export_formats = "x".repeat(81);
        assert!(bad.error().is_some());

        let held = plan_country_pack_create(&None, &pack_create_form()).expect("draft");
        assert!(key_ok(&held.key));
        let again = plan_country_pack_create(&Some(held.clone()), &pack_create_form())
            .expect("reused draft");
        assert_eq!(again.key, held.key);
        let mut changed = pack_create_form();
        changed.version = "TH-2027-01-01-r1".to_owned();
        let reminted = plan_country_pack_create(&Some(held.clone()), &changed).expect("reminted");
        assert_ne!(reminted.key, held.key);

        let tform = CountryPackTransitionForm {
            status: "validated".to_owned(),
            proof: " checked ".to_owned(),
        };
        assert!(tform.ok(&testing));
        let treq = tform.request(&testing).expect("transition request");
        assert_eq!(treq.expected_version, 1);
        assert_eq!(treq.proof, "checked");
        let wrong = CountryPackTransitionForm {
            status: "active".to_owned(),
            proof: "checked".to_owned(),
        };
        assert!(wrong.error(&testing).is_some());
        let empty_proof = CountryPackTransitionForm {
            status: "validated".to_owned(),
            proof: " ".to_owned(),
        };
        assert!(empty_proof.error(&testing).is_some());

        let theld = plan_country_pack_transition(&None, &testing, &tform).expect("transition draft");
        assert!(key_ok(&theld.key));
        let tagain = plan_country_pack_transition(&Some(theld.clone()), &testing, &tform)
            .expect("reused transition draft");
        assert_eq!(tagain.key, theld.key);
    }

    #[test]
    fn country_pack_rows_filter_and_selection() {
        let row = country_pack_row(&pack("testing", 1));
        assert_eq!(row.title, "TH · TH-2026-10-02-r1");
        assert_eq!(row.amount, "record v1");
        let packs = vec![pack("testing", 1), pack("active", 2)];
        assert_eq!(country_pack_rows(&packs).len(), 2);
        assert_eq!(
            country_pack_statuses_of(&packs),
            vec!["active".to_owned(), "testing".to_owned()]
        );
        assert_eq!(filter_country_packs(&packs, "thai", "").len(), 2);
        assert_eq!(filter_country_packs(&packs, "", "active").len(), 1);
        assert_eq!(filter_country_packs(&packs, "zzz", "").len(), 0);
        assert_eq!(
            selected_country_pack(&packs, "pack-1").map(|found| found.status.as_str()),
            Some("testing")
        );
        assert!(selected_country_pack(&packs, "pack-9").is_none());
    }

    fn time_create_form() -> TimeEntryCreateForm {
        TimeEntryCreateForm {
            engagement_id: "eng-1".to_owned(),
            work_date: "2026-09-03".to_owned(),
            regular_hours: "8".to_owned(),
            overtime_hours: "1.5".to_owned(),
            note: "Site work".to_owned(),
        }
    }

    fn time_update_form() -> TimeEntryUpdateForm {
        TimeEntryUpdateForm {
            id: "time-1".to_owned(),
            work_date: "2026-09-03".to_owned(),
            regular_hours: "7.5".to_owned(),
            overtime_hours: String::new(),
            note: "Corrected hours".to_owned(),
            expected_version: "1".to_owned(),
            attachment_set_ids: "set-1, set-2".to_owned(),
        }
    }

    fn time_review_form() -> TimeEntryReviewForm {
        TimeEntryReviewForm {
            id: "time-1".to_owned(),
            expected_version: "2".to_owned(),
            reason: " Hours do not match ".to_owned(),
        }
    }

    #[test]
    fn time_entry_create_form_gates_match_server() {
        let form = time_create_form();
        assert!(form.error().is_none());
        let req = form.request().expect("create request");
        assert_eq!(req.regular_hours, 8.0);
        assert_eq!(req.overtime_hours, 1.5);

        let mut no_overtime = form.clone();
        no_overtime.overtime_hours = String::new();
        assert_eq!(
            no_overtime.request().expect("create request").overtime_hours,
            0.0
        );

        let mut bad_date = form.clone();
        bad_date.work_date = "2026-02-30".to_owned();
        assert!(bad_date.error().is_some());
        assert_eq!(bad_date.request(), None);

        let mut bad_hours = form.clone();
        bad_hours.regular_hours = "25".to_owned();
        assert!(bad_hours.error().is_some());

        let mut long_day = form.clone();
        long_day.regular_hours = "20".to_owned();
        long_day.overtime_hours = "5".to_owned();
        assert!(long_day.error().is_some());

        let mut no_hours = form.clone();
        no_hours.regular_hours = "0".to_owned();
        no_hours.overtime_hours = "0".to_owned();
        assert!(no_hours.error().is_some());

        let mut bad_text = form.clone();
        bad_text.regular_hours = "eight".to_owned();
        assert!(bad_text.error().is_some());

        let mut long_note = form.clone();
        long_note.note = "x".repeat(501);
        assert!(long_note.error().is_some());
    }

    #[test]
    fn time_entry_update_form_gates_and_attachments() {
        let form = time_update_form();
        assert!(form.error().is_none());
        let req = form.request().expect("update request");
        assert_eq!(req.expected_version, 1);
        assert_eq!(req.overtime_hours, 0.0);
        assert_eq!(
            req.attachment_set_ids,
            vec!["set-1".to_owned(), "set-2".to_owned()]
        );

        let mut bad_version = form.clone();
        bad_version.expected_version = "0".to_owned();
        assert!(bad_version.error().is_some());

        let mut bad_id = form.clone();
        bad_id.id = "bad id".to_owned();
        assert!(bad_id.error().is_some());

        let mut many = form.clone();
        many.attachment_set_ids = (0..21)
            .map(|index| format!("set-{index}"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(many.error().is_some());
    }

    #[test]
    fn time_entry_review_form_gates_match_server() {
        let form = time_review_form();
        assert!(form.approve_error().is_none());
        assert!(form.reject_error().is_none());
        assert_eq!(form.approve_request().expect("approve").expected_version, 2);
        assert_eq!(
            form.reject_request().expect("reject").reason,
            "Hours do not match"
        );

        let mut no_reason = form.clone();
        no_reason.reason = " ab ".to_owned();
        assert!(no_reason.approve_error().is_none());
        assert!(no_reason.reject_error().is_some());
        assert_eq!(no_reason.reject_request(), None);

        let mut bad_version = form.clone();
        bad_version.expected_version = "x".to_owned();
        assert!(bad_version.approve_error().is_some());
        assert!(bad_version.reject_error().is_some());
    }

    #[test]
    fn time_entry_plans_reuse_key_until_input_changes() {
        let form = time_create_form();
        let draft = plan_time_entry_create(&None, &form).expect("create draft");
        assert!(key_ok(&draft.key));
        let again = plan_time_entry_create(&Some(draft.clone()), &form).expect("reused draft");
        assert_eq!(again.key, draft.key);

        let mut changed = form.clone();
        changed.regular_hours = "7".to_owned();
        let reminted = plan_time_entry_create(&Some(draft.clone()), &changed).expect("reminted");
        assert_ne!(reminted.key, draft.key);
        assert_eq!(reminted.req.regular_hours, 7.0);

        let uform = time_update_form();
        let udraft = plan_time_entry_update(&None, &uform).expect("update draft");
        assert!(key_ok(&udraft.key));
        let uagain =
            plan_time_entry_update(&Some(udraft.clone()), &uform).expect("reused update");
        assert_eq!(uagain.key, udraft.key);

        let rform = time_review_form();
        let rj = plan_time_entry_reject(&None, &rform).expect("reject draft");
        assert!(key_ok(&rj.key));
        let rj_again =
            plan_time_entry_reject(&Some(rj.clone()), &rform).expect("reused reject");
        assert_eq!(rj_again.key, rj.key);

        let app = plan_time_entry_approve(&None, &rform).expect("approve draft");
        assert!(key_ok(&app.key));
        assert_ne!(app.key, rj.key);
        let app_again =
            plan_time_entry_approve(&Some(app.clone()), &rform).expect("reused approve");
        assert_eq!(app_again.key, app.key);

        let mut bad = form.clone();
        bad.work_date = "2026-13-01".to_owned();
        assert_eq!(plan_time_entry_create(&None, &bad), None);
    }

    fn run_detail(state: &str, mode: &str, version: i64) -> RunDetail {
        RunDetail {
            id: "run-1".to_owned(),
            state: state.to_owned(),
            mode: mode.to_owned(),
            version,
            input_digest: Some("a".repeat(64)),
            submitted_by: None,
            approved_by: None,
            posted_by: None,
            adjustment_of_run_id: None,
        }
    }

    #[test]
    fn run_lifecycle_gates_match_server_states() {
        let draft = run_detail("draft", "preview", 1);
        assert!(can_calculate_run(&draft));
        assert!(!can_submit_run_review(&draft));
        assert!(!can_post_run(&draft));
        assert!(can_cancel_run(&draft));

        let preview = run_detail("preview", "production", 2);
        assert!(can_calculate_run(&preview));
        assert!(can_submit_run_review(&preview));
        assert!(!can_post_run(&preview));
        assert!(can_cancel_run(&preview));

        let mut no_digest = preview.clone();
        no_digest.input_digest = None;
        assert!(!can_submit_run_review(&no_digest));

        let in_review = run_detail("in_review", "production", 3);
        assert!(!can_calculate_run(&in_review));
        assert!(!can_submit_run_review(&in_review));
        assert!(!can_post_run(&in_review));
        assert!(!can_cancel_run(&in_review));

        let mut approved = run_detail("approved", "production", 4);
        approved.submitted_by = Some("preparer-1".to_owned());
        approved.approved_by = Some("reviewer-1".to_owned());
        assert!(can_post_run(&approved));
        assert!(!can_cancel_run(&approved));

        let mut self_approved = approved.clone();
        self_approved.approved_by = Some("preparer-1".to_owned());
        assert!(!can_post_run(&self_approved));

        let final_pay = run_detail("draft", "final_pay", 1);
        assert!(can_calculate_run(&final_pay));
        assert!(!can_cancel_run(&final_pay));

        let mut adjustment = run_detail("draft", "preview", 1);
        adjustment.adjustment_of_run_id = Some("run-0".to_owned());
        assert!(!can_calculate_run(&adjustment));

        let mut submitted = run_detail("preview", "preview", 2);
        submitted.submitted_by = Some("preparer-1".to_owned());
        assert!(!can_cancel_run(&submitted));

        let zero = run_detail("draft", "preview", 0);
        assert!(!can_calculate_run(&zero));
        assert!(!can_cancel_run(&zero));
    }

    #[test]
    fn run_lifecycle_plans_validate_and_reuse_keys() {
        let preview = run_detail("preview", "production", 2);
        let calc = plan_run_calculate(&None, &preview, "run-1").expect("calc draft");
        assert!(key_ok(&calc.key));
        let calc_again =
            plan_run_calculate(&Some(calc.clone()), &preview, "run-1").expect("reused calc");
        assert_eq!(calc_again.key, calc.key);
        assert_eq!(plan_run_calculate(&None, &preview, "run-2"), None);

        let submit = plan_run_submit_review(&None, &preview, "run-1").expect("submit draft");
        assert!(key_ok(&submit.key));
        assert_eq!(submit.req.expected_version, 2);
        assert_eq!(submit.req.input_digest, "a".repeat(64));
        let submit_again =
            plan_run_submit_review(&Some(submit.clone()), &preview, "run-1").expect("reused submit");
        assert_eq!(submit_again.key, submit.key);

        let cancel = plan_run_cancel(&None, &preview, "run-1", "  Duplicate run created in error  ")
            .expect("cancel draft");
        assert_eq!(cancel.req.reason, "Duplicate run created in error");
        assert_eq!(plan_run_cancel(&None, &preview, "run-1", "short"), None);
        let cancel_again = plan_run_cancel(
            &Some(cancel.clone()),
            &preview,
            "run-1",
            "Duplicate run created in error",
        )
        .expect("reused cancel");
        assert_eq!(cancel_again.key, cancel.key);

        let mut approved = run_detail("approved", "production", 4);
        approved.submitted_by = Some("preparer-1".to_owned());
        approved.approved_by = Some("reviewer-1".to_owned());
        let post = plan_run_post(&None, &approved, "run-1", "").expect("post draft");
        assert_eq!(post.req.entry_date, None);
        assert_eq!(plan_run_post(&None, &approved, "run-1", "2026-02-30"), None);
        let dated =
            plan_run_post(&Some(post.clone()), &approved, "run-1", "2026-02-10").expect("dated post");
        assert_eq!(dated.req.entry_date.as_deref(), Some("2026-02-10"));
        assert_ne!(dated.key, post.key);
    }
}

pub fn advance_row(item: &AdvanceItem) -> Row {
    Row {
        id: item.id.clone(),
        title: if item.legal_name.trim().is_empty() {
            item.id.clone()
        } else {
            item.legal_name.clone()
        },
        sub: join_bits(&[
            &item.status,
            &item.job_title,
            &item.first_deduction_period,
        ]),
        amount: money(item.amount_minor, &item.currency),
    }
}

pub fn advance_rows(workspace: &AdvanceWorkspace) -> Vec<Row> {
    workspace.items.iter().map(advance_row).collect()
}

pub fn advance_states_of(workspace: &AdvanceWorkspace) -> Vec<String> {
    distinct(workspace.items.iter().map(|item| item.status.clone()))
}

pub fn filter_advances(
    workspace: &AdvanceWorkspace,
    query: &str,
    state: &str,
) -> Vec<AdvanceItem> {
    let needle = query.trim().to_lowercase();
    let state = state.trim();
    workspace
        .items
        .iter()
        .filter(|item| state.is_empty() || item.status.eq_ignore_ascii_case(state))
        .filter(|item| {
            needle.is_empty()
                || [
                    item.id.as_str(),
                    item.legal_name.as_str(),
                    item.job_title.as_str(),
                    item.status.as_str(),
                    item.currency.as_str(),
                    item.reason.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_advance<'a>(workspace: &'a AdvanceWorkspace, id: &str) -> Option<&'a AdvanceItem> {
    workspace.items.iter().find(|item| item.id == id)
}

pub fn advance_option<'a>(
    workspace: &'a AdvanceWorkspace,
    engagement_id: &str,
) -> Option<&'a AdvanceOption> {
    workspace
        .options
        .iter()
        .find(|option| option.engagement_id == engagement_id.trim())
}

pub fn can_request_advance(workspace: &AdvanceWorkspace, engagement_id: &str) -> bool {
    advance_option(workspace, engagement_id).is_some()
}

pub fn can_decide_advance(item: &AdvanceItem, action: &str) -> bool {
    item.status == "pending" && ADVANCE_DECIDE_ACTIONS.contains(&action.trim())
}

pub fn advance_decide_actions(item: &AdvanceItem) -> Vec<&'static str> {
    if item.status != "pending" {
        return Vec::new();
    }
    ADVANCE_DECIDE_ACTIONS.to_vec()
}

fn amount_minor_of(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    if !digits(whole)
        || !(fraction.is_empty() || (1..=2).contains(&fraction.len()) && digits(fraction))
    {
        return None;
    }
    let mut padded = fraction.to_owned();
    while padded.len() < 2 {
        padded.push('0');
    }
    let minor = whole.parse::<i128>().ok()?.checked_mul(100)? + padded.parse::<i128>().ok()?;
    i64::try_from(minor).ok()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdvanceRequestForm {
    pub engagement_id: String,
    pub amount: String,
    pub installment_count: String,
    pub first_deduction_period: String,
    pub reason: String,
}

impl AdvanceRequestForm {
    pub fn error(&self, workspace: &AdvanceWorkspace) -> Option<String> {
        if !can_request_advance(workspace, &self.engagement_id) {
            return Some("Choose the current employee for this advance.".to_owned());
        }
        match amount_minor_of(&self.amount) {
            Some(minor) if minor > 0 => {}
            _ => return Some("Enter an advance amount greater than zero.".to_owned()),
        }
        match self.installment_count.trim().parse::<i64>() {
            Ok(count) if (1..=24).contains(&count) => {}
            _ => return Some("Choose between 1 and 24 installments.".to_owned()),
        }
        if !valid_date(self.first_deduction_period.trim()) {
            return Some("Choose the first deduction period date.".to_owned());
        }
        let reason = self.reason.trim();
        if !(3..=2000).contains(&reason.chars().count()) {
            return Some("Enter a reason between 3 and 2000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self, workspace: &AdvanceWorkspace) -> bool {
        self.error(workspace).is_none()
    }

    pub fn request(&self, workspace: &AdvanceWorkspace) -> Option<AdvanceRequest> {
        if !self.ok(workspace) {
            return None;
        }
        let option = advance_option(workspace, &self.engagement_id)?;
        Some(AdvanceRequest {
            engagement_id: option.engagement_id.clone(),
            amount: self.amount.trim().to_owned(),
            installment_count: self.installment_count.trim().parse().ok()?,
            first_deduction_period: self.first_deduction_period.trim().to_owned(),
            currency: option.currency.clone(),
            reason: self.reason.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdvanceRequestDraft {
    pub req: AdvanceRequest,
    pub key: String,
}

pub fn plan_advance_request(
    current: &Option<AdvanceRequestDraft>,
    workspace: &AdvanceWorkspace,
    form: &AdvanceRequestForm,
) -> Option<AdvanceRequestDraft> {
    let req = form.request(workspace)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payroll-advance")?;
    Some(AdvanceRequestDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdvanceDecideForm {
    pub action: String,
    pub reason: String,
}

impl AdvanceDecideForm {
    pub fn error(&self, item: &AdvanceItem) -> Option<String> {
        if !can_decide_advance(item, &self.action) {
            return Some("This advance cannot take that decision now.".to_owned());
        }
        let reason = self.reason.trim();
        if !(3..=2000).contains(&reason.chars().count()) {
            return Some("Enter a reason between 3 and 2000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self, item: &AdvanceItem) -> bool {
        self.error(item).is_none()
    }

    pub fn request(&self, item: &AdvanceItem) -> Option<AdvanceDecision> {
        if !self.ok(item) {
            return None;
        }
        Some(AdvanceDecision {
            id: item.id.clone(),
            action: self.action.trim().to_owned(),
            expected_version: item.version,
            reason: self.reason.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdvanceDecideDraft {
    pub req: AdvanceDecision,
    pub key: String,
}

pub fn plan_advance_decide(
    current: &Option<AdvanceDecideDraft>,
    item: &AdvanceItem,
    form: &AdvanceDecideForm,
) -> Option<AdvanceDecideDraft> {
    let req = form.request(item)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payroll-advance-decide")?;
    Some(AdvanceDecideDraft { req, key })
}

fn advance_detail(item: &AdvanceItem) -> Element {
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Employee" } dd { "{item.legal_name}" } }
            div { class: "ppl-field", dt { "Amount" } dd { "{money(item.amount_minor, &item.currency)}" } }
            div { class: "ppl-field", dt { "Installments" } dd { "{item.installment_count} from {item.first_deduction_period}" } }
            div { class: "ppl-field", dt { "Status" } dd { "{item.status} · version {item.version}" } }
            div { class: "ppl-field", dt { "Reason" } dd { "{item.reason}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn AdvanceList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move { p.list_advances().await }
    });
    let mut query = use_signal(String::new);
    let mut state_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let mut f_engagement = use_signal(String::new);
    let mut f_amount = use_signal(String::new);
    let mut f_count = use_signal(|| "3".to_owned());
    let mut f_first = use_signal(String::new);
    let mut f_reason = use_signal(String::new);
    let mut held = use_signal(|| None::<AdvanceRequestDraft>);
    let mut note = use_signal(String::new);
    let second = port.clone();
    let sent = use_resource(move || {
        let p = second.clone();
        async move {
            match held.read().clone() {
                Some(draft) => {
                    let result = p.request_advance(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = loaded.read();
    let workspace_now = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let total = workspace_now.as_ref().map(|found| found.items.len()).unwrap_or(0);
    let query_text = query.read().clone();
    let state_text = state_pick.read().clone();
    let filtered = workspace_now
        .as_ref()
        .map(|found| filter_advances(found, &query_text, &state_text))
        .unwrap_or_default();
    let filtered_total = filtered.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let page_rows = page_slice(&filtered.iter().map(advance_row).collect::<Vec<_>>(), page_now);
    let state_options = workspace_now
        .as_ref()
        .map(advance_states_of)
        .unwrap_or_default();
    let filtered_active = !query_text.trim().is_empty() || !state_text.trim().is_empty();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        state_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let held_now = held.read().clone();
    let got_sent = sent.read();
    let paired = (*got_sent).clone().flatten();
    let result_now = match (&paired, &held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let busy = held_now.is_some() && result_now.is_none();
    let done_text = match &result_now {
        Some(Ok(done)) => Some(format!("Advance requested · {} · version {}", done.id, done.version)),
        _ => None,
    };
    let error_text = match &result_now {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let submit = {
        let workspace_snap = workspace_now.clone();
        let sent_res = sent;
        Callback::new(move |_: ()| {
            if held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            note.set(String::new());
            let Some(found) = workspace_snap.clone() else {
                return;
            };
            let form = AdvanceRequestForm {
                engagement_id: f_engagement.read().clone(),
                amount: f_amount.read().clone(),
                installment_count: f_count.read().clone(),
                first_deduction_period: f_first.read().clone(),
                reason: f_reason.read().clone(),
            };
            let held_now = held.read().clone();
            match plan_advance_request(&held_now, &found, &form) {
                Some(draft) => {
                    held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    note.set(
                        form.error(&found)
                            .unwrap_or_else(|| "Review this advance and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let f_engagement_text = f_engagement.read().clone();
    let f_amount_text = f_amount.read().clone();
    let f_count_text = f_count.read().clone();
    let f_first_text = f_first.read().clone();
    let f_reason_text = f_reason.read().clone();
    let note_text = note.read().clone();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Payroll advances", &holding_slug)}
            section { class: "ppl-card", aria_label: "Payroll advances",
                h2 { class: "ppl-h2", "Payroll advances" }
                p { class: "ppl-muted", "Request an advance against confirmed pay, then a different payroll approver decides it. Approved advances repay in monthly installments from the first deduction period." }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_list),
                    View::Ready(_) => rsx! {
                        if total > 0 {
                            div { class: "ppl-filters", role: "search",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-advance-search", "Search advances" }
                                    input {
                                        id: "ppl-advance-search",
                                        class: "ppl-input",
                                        r#type: "search",
                                        placeholder: "Name, job, state or currency",
                                        value: "{query_text}",
                                        oninput: move |event| {
                                            query.set(event.value());
                                            page_no.set(0);
                                        },
                                    }
                                }
                                if state_options.len() > 1 {
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-advance-state", "State" }
                                        select {
                                            id: "ppl-advance-state",
                                            class: "ppl-input",
                                            value: "{state_text}",
                                            onchange: move |event| {
                                                state_pick.set(event.value());
                                                page_no.set(0);
                                            },
                                            option { value: "", "All states" }
                                            for state in state_options.clone() {
                                                option { key: "{state}", value: "{state}", "{state}" }
                                            }
                                        }
                                    }
                                }
                                if filtered_active {
                                    button {
                                        class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                        onclick: move |_| clear_filters.call(()),
                                        "Clear search"
                                    }
                                }
                            }
                            p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} advances" }
                        }
                        if total == 0 {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No advances yet" }
                                p { class: "ppl-muted", "Advance requests from your payroll scope will appear here." }
                            }
                        }
                        if total > 0 && page_rows.is_empty() {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No advances match" }
                                p { class: "ppl-muted", "Try a different search or clear the filters." }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    onclick: move |_| clear_filters.call(()),
                                    "Clear search"
                                }
                            }
                        }
                        div { class: "ppl-rows",
                            for row in page_rows.clone() {
                                div { key: "{row.id}", class: "ppl-row",
                                    span {
                                        span { class: "ppl-row-title", "{row.title}" }
                                        span { class: "ppl-row-sub", "{row.sub}" }
                                    }
                                    span { class: "ppl-row-amount", "{row.amount}" }
                                }
                            }
                        }
                        {pager(filtered_total, page_now, prev_page, next_page)}
                        if let Some(found) = &workspace_now {
                            if !found.options.is_empty() {
                                h3 { class: "ppl-h2", "Request an advance" }
                                div { class: "ppl-filters",
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-advance-engagement", "Employee" }
                                        select {
                                            id: "ppl-advance-engagement",
                                            class: "ppl-input",
                                            value: "{f_engagement_text}",
                                            onchange: move |event| f_engagement.set(event.value()),
                                            option { value: "", "Choose employee" }
                                            for option in found.options.clone() {
                                                option { key: "{option.engagement_id}", value: "{option.engagement_id}", "{option.legal_name} · {option.currency}" }
                                            }
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-advance-amount", "Amount" }
                                        input {
                                            id: "ppl-advance-amount",
                                            class: "ppl-input",
                                            r#type: "text",
                                            inputmode: "decimal",
                                            value: "{f_amount_text}",
                                            oninput: move |event| f_amount.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-advance-count", "Installments" }
                                        input {
                                            id: "ppl-advance-count",
                                            class: "ppl-input",
                                            r#type: "text",
                                            inputmode: "numeric",
                                            value: "{f_count_text}",
                                            oninput: move |event| f_count.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-advance-first", "First deduction" }
                                        input {
                                            id: "ppl-advance-first",
                                            class: "ppl-input",
                                            r#type: "date",
                                            value: "{f_first_text}",
                                            onchange: move |event| f_first.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-advance-reason", "Reason" }
                                        input {
                                            id: "ppl-advance-reason",
                                            class: "ppl-input",
                                            r#type: "text",
                                            value: "{f_reason_text}",
                                            oninput: move |event| f_reason.set(event.value()),
                                        }
                                    }
                                }
                                if !note_text.is_empty() {
                                    p { class: "ppl-error", role: "alert", "{note_text}" }
                                }
                                if let Some(text) = done_text {
                                    p { class: "ppl-muted", role: "status", "{text}" }
                                }
                                if let Some(text) = error_text {
                                    p { class: "ppl-error", role: "alert", "{text}" }
                                }
                                div { class: "ppl-form-actions",
                                    button {
                                        class: "ppl-btn",
                                        disabled: busy,
                                        onclick: move |_| submit.call(()),
                                        if busy { "Requesting…" } else { "Request advance" }
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AdvanceRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move { p.list_advances().await }
    });
    let mut f_action = use_signal(|| "approve".to_owned());
    let mut f_reason = use_signal(String::new);
    let mut held = use_signal(|| None::<AdvanceDecideDraft>);
    let mut note = use_signal(String::new);
    let second = port.clone();
    let sent = use_resource(move || {
        let p = second.clone();
        async move {
            match held.read().clone() {
                Some(draft) => {
                    let result = p.decide_advance(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = loaded.read();
    let workspace_now = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let item_now = workspace_now
        .as_ref()
        .and_then(|found| selected_advance(found, &id).cloned());
    let retry = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let held_now = held.read().clone();
    let got_sent = sent.read();
    let paired = (*got_sent).clone().flatten();
    let result_now = match (&paired, &held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let busy = held_now.is_some() && result_now.is_none();
    let done_text = match &result_now {
        Some(Ok(done)) => Some(format!("Decision recorded · {} · version {}", done.status, done.version)),
        _ => None,
    };
    let error_text = match &result_now {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let submit = {
        let item_snap = item_now.clone();
        let sent_res = sent;
        Callback::new(move |_: ()| {
            if held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            note.set(String::new());
            let Some(item) = item_snap.clone() else {
                return;
            };
            let form = AdvanceDecideForm {
                action: f_action.read().clone(),
                reason: f_reason.read().clone(),
            };
            let held_now = held.read().clone();
            match plan_advance_decide(&held_now, &item, &form) {
                Some(draft) => {
                    held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    note.set(
                        form.error(&item)
                            .unwrap_or_else(|| "Review this decision and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let f_action_text = f_action.read().clone();
    let f_reason_text = f_reason.read().clone();
    let note_text = note.read().clone();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Payroll advance", &holding_slug)}
            section { class: "ppl-card", aria_label: "Payroll advance record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(_) => rsx! {
                        if let Some(item) = &item_now {
                            {advance_detail(item)}
                            {
                                let actions = advance_decide_actions(item);
                                if !actions.is_empty() {
                                    rsx! {
                                        h3 { class: "ppl-h2", "Decide this advance" }
                                        p { class: "ppl-muted", "A different person from the requester must approve or reject. Cancel is available to the requester or Payroll owner." }
                                        div { class: "ppl-filters",
                                            div { class: "ppl-filter",
                                                label { class: "ppl-label", r#for: "ppl-advance-action", "Action" }
                                                select {
                                                    id: "ppl-advance-action",
                                                    class: "ppl-input",
                                                    value: "{f_action_text}",
                                                    onchange: move |event| f_action.set(event.value()),
                                                    for action in actions.clone() {
                                                        option { key: "{action}", value: "{action}", "{action}" }
                                                    }
                                                }
                                            }
                                            div { class: "ppl-filter",
                                                label { class: "ppl-label", r#for: "ppl-advance-decide-reason", "Reason" }
                                                input {
                                                    id: "ppl-advance-decide-reason",
                                                    class: "ppl-input",
                                                    r#type: "text",
                                                    value: "{f_reason_text}",
                                                    oninput: move |event| f_reason.set(event.value()),
                                                }
                                            }
                                        }
                                        if !note_text.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{note_text}" }
                                        }
                                    }
                                } else {
                                    rsx! {}
                                }
                            }
                            if let Some(text) = done_text {
                                p { class: "ppl-muted", role: "status", "{text}" }
                            }
                            if let Some(text) = error_text {
                                p { class: "ppl-error", role: "alert", "{text}" }
                            }
                            if item.status == "pending" {
                                div { class: "ppl-form-actions",
                                    button {
                                        class: "ppl-btn",
                                        disabled: busy,
                                        onclick: move |_| submit.call(()),
                                        if busy { "Recording…" } else { "Record decision" }
                                    }
                                }
                            }
                        } else {
                            {not_found("Payroll advance")}
                        }
                    },
                }
            }
        }
    }
}

pub fn recovery_row(item: &RecoveryItem) -> Row {
    Row {
        id: item.id.clone(),
        title: if item.legal_name.trim().is_empty() {
            item.id.clone()
        } else {
            item.legal_name.clone()
        },
        sub: join_bits(&[&item.status, &item.source_ref, &item.first_deduction_period]),
        amount: money(item.amount_minor, ""),
    }
}

pub fn recovery_rows(workspace: &RecoveryWorkspace) -> Vec<Row> {
    workspace.items.iter().map(recovery_row).collect()
}

pub fn recovery_states_of(workspace: &RecoveryWorkspace) -> Vec<String> {
    distinct(workspace.items.iter().map(|item| item.status.clone()))
}

pub fn recovery_event_count(workspace: &RecoveryWorkspace, recovery_id: &str) -> usize {
    workspace
        .events
        .iter()
        .filter(|event| event.recovery_id == recovery_id)
        .count()
}

pub fn filter_recoveries(
    workspace: &RecoveryWorkspace,
    query: &str,
    state: &str,
) -> Vec<RecoveryItem> {
    let needle = query.trim().to_lowercase();
    let state = state.trim();
    workspace
        .items
        .iter()
        .filter(|item| state.is_empty() || item.status.eq_ignore_ascii_case(state))
        .filter(|item| {
            needle.is_empty()
                || [
                    item.id.as_str(),
                    item.legal_name.as_str(),
                    item.status.as_str(),
                    item.source_ref.as_str(),
                    item.reason.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_recovery<'a>(
    workspace: &'a RecoveryWorkspace,
    id: &str,
) -> Option<&'a RecoveryItem> {
    workspace.items.iter().find(|item| item.id == id)
}

pub fn can_consent_recovery(item: &RecoveryItem) -> bool {
    item.status == "consent_pending"
}

pub fn can_review_recovery(item: &RecoveryItem, action: &str) -> bool {
    match action.trim() {
        "cancel" => matches!(
            item.status.as_str(),
            "consent_pending" | "review_pending" | "approved"
        ) && item.journal_id.is_none(),
        "approve" | "reject" => item.status == "review_pending",
        _ => false,
    }
}

pub fn recovery_review_actions(item: &RecoveryItem) -> Vec<&'static str> {
    RECOVERY_REVIEW_ACTIONS
        .into_iter()
        .filter(|action| can_review_recovery(item, action))
        .collect()
}

pub fn can_recognize_recovery(item: &RecoveryItem) -> bool {
    item.status == "approved" && item.journal_id.is_none()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecoveryRequestForm {
    pub run_id: String,
    pub original_item_id: String,
    pub source_ref: String,
    pub amount_minor: String,
    pub installment_count: String,
    pub first_deduction_period: String,
    pub reason: String,
    pub evidence_ref: String,
}

impl RecoveryRequestForm {
    pub fn error(&self, runs: &[Run]) -> Option<String> {
        let run = runs.iter().find(|found| found.id == self.run_id.trim());
        let Some(run) = run else {
            return Some("Choose the posted payroll run for this recovery.".to_owned());
        };
        if run.version < 1 {
            return Some("Reload the current payroll run before requesting a recovery.".to_owned());
        }
        if self.original_item_id.trim().is_empty() {
            return Some("Choose the original posted payroll item to recover.".to_owned());
        }
        if !(8..=200).contains(&self.source_ref.trim().chars().count()) {
            return Some("Enter a source reference between 8 and 200 characters.".to_owned());
        }
        match self.amount_minor.trim().parse::<i64>() {
            Ok(amount) if amount > 0 => {}
            _ => return Some("Enter a recovery amount greater than zero.".to_owned()),
        }
        match self.installment_count.trim().parse::<i64>() {
            Ok(count) if (1..=24).contains(&count) => {}
            _ => return Some("Choose between 1 and 24 installments.".to_owned()),
        }
        let first = self.first_deduction_period.trim();
        if !valid_date(first) || !first.ends_with("-01") {
            return Some("Choose the first day of a monthly deduction period.".to_owned());
        }
        if !(10..=2000).contains(&self.reason.trim().chars().count()) {
            return Some("Enter a recovery reason between 10 and 2000 characters.".to_owned());
        }
        if !(8..=2000).contains(&self.evidence_ref.trim().chars().count()) {
            return Some("Enter recovery evidence of at least 8 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self, runs: &[Run]) -> bool {
        self.error(runs).is_none()
    }

    pub fn request(&self, runs: &[Run]) -> Option<RecoveryRequest> {
        if !self.ok(runs) {
            return None;
        }
        let run = runs.iter().find(|found| found.id == self.run_id.trim())?;
        Some(RecoveryRequest {
            run_id: run.id.clone(),
            expected_version: run.version,
            original_item_id: self.original_item_id.trim().to_owned(),
            source_ref: self.source_ref.trim().to_owned(),
            amount_minor: self.amount_minor.trim().parse().ok()?,
            installment_count: self.installment_count.trim().parse().ok()?,
            first_deduction_period: self.first_deduction_period.trim().to_owned(),
            reason: self.reason.trim().to_owned(),
            evidence_ref: self.evidence_ref.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryRequestDraft {
    pub req: RecoveryRequest,
    pub key: String,
}

pub fn plan_recovery_request(
    current: &Option<RecoveryRequestDraft>,
    runs: &[Run],
    form: &RecoveryRequestForm,
) -> Option<RecoveryRequestDraft> {
    let req = form.request(runs)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payroll-recovery")?;
    Some(RecoveryRequestDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecoveryConsentForm {
    pub action: String,
    pub signed_name: String,
    pub agreement_acknowledged: bool,
    pub reason: String,
}

impl RecoveryConsentForm {
    pub fn error(&self, item: &RecoveryItem) -> Option<String> {
        if !can_consent_recovery(item) {
            return Some("This recovery is not waiting for employee consent.".to_owned());
        }
        if !RECOVERY_CONSENT_ACTIONS.contains(&self.action.trim()) {
            return Some("Choose consent or decline for this recovery agreement.".to_owned());
        }
        let signed = self.signed_name.trim();
        if !(2..=200).contains(&signed.chars().count()) {
            return Some("Enter your own current legal name between 2 and 200 characters.".to_owned());
        }
        if !item.legal_name.trim().is_empty() && signed != item.legal_name.trim() {
            return Some("Enter your own current employee legal name for this agreement.".to_owned());
        }
        if self.action.trim() == "consent" && !self.agreement_acknowledged {
            return Some("Acknowledge the recovery agreement amount, source and schedule.".to_owned());
        }
        if !(10..=2000).contains(&self.reason.trim().chars().count()) {
            return Some("Enter a reason between 10 and 2000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self, item: &RecoveryItem) -> bool {
        self.error(item).is_none()
    }

    pub fn request(&self, item: &RecoveryItem) -> Option<RecoveryConsent> {
        if !self.ok(item) {
            return None;
        }
        Some(RecoveryConsent {
            id: item.id.clone(),
            action: self.action.trim().to_owned(),
            expected_version: item.version,
            signed_name: self.signed_name.trim().to_owned(),
            agreement_acknowledged: self.agreement_acknowledged,
            reason: self.reason.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryConsentDraft {
    pub req: RecoveryConsent,
    pub key: String,
}

pub fn plan_recovery_consent(
    current: &Option<RecoveryConsentDraft>,
    item: &RecoveryItem,
    form: &RecoveryConsentForm,
) -> Option<RecoveryConsentDraft> {
    let req = form.request(item)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payroll-recovery-consent")?;
    Some(RecoveryConsentDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecoveryReviewForm {
    pub action: String,
    pub reason: String,
    pub legal_basis_ref: String,
    pub reviewed_permissibility: bool,
}

impl RecoveryReviewForm {
    pub fn error(&self, item: &RecoveryItem) -> Option<String> {
        if !can_review_recovery(item, &self.action) {
            return Some("This recovery cannot take that review decision now.".to_owned());
        }
        if !(10..=2000).contains(&self.reason.trim().chars().count()) {
            return Some("Enter a review reason between 10 and 2000 characters.".to_owned());
        }
        let basis = self.legal_basis_ref.trim();
        if !basis.is_empty() && !(8..=2000).contains(&basis.chars().count()) {
            return Some("Record the lawful basis reference of at least 8 characters.".to_owned());
        }
        if self.action.trim() == "approve" && (!self.reviewed_permissibility || basis.is_empty()) {
            return Some("Confirm reviewed permissibility and record the lawful basis before approving.".to_owned());
        }
        None
    }

    pub fn ok(&self, item: &RecoveryItem) -> bool {
        self.error(item).is_none()
    }

    pub fn request(&self, item: &RecoveryItem) -> Option<RecoveryReview> {
        if !self.ok(item) {
            return None;
        }
        let basis = self.legal_basis_ref.trim();
        Some(RecoveryReview {
            id: item.id.clone(),
            action: self.action.trim().to_owned(),
            expected_version: item.version,
            reason: self.reason.trim().to_owned(),
            legal_basis_ref: if basis.is_empty() { None } else { Some(basis.to_owned()) },
            reviewed_permissibility: Some(self.reviewed_permissibility),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryReviewDraft {
    pub req: RecoveryReview,
    pub key: String,
}

pub fn plan_recovery_review(
    current: &Option<RecoveryReviewDraft>,
    item: &RecoveryItem,
    form: &RecoveryReviewForm,
) -> Option<RecoveryReviewDraft> {
    let req = form.request(item)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payroll-recovery-review")?;
    Some(RecoveryReviewDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecoveryRecognizeForm {
    pub entry_date: String,
    pub period_id: String,
    pub reason: String,
}

impl RecoveryRecognizeForm {
    pub fn error(&self, item: &RecoveryItem) -> Option<String> {
        if !can_recognize_recovery(item) {
            return Some("Only an approved recovery without a journal can be recognized.".to_owned());
        }
        if !valid_date(self.entry_date.trim()) {
            return Some("Choose the recognition entry date.".to_owned());
        }
        if self.period_id.trim().is_empty() {
            return Some("Choose the open accounting period.".to_owned());
        }
        if !(10..=2000).contains(&self.reason.trim().chars().count()) {
            return Some("Enter a recognition reason between 10 and 2000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self, item: &RecoveryItem) -> bool {
        self.error(item).is_none()
    }

    pub fn request(&self, item: &RecoveryItem) -> Option<RecoveryRecognize> {
        if !self.ok(item) {
            return None;
        }
        Some(RecoveryRecognize {
            id: item.id.clone(),
            expected_version: item.version,
            entry_date: self.entry_date.trim().to_owned(),
            period_id: self.period_id.trim().to_owned(),
            reason: self.reason.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryRecognizeDraft {
    pub req: RecoveryRecognize,
    pub key: String,
}

pub fn plan_recovery_recognize(
    current: &Option<RecoveryRecognizeDraft>,
    item: &RecoveryItem,
    form: &RecoveryRecognizeForm,
) -> Option<RecoveryRecognizeDraft> {
    let req = form.request(item)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payroll-recovery-recognize")?;
    Some(RecoveryRecognizeDraft { req, key })
}

fn recovery_detail(item: &RecoveryItem, events: usize) -> Element {
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Employee" } dd { "{item.legal_name}" } }
            div { class: "ppl-field", dt { "Amount" } dd { "{money(item.amount_minor, \"\")}" } }
            div { class: "ppl-field", dt { "Schedule" } dd { "{item.installment_count} from {item.first_deduction_period}" } }
            div { class: "ppl-field", dt { "Status" } dd { "{item.status} · version {item.version}" } }
            div { class: "ppl-field", dt { "Source" } dd { "{item.source_ref} · run {item.original_run_id}" } }
            div { class: "ppl-field", dt { "Events" } dd { "{events}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn RecoveryList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move { p.list_recoveries().await }
    });
    let second = port.clone();
    let runs_loaded = use_resource(move || {
        let p = second.clone();
        async move { p.list_runs().await }
    });
    let mut query = use_signal(String::new);
    let mut state_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let mut f_run = use_signal(String::new);
    let mut f_item = use_signal(String::new);
    let mut f_source = use_signal(String::new);
    let mut f_amount = use_signal(String::new);
    let mut f_count = use_signal(|| "2".to_owned());
    let mut f_first = use_signal(String::new);
    let mut f_reason = use_signal(String::new);
    let mut f_evidence = use_signal(String::new);
    let mut held = use_signal(|| None::<RecoveryRequestDraft>);
    let mut note = use_signal(String::new);
    let third = port.clone();
    let sent = use_resource(move || {
        let p = third.clone();
        async move {
            match held.read().clone() {
                Some(draft) => {
                    let result = p.request_recovery(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = loaded.read();
    let workspace_now = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let got_runs = runs_loaded.read();
    let runs_now = match view((*got_runs).as_ref()) {
        View::Ready(page) => page.items.clone(),
        _ => Vec::new(),
    };
    let total = workspace_now.as_ref().map(|found| found.items.len()).unwrap_or(0);
    let query_text = query.read().clone();
    let state_text = state_pick.read().clone();
    let filtered = workspace_now
        .as_ref()
        .map(|found| filter_recoveries(found, &query_text, &state_text))
        .unwrap_or_default();
    let filtered_total = filtered.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let page_rows = page_slice(&filtered.iter().map(recovery_row).collect::<Vec<_>>(), page_now);
    let state_options = workspace_now
        .as_ref()
        .map(recovery_states_of)
        .unwrap_or_default();
    let filtered_active = !query_text.trim().is_empty() || !state_text.trim().is_empty();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        state_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let held_now = held.read().clone();
    let got_sent = sent.read();
    let paired = (*got_sent).clone().flatten();
    let result_now = match (&paired, &held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let busy = held_now.is_some() && result_now.is_none();
    let done_text = match &result_now {
        Some(Ok(done)) => Some(format!(
            "Recovery requested · {} · version {}",
            done.id, done.version
        )),
        _ => None,
    };
    let error_text = match &result_now {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let submit = {
        let runs_snap = runs_now.clone();
        let sent_res = sent;
        Callback::new(move |_: ()| {
            if held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            note.set(String::new());
            let form = RecoveryRequestForm {
                run_id: f_run.read().clone(),
                original_item_id: f_item.read().clone(),
                source_ref: f_source.read().clone(),
                amount_minor: f_amount.read().clone(),
                installment_count: f_count.read().clone(),
                first_deduction_period: f_first.read().clone(),
                reason: f_reason.read().clone(),
                evidence_ref: f_evidence.read().clone(),
            };
            let held_now = held.read().clone();
            match plan_recovery_request(&held_now, &runs_snap, &form) {
                Some(draft) => {
                    held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    note.set(
                        form.error(&runs_snap)
                            .unwrap_or_else(|| "Review this recovery and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let f_run_text = f_run.read().clone();
    let f_item_text = f_item.read().clone();
    let f_source_text = f_source.read().clone();
    let f_amount_text = f_amount.read().clone();
    let f_count_text = f_count.read().clone();
    let f_first_text = f_first.read().clone();
    let f_reason_text = f_reason.read().clone();
    let f_evidence_text = f_evidence.read().clone();
    let note_text = note.read().clone();
    let policy_text = workspace_now
        .as_ref()
        .map(|found| found.policy_version.clone());
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Payroll recoveries", &holding_slug)}
            section { class: "ppl-card", aria_label: "Payroll recoveries",
                h2 { class: "ppl-h2", "Payroll recoveries" }
                p { class: "ppl-muted", "Recover a posted overpayment only with the employee's specific agreement and an independent lawful-basis review. Finance recognition creates the recovery advance." }
                if let Some(policy) = &policy_text {
                    p { class: "ppl-muted", "Policy {policy}" }
                }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_list),
                    View::Ready(_) => rsx! {
                        if total > 0 {
                            div { class: "ppl-filters", role: "search",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-recovery-search", "Search recoveries" }
                                    input {
                                        id: "ppl-recovery-search",
                                        class: "ppl-input",
                                        r#type: "search",
                                        placeholder: "Name, state or source",
                                        value: "{query_text}",
                                        oninput: move |event| {
                                            query.set(event.value());
                                            page_no.set(0);
                                        },
                                    }
                                }
                                if state_options.len() > 1 {
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-recovery-state", "State" }
                                        select {
                                            id: "ppl-recovery-state",
                                            class: "ppl-input",
                                            value: "{state_text}",
                                            onchange: move |event| {
                                                state_pick.set(event.value());
                                                page_no.set(0);
                                            },
                                            option { value: "", "All states" }
                                            for state in state_options.clone() {
                                                option { key: "{state}", value: "{state}", "{state}" }
                                            }
                                        }
                                    }
                                }
                                if filtered_active {
                                    button {
                                        class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                        onclick: move |_| clear_filters.call(()),
                                        "Clear search"
                                    }
                                }
                            }
                            p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} recoveries" }
                        }
                        if total == 0 {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No recoveries yet" }
                                p { class: "ppl-muted", "Recovery agreements in your payroll scope will appear here." }
                            }
                        }
                        if total > 0 && page_rows.is_empty() {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No recoveries match" }
                                p { class: "ppl-muted", "Try a different search or clear the filters." }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    onclick: move |_| clear_filters.call(()),
                                    "Clear search"
                                }
                            }
                        }
                        div { class: "ppl-rows",
                            for row in page_rows.clone() {
                                div { key: "{row.id}", class: "ppl-row",
                                    span {
                                        span { class: "ppl-row-title", "{row.title}" }
                                        span { class: "ppl-row-sub", "{row.sub}" }
                                    }
                                    span { class: "ppl-row-amount", "{row.amount}" }
                                }
                            }
                        }
                        {pager(filtered_total, page_now, prev_page, next_page)}
                        if !runs_now.is_empty() {
                            h3 { class: "ppl-h2", "Request a recovery" }
                            div { class: "ppl-filters",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-recovery-run", "Posted run" }
                                    select {
                                        id: "ppl-recovery-run",
                                        class: "ppl-input",
                                        value: "{f_run_text}",
                                        onchange: move |event| f_run.set(event.value()),
                                        option { value: "", "Choose posted run" }
                                        for run in runs_now.clone() {
                                            option { key: "{run.id}", value: "{run.id}", "{run_range(&run)} · {run.state}" }
                                        }
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-recovery-item", "Original item" }
                                    input {
                                        id: "ppl-recovery-item",
                                        class: "ppl-input",
                                        r#type: "text",
                                        value: "{f_item_text}",
                                        oninput: move |event| f_item.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-recovery-source", "Source reference" }
                                    input {
                                        id: "ppl-recovery-source",
                                        class: "ppl-input",
                                        r#type: "text",
                                        value: "{f_source_text}",
                                        oninput: move |event| f_source.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-recovery-amount", "Amount (minor)" }
                                    input {
                                        id: "ppl-recovery-amount",
                                        class: "ppl-input",
                                        r#type: "text",
                                        inputmode: "numeric",
                                        value: "{f_amount_text}",
                                        oninput: move |event| f_amount.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-recovery-count", "Installments" }
                                    input {
                                        id: "ppl-recovery-count",
                                        class: "ppl-input",
                                        r#type: "text",
                                        inputmode: "numeric",
                                        value: "{f_count_text}",
                                        oninput: move |event| f_count.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-recovery-first", "First deduction" }
                                    input {
                                        id: "ppl-recovery-first",
                                        class: "ppl-input",
                                        r#type: "date",
                                        value: "{f_first_text}",
                                        onchange: move |event| f_first.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-recovery-reason", "Reason" }
                                    input {
                                        id: "ppl-recovery-reason",
                                        class: "ppl-input",
                                        r#type: "text",
                                        value: "{f_reason_text}",
                                        oninput: move |event| f_reason.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-recovery-evidence", "Evidence" }
                                    input {
                                        id: "ppl-recovery-evidence",
                                        class: "ppl-input",
                                        r#type: "text",
                                        value: "{f_evidence_text}",
                                        oninput: move |event| f_evidence.set(event.value()),
                                    }
                                }
                            }
                            if !note_text.is_empty() {
                                p { class: "ppl-error", role: "alert", "{note_text}" }
                            }
                            if let Some(text) = done_text {
                                p { class: "ppl-muted", role: "status", "{text}" }
                            }
                            if let Some(text) = error_text {
                                p { class: "ppl-error", role: "alert", "{text}" }
                            }
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn",
                                    disabled: busy,
                                    onclick: move |_| submit.call(()),
                                    if busy { "Requesting…" } else { "Request recovery" }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RecoveryRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move { p.list_recoveries().await }
    });
    let mut c_action = use_signal(|| "consent".to_owned());
    let mut c_name = use_signal(String::new);
    let mut c_ack = use_signal(|| false);
    let mut c_reason = use_signal(String::new);
    let mut c_held = use_signal(|| None::<RecoveryConsentDraft>);
    let mut c_note = use_signal(String::new);
    let second = port.clone();
    let c_sent = use_resource(move || {
        let p = second.clone();
        async move {
            match c_held.read().clone() {
                Some(draft) => {
                    let result = p.consent_recovery(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut r_action = use_signal(|| "approve".to_owned());
    let mut r_reason = use_signal(String::new);
    let mut r_basis = use_signal(String::new);
    let mut r_perm = use_signal(|| false);
    let mut r_held = use_signal(|| None::<RecoveryReviewDraft>);
    let mut r_note = use_signal(String::new);
    let third = port.clone();
    let r_sent = use_resource(move || {
        let p = third.clone();
        async move {
            match r_held.read().clone() {
                Some(draft) => {
                    let result = p.review_recovery(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut z_date = use_signal(String::new);
    let mut z_period = use_signal(String::new);
    let mut z_reason = use_signal(String::new);
    let mut z_held = use_signal(|| None::<RecoveryRecognizeDraft>);
    let mut z_note = use_signal(String::new);
    let fourth = port.clone();
    let z_sent = use_resource(move || {
        let p = fourth.clone();
        async move {
            match z_held.read().clone() {
                Some(draft) => {
                    let result = p.recognize_recovery(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = loaded.read();
    let workspace_now = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let item_now = workspace_now
        .as_ref()
        .and_then(|found| selected_recovery(found, &id).cloned());
    let events_now = workspace_now
        .as_ref()
        .map(|found| recovery_event_count(found, &id))
        .unwrap_or(0);
    let retry = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let c_result = match (&(*c_sent.read()).clone().flatten(), &c_held.read().clone()) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let r_result = match (&(*r_sent.read()).clone().flatten(), &r_held.read().clone()) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let z_result = match (&(*z_sent.read()).clone().flatten(), &z_held.read().clone()) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let submit_consent = {
        let item_snap = item_now.clone();
        let sent_res = c_sent;
        Callback::new(move |_: ()| {
            if c_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            c_note.set(String::new());
            let Some(item) = item_snap.clone() else { return };
            let form = RecoveryConsentForm {
                action: c_action.read().clone(),
                signed_name: c_name.read().clone(),
                agreement_acknowledged: *c_ack.read(),
                reason: c_reason.read().clone(),
            };
            let held_now = c_held.read().clone();
            match plan_recovery_consent(&held_now, &item, &form) {
                Some(draft) => {
                    c_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    c_note.set(
                        form.error(&item)
                            .unwrap_or_else(|| "Review this consent and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_review = {
        let item_snap = item_now.clone();
        let sent_res = r_sent;
        Callback::new(move |_: ()| {
            if r_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            r_note.set(String::new());
            let Some(item) = item_snap.clone() else { return };
            let form = RecoveryReviewForm {
                action: r_action.read().clone(),
                reason: r_reason.read().clone(),
                legal_basis_ref: r_basis.read().clone(),
                reviewed_permissibility: *r_perm.read(),
            };
            let held_now = r_held.read().clone();
            match plan_recovery_review(&held_now, &item, &form) {
                Some(draft) => {
                    r_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    r_note.set(
                        form.error(&item)
                            .unwrap_or_else(|| "Review this decision and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_recognize = {
        let item_snap = item_now.clone();
        let sent_res = z_sent;
        Callback::new(move |_: ()| {
            if z_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            z_note.set(String::new());
            let Some(item) = item_snap.clone() else { return };
            let form = RecoveryRecognizeForm {
                entry_date: z_date.read().clone(),
                period_id: z_period.read().clone(),
                reason: z_reason.read().clone(),
            };
            let held_now = z_held.read().clone();
            match plan_recovery_recognize(&held_now, &item, &form) {
                Some(draft) => {
                    z_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    z_note.set(
                        form.error(&item)
                            .unwrap_or_else(|| "Review this recognition and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let c_action_text = c_action.read().clone();
    let c_name_text = c_name.read().clone();
    let c_ack_now = *c_ack.read();
    let c_reason_text = c_reason.read().clone();
    let c_note_text = c_note.read().clone();
    let r_action_text = r_action.read().clone();
    let r_reason_text = r_reason.read().clone();
    let r_basis_text = r_basis.read().clone();
    let r_perm_now = *r_perm.read();
    let r_note_text = r_note.read().clone();
    let z_date_text = z_date.read().clone();
    let z_period_text = z_period.read().clone();
    let z_reason_text = z_reason.read().clone();
    let z_note_text = z_note.read().clone();
    let c_busy = c_held.read().is_some() && c_result.is_none();
    let r_busy = r_held.read().is_some() && r_result.is_none();
    let z_busy = z_held.read().is_some() && z_result.is_none();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Payroll recovery", &holding_slug)}
            section { class: "ppl-card", aria_label: "Payroll recovery record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(_) => rsx! {
                        if let Some(item) = &item_now {
                            {recovery_detail(item, events_now)}
                            if can_consent_recovery(item) {
                                h3 { class: "ppl-h2", "Employee agreement" }
                                p { class: "ppl-muted", "Only the original employee may consent or decline, signing with their current legal name. Consent alone does not classify the debt." }
                                div { class: "ppl-filters",
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-rec-consent-action", "Action" }
                                        select {
                                            id: "ppl-rec-consent-action",
                                            class: "ppl-input",
                                            value: "{c_action_text}",
                                            onchange: move |event| c_action.set(event.value()),
                                            for action in RECOVERY_CONSENT_ACTIONS {
                                                option { key: "{action}", value: "{action}", "{action}" }
                                            }
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-rec-signed", "Signed name" }
                                        input {
                                            id: "ppl-rec-signed",
                                            class: "ppl-input",
                                            r#type: "text",
                                            value: "{c_name_text}",
                                            oninput: move |event| c_name.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-rec-reason", "Reason" }
                                        input {
                                            id: "ppl-rec-reason",
                                            class: "ppl-input",
                                            r#type: "text",
                                            value: "{c_reason_text}",
                                            oninput: move |event| c_reason.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-rec-ack", "Acknowledged" }
                                        input {
                                            id: "ppl-rec-ack",
                                            class: "ppl-input",
                                            r#type: "checkbox",
                                            checked: c_ack_now,
                                            onchange: move |event| c_ack.set(event.checked()),
                                        }
                                    }
                                }
                                if !c_note_text.is_empty() {
                                    p { class: "ppl-error", role: "alert", "{c_note_text}" }
                                }
                                if let Some(Ok(done)) = &c_result {
                                    p { class: "ppl-muted", role: "status", "Recorded · {done.status} · version {done.version}" }
                                }
                                if let Some(Err(error)) = &c_result {
                                    p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                                }
                                div { class: "ppl-form-actions",
                                    button {
                                        class: "ppl-btn",
                                        disabled: c_busy,
                                        onclick: move |_| submit_consent.call(()),
                                        if c_busy { "Recording…" } else { "Record consent decision" }
                                    }
                                }
                            }
                            {
                                let actions = recovery_review_actions(item);
                                if !actions.is_empty() {
                                    rsx! {
                                        h3 { class: "ppl-h2", "Independent review" }
                                        p { class: "ppl-muted", "Approval requires reviewed permissibility and a lawful-basis reference. The requester and the employee cannot review." }
                                        div { class: "ppl-filters",
                                            div { class: "ppl-filter",
                                                label { class: "ppl-label", r#for: "ppl-rec-review-action", "Action" }
                                                select {
                                                    id: "ppl-rec-review-action",
                                                    class: "ppl-input",
                                                    value: "{r_action_text}",
                                                    onchange: move |event| r_action.set(event.value()),
                                                    for action in actions.clone() {
                                                        option { key: "{action}", value: "{action}", "{action}" }
                                                    }
                                                }
                                            }
                                            div { class: "ppl-filter",
                                                label { class: "ppl-label", r#for: "ppl-rec-review-reason", "Reason" }
                                                input {
                                                    id: "ppl-rec-review-reason",
                                                    class: "ppl-input",
                                                    r#type: "text",
                                                    value: "{r_reason_text}",
                                                    oninput: move |event| r_reason.set(event.value()),
                                                }
                                            }
                                            div { class: "ppl-filter",
                                                label { class: "ppl-label", r#for: "ppl-rec-basis", "Lawful basis" }
                                                input {
                                                    id: "ppl-rec-basis",
                                                    class: "ppl-input",
                                                    r#type: "text",
                                                    value: "{r_basis_text}",
                                                    oninput: move |event| r_basis.set(event.value()),
                                                }
                                            }
                                            div { class: "ppl-filter",
                                                label { class: "ppl-label", r#for: "ppl-rec-perm", "Permissibility reviewed" }
                                                input {
                                                    id: "ppl-rec-perm",
                                                    class: "ppl-input",
                                                    r#type: "checkbox",
                                                    checked: r_perm_now,
                                                    onchange: move |event| r_perm.set(event.checked()),
                                                }
                                            }
                                        }
                                        if !r_note_text.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{r_note_text}" }
                                        }
                                        if let Some(Ok(done)) = &r_result {
                                            p { class: "ppl-muted", role: "status", "Recorded · {done.status} · version {done.version}" }
                                        }
                                        if let Some(Err(error)) = &r_result {
                                            p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                                        }
                                        div { class: "ppl-form-actions",
                                            button {
                                                class: "ppl-btn",
                                                disabled: r_busy,
                                                onclick: move |_| submit_review.call(()),
                                                if r_busy { "Recording…" } else { "Record review" }
                                            }
                                        }
                                    }
                                } else {
                                    rsx! {}
                                }
                            }
                            if can_recognize_recovery(item) {
                                h3 { class: "ppl-h2", "Finance recognition" }
                                p { class: "ppl-muted", "A separate Finance reviewer recognizes the recovery and creates its journal and advance." }
                                div { class: "ppl-filters",
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-rec-entry", "Entry date" }
                                        input {
                                            id: "ppl-rec-entry",
                                            class: "ppl-input",
                                            r#type: "date",
                                            value: "{z_date_text}",
                                            onchange: move |event| z_date.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-rec-period", "Period" }
                                        input {
                                            id: "ppl-rec-period",
                                            class: "ppl-input",
                                            r#type: "text",
                                            value: "{z_period_text}",
                                            oninput: move |event| z_period.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-rec-zreason", "Reason" }
                                        input {
                                            id: "ppl-rec-zreason",
                                            class: "ppl-input",
                                            r#type: "text",
                                            value: "{z_reason_text}",
                                            oninput: move |event| z_reason.set(event.value()),
                                        }
                                    }
                                }
                                if !z_note_text.is_empty() {
                                    p { class: "ppl-error", role: "alert", "{z_note_text}" }
                                }
                                if let Some(Ok(done)) = &z_result {
                                    p { class: "ppl-muted", role: "status", "Recognized · journal {done.journal_id} · advance {done.advance_id}" }
                                }
                                if let Some(Err(error)) = &z_result {
                                    p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                                }
                                div { class: "ppl-form-actions",
                                    button {
                                        class: "ppl-btn",
                                        disabled: z_busy,
                                        onclick: move |_| submit_recognize.call(()),
                                        if z_busy { "Recording…" } else { "Recognize recovery" }
                                    }
                                }
                            }
                        } else {
                            {not_found("Payroll recovery")}
                        }
                    },
                }
            }
        }
    }
}

pub fn evaluation_row(row: &EvaluationRow) -> Row {
    let status = row
        .assessment
        .as_ref()
        .map(|found| found.status.clone())
        .unwrap_or_else(|| "not started".to_owned());
    Row {
        id: row.key.clone(),
        title: row.employee.name.clone(),
        sub: join_bits(&[
            &status,
            &row.employee.job_title,
            &row.employee.department.clone().unwrap_or_default(),
        ]),
        amount: row.employee.currency.clone(),
    }
}

pub fn evaluation_rows(workspace: &EvaluationWorkspace) -> Vec<Row> {
    workspace.rows.iter().map(evaluation_row).collect()
}

pub fn evaluation_states_of(workspace: &EvaluationWorkspace) -> Vec<String> {
    distinct(
        workspace
            .rows
            .iter()
            .filter_map(|row| row.assessment.as_ref().map(|found| found.status.clone())),
    )
}

pub fn filter_evaluations(
    workspace: &EvaluationWorkspace,
    query: &str,
    state: &str,
) -> Vec<EvaluationRow> {
    let needle = query.trim().to_lowercase();
    let state = state.trim();
    workspace
        .rows
        .iter()
        .filter(|row| {
            state.is_empty()
                || row
                    .assessment
                    .as_ref()
                    .is_some_and(|found| found.status.eq_ignore_ascii_case(state))
        })
        .filter(|row| {
            needle.is_empty()
                || [
                    row.key.as_str(),
                    row.employee.name.as_str(),
                    row.employee.job_title.as_str(),
                    row.employee.department.as_deref().unwrap_or(""),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_evaluation<'a>(
    workspace: &'a EvaluationWorkspace,
    key: &str,
) -> Option<&'a EvaluationRow> {
    workspace.rows.iter().find(|row| row.key == key)
}

pub fn can_create_evaluation(workspace: &EvaluationWorkspace) -> bool {
    workspace.can_write && workspace.cycle_id.is_some()
}

pub fn can_transition_evaluation(
    workspace: &EvaluationWorkspace,
    row: &EvaluationRow,
    action: &str,
    actor_id: &str,
) -> bool {
    if !workspace.can_write {
        return false;
    }
    let Some(assessment) = &row.assessment else {
        return false;
    };
    let from = match action.trim() {
        "submit" => "draft",
        "calibrate" => "submitted",
        "confirm" => "calibrating",
        "reopen" => return assessment.status != "draft",
        _ => return false,
    };
    if assessment.status != from {
        return false;
    }
    if action.trim() == "confirm"
        && (assessment.created_by == actor_id
            || assessment
                .reviewed_by
                .as_deref()
                .is_some_and(|reviewer| reviewer == actor_id))
    {
        return false;
    }
    true
}

pub fn evaluation_transition_actions(
    workspace: &EvaluationWorkspace,
    row: &EvaluationRow,
) -> Vec<&'static str> {
    EVALUATION_TRANSITIONS
        .into_iter()
        .filter(|action| can_transition_evaluation(workspace, row, action, &workspace.actor_id))
        .collect()
}

pub fn can_add_evaluation_evidence(workspace: &EvaluationWorkspace, row: &EvaluationRow) -> bool {
    workspace.can_write
        && row
            .assessment
            .as_ref()
            .is_some_and(|found| matches!(found.status.as_str(), "draft" | "calibrating"))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvaluationCreateForm {
    pub engagement_id: String,
    pub cycle_id: String,
    pub role_id: String,
    pub role_version: String,
    pub period_start: String,
    pub period_end: String,
    pub reason: String,
}

impl EvaluationCreateForm {
    pub fn error(&self, workspace: &EvaluationWorkspace) -> Option<String> {
        if !can_create_evaluation(workspace) {
            return Some("This workspace cannot start assessments now.".to_owned());
        }
        let engagement = self.engagement_id.trim();
        if !workspace
            .rows
            .iter()
            .any(|row| row.employee.id == engagement)
        {
            return Some("Choose an employee from the current evaluation workspace.".to_owned());
        }
        if self.cycle_id.trim() != workspace.cycle_id.as_deref().unwrap_or("") {
            return Some("Choose the current annual cycle.".to_owned());
        }
        if self.role_id.trim().is_empty() {
            return Some("Choose the confirmed role profile.".to_owned());
        }
        match self.role_version.trim().parse::<i64>() {
            Ok(version) if version >= 1 => {}
            _ => return Some("Choose the current role version.".to_owned()),
        }
        if !valid_date(self.period_start.trim()) || !valid_date(self.period_end.trim()) {
            return Some("Choose the assessment period dates.".to_owned());
        }
        if self.period_end.trim() < self.period_start.trim() {
            return Some("The assessment period end must be on or after its start.".to_owned());
        }
        if !(3..=4000).contains(&self.reason.trim().chars().count()) {
            return Some("Enter a reason between 3 and 4000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self, workspace: &EvaluationWorkspace) -> bool {
        self.error(workspace).is_none()
    }

    pub fn request(&self, workspace: &EvaluationWorkspace) -> Option<EvaluationCreate> {
        if !self.ok(workspace) {
            return None;
        }
        Some(EvaluationCreate {
            engagement_id: self.engagement_id.trim().to_owned(),
            cycle_id: self.cycle_id.trim().to_owned(),
            role_id: self.role_id.trim().to_owned(),
            role_version: self.role_version.trim().parse().ok()?,
            period_start: self.period_start.trim().to_owned(),
            period_end: self.period_end.trim().to_owned(),
            reason: self.reason.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationCreateDraft {
    pub req: EvaluationCreate,
    pub key: String,
}

pub fn plan_evaluation_create(
    current: &Option<EvaluationCreateDraft>,
    workspace: &EvaluationWorkspace,
    form: &EvaluationCreateForm,
) -> Option<EvaluationCreateDraft> {
    let req = form.request(workspace)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-evaluation-create")?;
    Some(EvaluationCreateDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvaluationTransitionForm {
    pub action: String,
    pub reason: String,
}

impl EvaluationTransitionForm {
    pub fn error(&self, workspace: &EvaluationWorkspace, row: &EvaluationRow) -> Option<String> {
        if !can_transition_evaluation(workspace, row, &self.action, &workspace.actor_id) {
            return Some("This assessment cannot take that step now.".to_owned());
        }
        if !(3..=4000).contains(&self.reason.trim().chars().count()) {
            return Some("Enter a reason between 3 and 4000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self, workspace: &EvaluationWorkspace, row: &EvaluationRow) -> bool {
        self.error(workspace, row).is_none()
    }

    pub fn request(
        &self,
        workspace: &EvaluationWorkspace,
        row: &EvaluationRow,
    ) -> Option<EvaluationTransition> {
        if !self.ok(workspace, row) {
            return None;
        }
        Some(EvaluationTransition {
            id: row.assessment.as_ref()?.id.clone(),
            action: self.action.trim().to_owned(),
            expected_version: row.assessment.as_ref()?.version,
            reason: self.reason.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationTransitionDraft {
    pub req: EvaluationTransition,
    pub key: String,
}

pub fn plan_evaluation_transition(
    current: &Option<EvaluationTransitionDraft>,
    workspace: &EvaluationWorkspace,
    row: &EvaluationRow,
    form: &EvaluationTransitionForm,
) -> Option<EvaluationTransitionDraft> {
    let req = form.request(workspace, row)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-evaluation-transition")?;
    Some(EvaluationTransitionDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvaluationEvidenceForm {
    pub source_type: String,
    pub source_id: String,
    pub description: String,
    pub observed_on: String,
}

impl EvaluationEvidenceForm {
    pub fn error(&self, workspace: &EvaluationWorkspace, row: &EvaluationRow) -> Option<String> {
        if !can_add_evaluation_evidence(workspace, row) {
            return Some("Evidence can be added only to a draft or calibrating assessment.".to_owned());
        }
        let source = self.source_type.trim();
        if !EVALUATION_EVIDENCE_SOURCES.contains(&source) {
            return Some("Choose the evidence source type.".to_owned());
        }
        if matches!(source, "task" | "project" | "learning" | "file")
            && self.source_id.trim().is_empty()
        {
            return Some("Choose the source record for this evidence.".to_owned());
        }
        if !(3..=4000).contains(&self.description.trim().chars().count()) {
            return Some("Describe the evidence in 3 to 4000 characters.".to_owned());
        }
        let observed = self.observed_on.trim();
        if !valid_date(observed) {
            return Some("Choose the observed date.".to_owned());
        }
        if let Some(assessment) = &row.assessment {
            if observed < assessment.period_start.as_str() || observed > assessment.period_end.as_str()
            {
                return Some("Evidence date must be within the assessment period.".to_owned());
            }
        }
        None
    }

    pub fn ok(&self, workspace: &EvaluationWorkspace, row: &EvaluationRow) -> bool {
        self.error(workspace, row).is_none()
    }

    pub fn request(
        &self,
        workspace: &EvaluationWorkspace,
        row: &EvaluationRow,
    ) -> Option<EvaluationEvidenceAdd> {
        if !self.ok(workspace, row) {
            return None;
        }
        let source_id = self.source_id.trim().to_owned();
        Some(EvaluationEvidenceAdd {
            id: row.assessment.as_ref()?.id.clone(),
            expected_version: row.assessment.as_ref()?.version,
            source_type: self.source_type.trim().to_owned(),
            source_id: if source_id.is_empty() { None } else { Some(source_id) },
            description: self.description.trim().to_owned(),
            observed_on: self.observed_on.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationEvidenceDraft {
    pub req: EvaluationEvidenceAdd,
    pub key: String,
}

pub fn plan_evaluation_evidence(
    current: &Option<EvaluationEvidenceDraft>,
    workspace: &EvaluationWorkspace,
    row: &EvaluationRow,
    form: &EvaluationEvidenceForm,
) -> Option<EvaluationEvidenceDraft> {
    let req = form.request(workspace, row)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-evaluation-evidence")?;
    Some(EvaluationEvidenceDraft { req, key })
}

fn evaluation_detail_view(detail: &EvaluationDetail) -> Element {
    let assessment = &detail.assessment;
    rsx! {
        div {
            dl { class: "ppl-fields",
                div { class: "ppl-field", dt { "Status" } dd { "{assessment.status} · version {assessment.version}" } }
                div { class: "ppl-field", dt { "Period" } dd { "{assessment.period_start} to {assessment.period_end}" } }
                div { class: "ppl-field", dt { "Role" } dd { "{assessment.role_id} v{assessment.role_version}" } }
                div { class: "ppl-field", dt { "Created by" } dd { "{assessment.created_by}" } }
                div { class: "ppl-field", dt { "Evidence" } dd { "{detail.evidence.len()}" } }
                div { class: "ppl-field", dt { "History" } dd { "{detail.history.len()}" } }
            }
            div { class: "ppl-rows",
                for item in detail.evidence.clone() {
                    div { key: "{item.id}", class: "ppl-row",
                        span {
                            span { class: "ppl-row-title", "{item.description}" }
                            span { class: "ppl-row-sub", "{item.source_type} · {item.observed_on}" }
                        }
                    }
                }
            }
        }
    }
}

pub fn evaluation_role_refs(workspace: &EvaluationWorkspace) -> Vec<(String, i64)> {
    let mut refs: Vec<(String, i64)> = Vec::new();
    for row in &workspace.rows {
        if let (Some(id), Some(version)) = (&row.role_ref_id, row.role_ref_version) {
            let candidate = (id.clone(), version);
            if !refs.contains(&candidate) {
                refs.push(candidate);
            }
        }
        if let Some(assessment) = &row.assessment {
            if !assessment.role_id.is_empty() && assessment.role_version >= 1 {
                let candidate = (assessment.role_id.clone(), assessment.role_version);
                if !refs.contains(&candidate) {
                    refs.push(candidate);
                }
            }
        }
    }
    refs
}

#[allow(non_snake_case)]
pub fn EvaluationList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move { p.get_evaluation().await }
    });
    let mut query = use_signal(String::new);
    let mut state_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let mut f_engagement = use_signal(String::new);
    let mut f_role = use_signal(String::new);
    let mut f_start = use_signal(String::new);
    let mut f_end = use_signal(String::new);
    let mut f_reason = use_signal(String::new);
    let mut held = use_signal(|| None::<EvaluationCreateDraft>);
    let mut note = use_signal(String::new);
    let second = port.clone();
    let sent = use_resource(move || {
        let p = second.clone();
        async move {
            match held.read().clone() {
                Some(draft) => {
                    let result = p.create_evaluation(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = loaded.read();
    let workspace_now = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let total = workspace_now.as_ref().map(|found| found.rows.len()).unwrap_or(0);
    let query_text = query.read().clone();
    let state_text = state_pick.read().clone();
    let filtered = workspace_now
        .as_ref()
        .map(|found| filter_evaluations(found, &query_text, &state_text))
        .unwrap_or_default();
    let filtered_total = filtered.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let page_rows = page_slice(&filtered.iter().map(evaluation_row).collect::<Vec<_>>(), page_now);
    let state_options = workspace_now
        .as_ref()
        .map(evaluation_states_of)
        .unwrap_or_default();
    let role_refs = workspace_now
        .as_ref()
        .map(evaluation_role_refs)
        .unwrap_or_default();
    let filtered_active = !query_text.trim().is_empty() || !state_text.trim().is_empty();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        state_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let held_now = held.read().clone();
    let got_sent = sent.read();
    let paired = (*got_sent).clone().flatten();
    let result_now = match (&paired, &held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let busy = held_now.is_some() && result_now.is_none();
    let submit = {
        let workspace_snap = workspace_now.clone();
        let refs_snap = role_refs.clone();
        let sent_res = sent;
        Callback::new(move |_: ()| {
            if held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            note.set(String::new());
            let Some(found) = workspace_snap.clone() else {
                return;
            };
            let role_pick = f_role.read().clone();
            let role_parts: Vec<&str> = role_pick.split('@').collect();
            let (role_id, role_version) = if role_parts.len() == 2 {
                (
                    role_parts[0].to_owned(),
                    role_parts[1].parse::<i64>().unwrap_or(0).to_string(),
                )
            } else {
                (role_pick.clone(), String::new())
            };
            let _ = &refs_snap;
            let form = EvaluationCreateForm {
                engagement_id: f_engagement.read().clone(),
                cycle_id: found.cycle_id.clone().unwrap_or_default(),
                role_id,
                role_version,
                period_start: f_start.read().clone(),
                period_end: f_end.read().clone(),
                reason: f_reason.read().clone(),
            };
            let held_now = held.read().clone();
            match plan_evaluation_create(&held_now, &found, &form) {
                Some(draft) => {
                    held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    note.set(
                        form.error(&found)
                            .unwrap_or_else(|| "Review this assessment and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let f_engagement_text = f_engagement.read().clone();
    let f_role_text = f_role.read().clone();
    let f_start_text = f_start.read().clone();
    let f_end_text = f_end.read().clone();
    let f_reason_text = f_reason.read().clone();
    let note_text = note.read().clone();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("People evaluation", &holding_slug)}
            section { class: "ppl-card", aria_label: "People evaluation",
                h2 { class: "ppl-h2", "People evaluation" }
                p { class: "ppl-muted", "Annual assessments move from draft through submission and calibration to confirmation by a different person. Evidence stays tied to the assessment period." }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_list),
                    View::Ready(_) => rsx! {
                        if total > 0 {
                            div { class: "ppl-filters", role: "search",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-eval-search", "Search evaluations" }
                                    input {
                                        id: "ppl-eval-search",
                                        class: "ppl-input",
                                        r#type: "search",
                                        placeholder: "Name, job or department",
                                        value: "{query_text}",
                                        oninput: move |event| {
                                            query.set(event.value());
                                            page_no.set(0);
                                        },
                                    }
                                }
                                if state_options.len() > 1 {
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-eval-state", "State" }
                                        select {
                                            id: "ppl-eval-state",
                                            class: "ppl-input",
                                            value: "{state_text}",
                                            onchange: move |event| {
                                                state_pick.set(event.value());
                                                page_no.set(0);
                                            },
                                            option { value: "", "All states" }
                                            for state in state_options.clone() {
                                                option { key: "{state}", value: "{state}", "{state}" }
                                            }
                                        }
                                    }
                                }
                                if filtered_active {
                                    button {
                                        class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                        onclick: move |_| clear_filters.call(()),
                                        "Clear search"
                                    }
                                }
                            }
                            p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} people" }
                        }
                        if total == 0 {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No evaluations yet" }
                                p { class: "ppl-muted", "Employees in the current cycle will appear here." }
                            }
                        }
                        if total > 0 && page_rows.is_empty() {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No evaluations match" }
                                p { class: "ppl-muted", "Try a different search or clear the filters." }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    onclick: move |_| clear_filters.call(()),
                                    "Clear search"
                                }
                            }
                        }
                        div { class: "ppl-rows",
                            for row in page_rows.clone() {
                                div { key: "{row.id}", class: "ppl-row",
                                    span {
                                        span { class: "ppl-row-title", "{row.title}" }
                                        span { class: "ppl-row-sub", "{row.sub}" }
                                    }
                                    span { class: "ppl-row-amount", "{row.amount}" }
                                }
                            }
                        }
                        {pager(filtered_total, page_now, prev_page, next_page)}
                        if let Some(found) = &workspace_now {
                            if can_create_evaluation(found) && !role_refs.is_empty() {
                                h3 { class: "ppl-h2", "Start an assessment" }
                                div { class: "ppl-filters",
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-eval-engagement", "Employee" }
                                        select {
                                            id: "ppl-eval-engagement",
                                            class: "ppl-input",
                                            value: "{f_engagement_text}",
                                            onchange: move |event| f_engagement.set(event.value()),
                                            option { value: "", "Choose employee" }
                                            for row in found.rows.clone() {
                                                if row.assessment.is_none() {
                                                    option { key: "{row.employee.id}", value: "{row.employee.id}", "{row.employee.name}" }
                                                }
                                            }
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-eval-role", "Role profile" }
                                        select {
                                            id: "ppl-eval-role",
                                            class: "ppl-input",
                                            value: "{f_role_text}",
                                            onchange: move |event| f_role.set(event.value()),
                                            option { value: "", "Choose role" }
                                            for (role_id, role_version) in role_refs.clone() {
                                                option { key: "{role_id}@{role_version}", value: "{role_id}@{role_version}", "{role_id} v{role_version}" }
                                            }
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-eval-start", "Period start" }
                                        input {
                                            id: "ppl-eval-start",
                                            class: "ppl-input",
                                            r#type: "date",
                                            value: "{f_start_text}",
                                            onchange: move |event| f_start.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-eval-end", "Period end" }
                                        input {
                                            id: "ppl-eval-end",
                                            class: "ppl-input",
                                            r#type: "date",
                                            value: "{f_end_text}",
                                            onchange: move |event| f_end.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-eval-reason", "Reason" }
                                        input {
                                            id: "ppl-eval-reason",
                                            class: "ppl-input",
                                            r#type: "text",
                                            value: "{f_reason_text}",
                                            oninput: move |event| f_reason.set(event.value()),
                                        }
                                    }
                                }
                                if !note_text.is_empty() {
                                    p { class: "ppl-error", role: "alert", "{note_text}" }
                                }
                                if let Some(Ok(done)) = &result_now {
                                    p { class: "ppl-muted", role: "status", "Assessment started · {done.id} · {done.status}" }
                                }
                                if let Some(Err(error)) = &result_now {
                                    p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                                }
                                div { class: "ppl-form-actions",
                                    button {
                                        class: "ppl-btn",
                                        disabled: busy,
                                        onclick: move |_| submit.call(()),
                                        if busy { "Starting…" } else { "Start assessment" }
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn EvaluationRecord(port: Arc<dyn PeoplePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let workspace_res = use_resource(move || {
        let p = first.clone();
        async move { p.get_evaluation().await }
    });
    let second = port.clone();
    let want = id.clone();
    let detail_res = use_resource(move || {
        let p = second.clone();
        let want = want.clone();
        async move { p.get_evaluation_detail(&want).await }
    });
    let mut t_action = use_signal(|| "submit".to_owned());
    let mut t_reason = use_signal(String::new);
    let mut t_held = use_signal(|| None::<EvaluationTransitionDraft>);
    let mut t_note = use_signal(String::new);
    let third = port.clone();
    let t_sent = use_resource(move || {
        let p = third.clone();
        async move {
            match t_held.read().clone() {
                Some(draft) => {
                    let result = p.transition_evaluation(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut e_source = use_signal(|| "kpi".to_owned());
    let mut e_source_id = use_signal(String::new);
    let mut e_desc = use_signal(String::new);
    let mut e_observed = use_signal(String::new);
    let mut e_held = use_signal(|| None::<EvaluationEvidenceDraft>);
    let mut e_note = use_signal(String::new);
    let fourth = port.clone();
    let e_sent = use_resource(move || {
        let p = fourth.clone();
        async move {
            match e_held.read().clone() {
                Some(draft) => {
                    let result = p.add_evaluation_evidence(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got_ws = workspace_res.read();
    let workspace_now = match view((*got_ws).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let row_now = workspace_now
        .as_ref()
        .and_then(|found| selected_evaluation(found, &id).cloned());
    let got_detail = detail_res.read();
    let retry_ws = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail_res;
        r.restart();
    });
    let t_result = match (&(*t_sent.read()).clone().flatten(), &t_held.read().clone()) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let e_result = match (&(*e_sent.read()).clone().flatten(), &e_held.read().clone()) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let submit_transition = {
        let ws_snap = workspace_now.clone();
        let row_snap = row_now.clone();
        let sent_res = t_sent;
        Callback::new(move |_: ()| {
            if t_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            t_note.set(String::new());
            let (Some(found), Some(row)) = (ws_snap.clone(), row_snap.clone()) else {
                return;
            };
            let form = EvaluationTransitionForm {
                action: t_action.read().clone(),
                reason: t_reason.read().clone(),
            };
            let held_now = t_held.read().clone();
            match plan_evaluation_transition(&held_now, &found, &row, &form) {
                Some(draft) => {
                    t_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    t_note.set(
                        form.error(&found, &row)
                            .unwrap_or_else(|| "Review this step and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_evidence = {
        let ws_snap = workspace_now.clone();
        let row_snap = row_now.clone();
        let sent_res = e_sent;
        Callback::new(move |_: ()| {
            if e_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            e_note.set(String::new());
            let (Some(found), Some(row)) = (ws_snap.clone(), row_snap.clone()) else {
                return;
            };
            let form = EvaluationEvidenceForm {
                source_type: e_source.read().clone(),
                source_id: e_source_id.read().clone(),
                description: e_desc.read().clone(),
                observed_on: e_observed.read().clone(),
            };
            let held_now = e_held.read().clone();
            match plan_evaluation_evidence(&held_now, &found, &row, &form) {
                Some(draft) => {
                    e_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    e_note.set(
                        form.error(&found, &row)
                            .unwrap_or_else(|| "Review this evidence and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let t_action_text = t_action.read().clone();
    let t_reason_text = t_reason.read().clone();
    let t_note_text = t_note.read().clone();
    let e_source_text = e_source.read().clone();
    let e_source_id_text = e_source_id.read().clone();
    let e_desc_text = e_desc.read().clone();
    let e_observed_text = e_observed.read().clone();
    let e_note_text = e_note.read().clone();
    let t_busy = t_held.read().is_some() && t_result.is_none();
    let e_busy = e_held.read().is_some() && e_result.is_none();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Evaluation assessment", &holding_slug)}
            section { class: "ppl-card", aria_label: "Evaluation assessment record",
                match view((*got_ws).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_ws),
                    View::Ready(_) => rsx! {
                        if let Some(row) = &row_now {
                            p { class: "ppl-muted", "{row.employee.name} · {row.employee.job_title}" }
                            match view((*got_detail).as_ref()) {
                                View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                                View::Fail(error) => fail_block(error, retry_detail),
                                View::Ready(detail) => rsx! { {evaluation_detail_view(detail)} },
                            }
                            if let Some(found) = &workspace_now {
                                {
                                    let actions = evaluation_transition_actions(found, row);
                                    if !actions.is_empty() {
                                        rsx! {
                                            h3 { class: "ppl-h2", "Assessment step" }
                                            p { class: "ppl-muted", "Confirmation requires a different person from the creator and reviewer." }
                                            div { class: "ppl-filters",
                                                div { class: "ppl-filter",
                                                    label { class: "ppl-label", r#for: "ppl-evalrec-action", "Action" }
                                                    select {
                                                        id: "ppl-evalrec-action",
                                                        class: "ppl-input",
                                                        value: "{t_action_text}",
                                                        onchange: move |event| t_action.set(event.value()),
                                                        for action in actions.clone() {
                                                            option { key: "{action}", value: "{action}", "{action}" }
                                                        }
                                                    }
                                                }
                                                div { class: "ppl-filter",
                                                    label { class: "ppl-label", r#for: "ppl-evalrec-reason", "Reason" }
                                                    input {
                                                        id: "ppl-evalrec-reason",
                                                        class: "ppl-input",
                                                        r#type: "text",
                                                        value: "{t_reason_text}",
                                                        oninput: move |event| t_reason.set(event.value()),
                                                    }
                                                }
                                            }
                                            if !t_note_text.is_empty() {
                                                p { class: "ppl-error", role: "alert", "{t_note_text}" }
                                            }
                                            if let Some(Ok(done)) = &t_result {
                                                p { class: "ppl-muted", role: "status", "Recorded · {done.status} · version {done.version}" }
                                            }
                                            if let Some(Err(error)) = &t_result {
                                                p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                                            }
                                            div { class: "ppl-form-actions",
                                                button {
                                                    class: "ppl-btn",
                                                    disabled: t_busy,
                                                    onclick: move |_| submit_transition.call(()),
                                                    if t_busy { "Recording…" } else { "Record step" }
                                                }
                                            }
                                        }
                                    } else {
                                        rsx! {}
                                    }
                                }
                                if can_add_evaluation_evidence(found, row) {
                                    h3 { class: "ppl-h2", "Add evidence" }
                                    div { class: "ppl-filters",
                                        div { class: "ppl-filter",
                                            label { class: "ppl-label", r#for: "ppl-evalrec-source", "Source" }
                                            select {
                                                id: "ppl-evalrec-source",
                                                class: "ppl-input",
                                                value: "{e_source_text}",
                                                onchange: move |event| e_source.set(event.value()),
                                                for source in EVALUATION_EVIDENCE_SOURCES {
                                                    option { key: "{source}", value: "{source}", "{source}" }
                                                }
                                            }
                                        }
                                        div { class: "ppl-filter",
                                            label { class: "ppl-label", r#for: "ppl-evalrec-source-id", "Source record" }
                                            input {
                                                id: "ppl-evalrec-source-id",
                                                class: "ppl-input",
                                                r#type: "text",
                                                value: "{e_source_id_text}",
                                                oninput: move |event| e_source_id.set(event.value()),
                                            }
                                        }
                                        div { class: "ppl-filter",
                                            label { class: "ppl-label", r#for: "ppl-evalrec-desc", "Description" }
                                            input {
                                                id: "ppl-evalrec-desc",
                                                class: "ppl-input",
                                                r#type: "text",
                                                value: "{e_desc_text}",
                                                oninput: move |event| e_desc.set(event.value()),
                                            }
                                        }
                                        div { class: "ppl-filter",
                                            label { class: "ppl-label", r#for: "ppl-evalrec-observed", "Observed on" }
                                            input {
                                                id: "ppl-evalrec-observed",
                                                class: "ppl-input",
                                                r#type: "date",
                                                value: "{e_observed_text}",
                                                onchange: move |event| e_observed.set(event.value()),
                                            }
                                        }
                                    }
                                    if !e_note_text.is_empty() {
                                        p { class: "ppl-error", role: "alert", "{e_note_text}" }
                                    }
                                    if let Some(Ok(done)) = &e_result {
                                        p { class: "ppl-muted", role: "status", "Evidence added · {done.id}" }
                                    }
                                    if let Some(Err(error)) = &e_result {
                                        p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                                    }
                                    div { class: "ppl-form-actions",
                                        button {
                                            class: "ppl-btn",
                                            disabled: e_busy,
                                            onclick: move |_| submit_evidence.call(()),
                                            if e_busy { "Adding…" } else { "Add evidence" }
                                        }
                                    }
                                }
                            }
                        } else {
                            {not_found("Evaluation assessment")}
                        }
                    },
                }
            }
        }
    }
}

pub fn hr_topic_rows(data: &HrTopicData) -> Vec<Row> {
    data.rows
        .iter()
        .map(|row| Row {
            id: row.id.clone(),
            title: row.label.clone(),
            sub: row.sub.clone(),
            amount: String::new(),
        })
        .collect()
}

pub fn filter_hr_rows(rows: &[HrTopicRow], query: &str) -> Vec<HrTopicRow> {
    let needle = query.trim().to_lowercase();
    rows.iter()
        .filter(|row| {
            needle.is_empty()
                || [row.id.as_str(), row.label.as_str(), row.sub.as_str()]
                    .iter()
                    .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn can_open_hr_topic(topics: &[String], topic: &str) -> bool {
    topics.iter().any(|found| found == topic.trim())
}

#[allow(non_snake_case)]
pub fn HrSettingsList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let topics_res = use_resource(move || {
        let p = first.clone();
        async move { p.list_hr_topics().await }
    });
    let mut topic_pick = use_signal(String::new);
    let mut query = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let second = port.clone();
    let topic_res = use_resource(move || {
        let p = second.clone();
        async move {
            let topic = topic_pick.read().clone();
            if topic.trim().is_empty() {
                return None;
            }
            Some(p.get_hr_topic(&topic).await)
        }
    });
    let got_topics = topics_res.read();
    let topics_now = match view((*got_topics).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let got_topic = topic_res.read();
    let topic_data = (*got_topic).clone().flatten();
    let topic_error = match &topic_data {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let rows_now = topic_data
        .as_ref()
        .and_then(|result| result.as_ref().ok().cloned())
        .map(|data| data.rows)
        .unwrap_or_default();
    let query_text = query.read().clone();
    let filtered = filter_hr_rows(&rows_now, &query_text);
    let filtered_total = filtered.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let page_rows = page_slice(&hr_topic_rows(&HrTopicData {
        topic: topic_pick.read().clone(),
        rows: filtered.clone(),
    }), page_now);
    let retry_topics = Callback::new(move |_: ()| {
        let mut r = topics_res;
        r.restart();
    });
    let retry_topic = Callback::new(move |_: ()| {
        let mut r = topic_res;
        r.restart();
    });
    let topic_text = topic_pick.read().clone();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("HR settings", &holding_slug)}
            section { class: "ppl-card", aria_label: "HR settings",
                h2 { class: "ppl-h2", "HR settings" }
                p { class: "ppl-muted", "Company-scope HR settings topics available to your role. Choose a topic to load its current records." }
                match view((*got_topics).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_topics),
                    View::Ready(_) => rsx! {
                        if let Some(topics) = &topics_now {
                            if topics.is_empty() {
                                div { class: "ppl-empty",
                                    p { class: "ppl-empty-title", "No HR settings topics" }
                                    p { class: "ppl-muted", "Your role cannot open HR settings topics at Company scope." }
                                }
                            } else {
                                div { class: "ppl-filters",
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-hr-topic", "Topic" }
                                        select {
                                            id: "ppl-hr-topic",
                                            class: "ppl-input",
                                            value: "{topic_text}",
                                            onchange: move |event| {
                                                topic_pick.set(event.value());
                                                page_no.set(0);
                                            },
                                            option { value: "", "Choose topic" }
                                            for topic in topics.clone() {
                                                option { key: "{topic}", value: "{topic}", "{topic}" }
                                            }
                                        }
                                    }
                                }
                                if !topic_text.is_empty() {
                                    div { class: "ppl-filters", role: "search",
                                        div { class: "ppl-filter",
                                            label { class: "ppl-label", r#for: "ppl-hr-search", "Search {topic_text}" }
                                            input {
                                                id: "ppl-hr-search",
                                                class: "ppl-input",
                                                r#type: "search",
                                                placeholder: "Name or reference",
                                                value: "{query_text}",
                                                oninput: move |event| {
                                                    query.set(event.value());
                                                    page_no.set(0);
                                                },
                                            }
                                        }
                                    }
                                    if topic_data.is_none() {
                                        p { class: "ppl-muted", "Loading…" }
                                    }
                                    if let Some(error) = &topic_error {
                                        {fail_block(error, retry_topic)}
                                    }
                                    if topic_data.is_some() {
                                        p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {rows_now.len()} records" }
                                    }
                                    if filtered_total == 0 && topic_data.is_some() {
                                        div { class: "ppl-empty",
                                            p { class: "ppl-empty-title", "No records in this topic" }
                                            p { class: "ppl-muted", "Current records for this topic will appear here." }
                                        }
                                    }
                                    div { class: "ppl-rows",
                                        for row in page_rows.clone() {
                                            div { key: "{row.id}", class: "ppl-row",
                                                span {
                                                    span { class: "ppl-row-title", "{row.title}" }
                                                    span { class: "ppl-row-sub", "{row.sub}" }
                                                }
                                                span { class: "ppl-row-amount", "{row.amount}" }
                                            }
                                        }
                                    }
                                    {
                                        let prev_page = Callback::new(move |_: ()| {
                                            let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
                                            page_no.set(now);
                                        });
                                        let next_page = Callback::new(move |_: ()| {
                                            let now = clamp_page(filtered_total, *page_no.read()) + 1;
                                            page_no.set(now);
                                        });
                                        rsx! { {pager(filtered_total, page_now, prev_page, next_page)} }
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

pub fn retirement_cases(data: &LifecycleData) -> Vec<crate::port::LifecycleCase> {
    data.cases
        .iter()
        .filter(|case| {
            case.kind == "offboarding" && case.departure_reason.as_deref() == Some("retirement")
        })
        .cloned()
        .collect()
}

pub fn retirement_tasks<'a>(
    data: &'a LifecycleData,
    case_ids: &[String],
) -> Vec<&'a LifecycleTask> {
    data.tasks
        .iter()
        .filter(|task| {
            task.case_id
                .as_deref()
                .is_some_and(|case_id| case_ids.iter().any(|wanted| wanted == case_id))
        })
        .collect()
}

pub fn clearance_task_row(task: &LifecycleTask) -> Row {
    Row {
        id: task.id.clone(),
        title: task.title.clone(),
        sub: join_bits(&[
            &task.status,
            &task.clearance_type.clone().unwrap_or_default(),
        ]),
        amount: format!("v{}", task.version),
    }
}

pub fn can_complete_clearance_task(data: &LifecycleData, task: &LifecycleTask) -> bool {
    data.can_manage && task.status == "pending"
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClearanceCompleteDraft {
    pub req: crate::port::LifecycleTaskComplete,
    pub key: String,
}

pub fn plan_clearance_complete(
    current: &Option<ClearanceCompleteDraft>,
    data: &LifecycleData,
    task: &LifecycleTask,
) -> Option<ClearanceCompleteDraft> {
    if !can_complete_clearance_task(data, task) || task.version < 1 {
        return None;
    }
    let req = crate::port::LifecycleTaskComplete {
        id: task.id.clone(),
        expected_version: task.version,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-lifecycle-task-complete")?;
    Some(ClearanceCompleteDraft { req, key })
}

#[allow(non_snake_case)]
pub fn RetirementList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move { p.get_lifecycle().await }
    });
    let mut task_pick = use_signal(String::new);
    let mut held = use_signal(|| None::<ClearanceCompleteDraft>);
    let mut note = use_signal(String::new);
    let second = port.clone();
    let sent = use_resource(move || {
        let p = second.clone();
        async move {
            match held.read().clone() {
                Some(draft) => {
                    let result = p.complete_lifecycle_task(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = loaded.read();
    let data_now = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let cases = data_now.as_ref().map(retirement_cases).unwrap_or_default();
    let case_ids: Vec<String> = cases.iter().map(|case| case.id.clone()).collect();
    let tasks: Vec<LifecycleTask> = data_now
        .as_ref()
        .map(|found| retirement_tasks(found, &case_ids).into_iter().cloned().collect())
        .unwrap_or_default();
    let retry = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let held_now = held.read().clone();
    let got_sent = sent.read();
    let paired = (*got_sent).clone().flatten();
    let result_now = match (&paired, &held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let busy = held_now.is_some() && result_now.is_none();
    let submit = {
        let data_snap = data_now.clone();
        let tasks_snap = tasks.clone();
        let sent_res = sent;
        Callback::new(move |_: ()| {
            if held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            note.set(String::new());
            let (Some(found), Some(task)) = (
                data_snap.clone(),
                tasks_snap
                    .iter()
                    .find(|candidate| candidate.id == task_pick.read().trim())
                    .cloned(),
            ) else {
                note.set("Choose the current clearance task to complete.".to_owned());
                return;
            };
            let held_now = held.read().clone();
            match plan_clearance_complete(&held_now, &found, &task) {
                Some(draft) => {
                    held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    note.set("This clearance task cannot be completed now.".to_owned());
                }
            }
        })
    };
    let task_text = task_pick.read().clone();
    let note_text = note.read().clone();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Retirement clearance", &holding_slug)}
            section { class: "ppl-card", aria_label: "Retirement clearance",
                h2 { class: "ppl-h2", "Retirement clearance" }
                p { class: "ppl-muted", "Retirement offboarding cases and their clearance tasks. Completing a task records only that clearance step; payroll and finance owners stay responsible for their own checks." }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(_) => rsx! {
                        if let Some(found) = &data_now {
                            if cases.is_empty() {
                                div { class: "ppl-empty",
                                    p { class: "ppl-empty-title", "No retirement cases" }
                                    p { class: "ppl-muted", "Retirement offboarding cases in your scope will appear here." }
                                }
                            }
                            div { class: "ppl-rows",
                                for case in cases.clone() {
                                    div { key: "{case.id}", class: "ppl-row",
                                        span {
                                            span { class: "ppl-row-title", "{case.kind} · {case.status}" }
                                            span { class: "ppl-row-sub", "Person {case.person_id} · version {case.version}" }
                                        }
                                        span { class: "ppl-row-amount", "{case.id}" }
                                    }
                                }
                                for task in tasks.clone() {
                                    {
                                        let row = clearance_task_row(&task);
                                        rsx! {
                                            div { key: "{row.id}", class: "ppl-row",
                                                span {
                                                    span { class: "ppl-row-title", "{row.title}" }
                                                    span { class: "ppl-row-sub", "{row.sub}" }
                                                }
                                                span { class: "ppl-row-amount", "{row.amount}" }
                                            }
                                        }
                                    }
                                }
                            }
                            {
                                let pending: Vec<LifecycleTask> = tasks
                                    .iter()
                                    .filter(|task| can_complete_clearance_task(found, task))
                                    .cloned()
                                    .collect();
                                if !pending.is_empty() {
                                    rsx! {
                                        h3 { class: "ppl-h2", "Complete a clearance task" }
                                        div { class: "ppl-filters",
                                            div { class: "ppl-filter",
                                                label { class: "ppl-label", r#for: "ppl-retire-task", "Task" }
                                                select {
                                                    id: "ppl-retire-task",
                                                    class: "ppl-input",
                                                    value: "{task_text}",
                                                    onchange: move |event| task_pick.set(event.value()),
                                                    option { value: "", "Choose task" }
                                                    for task in pending.clone() {
                                                        option { key: "{task.id}", value: "{task.id}", "{task.title} · {task.clearance_type.clone().unwrap_or_default()}" }
                                                    }
                                                }
                                            }
                                        }
                                        if !note_text.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{note_text}" }
                                        }
                                        if let Some(Ok(done)) = &result_now {
                                            p { class: "ppl-muted", role: "status", "Task completed · {done.status} · version {done.version}" }
                                        }
                                        if let Some(Err(error)) = &result_now {
                                            p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                                        }
                                        div { class: "ppl-form-actions",
                                            button {
                                                class: "ppl-btn",
                                                disabled: busy,
                                                onclick: move |_| submit.call(()),
                                                if busy { "Completing…" } else { "Complete task" }
                                            }
                                        }
                                    }
                                } else {
                                    rsx! {}
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

pub fn can_move_batch(data: &LifecycleData) -> bool {
    data.can_manage && !data.positions.is_empty()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MoveBatchForm {
    pub engagement_id: String,
    pub position_id: String,
    pub manager_person_id: String,
    pub accept_recommended_leave: bool,
    pub effective_at: String,
    pub timezone: String,
    pub reason: String,
}

impl MoveBatchForm {
    pub fn error(&self, data: &LifecycleData) -> Option<String> {
        if !can_move_batch(data) {
            return Some("This workspace cannot prepare placement moves.".to_owned());
        }
        let engagement = self.engagement_id.trim();
        if !data
            .roster
            .iter()
            .any(|person| person.engagement_id.as_deref() == Some(engagement))
        {
            return Some("Choose an employee from the current roster.".to_owned());
        }
        let position = self.position_id.trim();
        if !data
            .positions
            .iter()
            .any(|found| found.id == position && found.active)
        {
            return Some("Choose an active target position.".to_owned());
        }
        let manager = self.manager_person_id.trim();
        if !manager.is_empty()
            && !data
                .roster
                .iter()
                .any(|person| person.person_id == manager)
        {
            return Some("Choose the manager from the current roster or leave it unchanged.".to_owned());
        }
        match self.effective_at.trim().parse::<i64>() {
            Ok(value) if value >= 1 => {}
            _ => return Some("Enter the effective time as epoch milliseconds.".to_owned()),
        }
        let timezone = self.timezone.trim();
        if timezone.is_empty()
            || timezone.chars().count() > 80
            || !timezone
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+' | '/'))
        {
            return Some("Choose a valid timezone.".to_owned());
        }
        if !(3..=1000).contains(&self.reason.trim().chars().count()) {
            return Some("Enter a move reason between 3 and 1000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self, data: &LifecycleData) -> bool {
        self.error(data).is_none()
    }

    pub fn request(&self, data: &LifecycleData) -> Option<BatchMoveInput> {
        if !self.ok(data) {
            return None;
        }
        let manager = self.manager_person_id.trim();
        Some(BatchMoveInput {
            effective_at: self.effective_at.trim().parse().ok()?,
            timezone: self.timezone.trim().to_owned(),
            reason: self.reason.trim().to_owned(),
            items: vec![BatchMoveItem {
                engagement_id: self.engagement_id.trim().to_owned(),
                position_id: self.position_id.trim().to_owned(),
                manager_person_id: if manager.is_empty() {
                    None
                } else {
                    Some(manager.to_owned())
                },
                accept_recommended_leave: self.accept_recommended_leave,
                supersede: None,
            }],
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveBatchPreviewDraft {
    pub req: BatchMoveInput,
    pub key: String,
}

pub fn plan_move_batch_preview(
    current: &Option<MoveBatchPreviewDraft>,
    data: &LifecycleData,
    form: &MoveBatchForm,
) -> Option<MoveBatchPreviewDraft> {
    let req = form.request(data)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-move-batch-preview")?;
    Some(MoveBatchPreviewDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveBatchSubmitDraft {
    pub req: BatchMoveInput,
    pub token: String,
    pub key: String,
}

pub fn plan_move_batch_submit(
    current: &Option<MoveBatchSubmitDraft>,
    preview_draft: &MoveBatchPreviewDraft,
    preview: &BatchMovePreview,
) -> Option<MoveBatchSubmitDraft> {
    if !preview.ready || preview.token.is_none() || preview.items.is_empty() {
        return None;
    }
    if preview.items.iter().any(|item| !item.ready) {
        return None;
    }
    let token = preview.token.clone()?;
    if token.chars().count() != 64 {
        return None;
    }
    let req = preview_draft.req.clone();
    if let Some(held) = current {
        if held.req == req && held.token == token && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-move-batch-submit")?;
    Some(MoveBatchSubmitDraft { req, token, key })
}

pub fn batch_preview_blockers(preview: &BatchMovePreview) -> Vec<String> {
    preview
        .items
        .iter()
        .flat_map(|item| item.blockers.iter().cloned())
        .collect()
}

#[allow(non_snake_case)]
pub fn MoveBatchReview(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move { p.get_lifecycle().await }
    });
    let mut f_engagement = use_signal(String::new);
    let mut f_position = use_signal(String::new);
    let mut f_manager = use_signal(String::new);
    let mut f_leave = use_signal(|| false);
    let mut f_effective = use_signal(String::new);
    let mut f_timezone = use_signal(|| "Asia/Bangkok".to_owned());
    let mut f_reason = use_signal(String::new);
    let mut p_held = use_signal(|| None::<MoveBatchPreviewDraft>);
    let mut p_note = use_signal(String::new);
    let second = port.clone();
    let p_sent = use_resource(move || {
        let p = second.clone();
        async move {
            match p_held.read().clone() {
                Some(draft) => {
                    let result = p.preview_move_batch(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut s_held = use_signal(|| None::<MoveBatchSubmitDraft>);
    let mut s_note = use_signal(String::new);
    let third = port.clone();
    let s_sent = use_resource(move || {
        let p = third.clone();
        async move {
            match s_held.read().clone() {
                Some(draft) => {
                    let result = p
                        .submit_move_batch(&draft.req, &draft.token, &draft.key)
                        .await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = loaded.read();
    let data_now = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let p_result = match (&(*p_sent.read()).clone().flatten(), &p_held.read().clone()) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let s_result = match (&(*s_sent.read()).clone().flatten(), &s_held.read().clone()) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let preview_now = match &p_result {
        Some(Ok(found)) => Some(found.clone()),
        _ => None,
    };
    let preview_draft = p_held.read().clone();
    let submit_ready = match (&preview_draft, &preview_now) {
        (Some(draft), Some(preview)) => {
            plan_move_batch_submit(&s_held.read().clone(), draft, preview).is_some()
        }
        _ => false,
    };
    let submit_preview = {
        let data_snap = data_now.clone();
        let p_sent_res = p_sent;
        Callback::new(move |_: ()| {
            if p_held.read().is_some() && (*p_sent_res.read()).is_none() {
                return;
            }
            p_note.set(String::new());
            s_held.set(None);
            let Some(found) = data_snap.clone() else {
                return;
            };
            let form = MoveBatchForm {
                engagement_id: f_engagement.read().clone(),
                position_id: f_position.read().clone(),
                manager_person_id: f_manager.read().clone(),
                accept_recommended_leave: *f_leave.read(),
                effective_at: f_effective.read().clone(),
                timezone: f_timezone.read().clone(),
                reason: f_reason.read().clone(),
            };
            let held_now = p_held.read().clone();
            match plan_move_batch_preview(&held_now, &found, &form) {
                Some(draft) => {
                    p_held.set(Some(draft));
                    let mut r = p_sent_res;
                    r.restart();
                }
                None => {
                    p_note.set(
                        form.error(&found)
                            .unwrap_or_else(|| "Review this move and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_move = {
        let draft_snap = preview_draft.clone();
        let preview_snap = preview_now.clone();
        let s_sent_res = s_sent;
        Callback::new(move |_: ()| {
            if s_held.read().is_some() && (*s_sent_res.read()).is_none() {
                return;
            }
            s_note.set(String::new());
            let (Some(draft), Some(preview)) = (draft_snap.clone(), preview_snap.clone()) else {
                s_note.set("Preview this batch before submitting it.".to_owned());
                return;
            };
            let held_now = s_held.read().clone();
            match plan_move_batch_submit(&held_now, &draft, &preview) {
                Some(submit_draft) => {
                    s_held.set(Some(submit_draft));
                    let mut r = s_sent_res;
                    r.restart();
                }
                None => {
                    s_note.set("This batch preview is not ready to submit.".to_owned());
                }
            }
        })
    };
    let f_engagement_text = f_engagement.read().clone();
    let f_position_text = f_position.read().clone();
    let f_manager_text = f_manager.read().clone();
    let f_leave_now = *f_leave.read();
    let f_effective_text = f_effective.read().clone();
    let f_timezone_text = f_timezone.read().clone();
    let f_reason_text = f_reason.read().clone();
    let p_note_text = p_note.read().clone();
    let s_note_text = s_note.read().clone();
    let p_busy = p_held.read().is_some() && p_result.is_none();
    let s_busy = s_held.read().is_some() && s_result.is_none();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Move employees", &holding_slug)}
            section { class: "ppl-card", aria_label: "Placement batch move",
                h2 { class: "ppl-h2", "Move employees in a batch" }
                p { class: "ppl-muted", "Preview the placement batch first. Submission stays disabled until every item is ready and the preview token is present." }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(_) => rsx! {
                        if let Some(found) = &data_now {
                            if !can_move_batch(found) {
                                div { class: "ppl-empty",
                                    p { class: "ppl-empty-title", "Batch moves unavailable" }
                                    p { class: "ppl-muted", "Your role cannot prepare placement moves, or no active positions are available." }
                                }
                            } else {
                                div { class: "ppl-filters",
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-batch-engagement", "Employee" }
                                        select {
                                            id: "ppl-batch-engagement",
                                            class: "ppl-input",
                                            value: "{f_engagement_text}",
                                            onchange: move |event| f_engagement.set(event.value()),
                                            option { value: "", "Choose employee" }
                                            for person in found.roster.clone() {
                                                if let Some(engagement) = &person.engagement_id {
                                                    option { key: "{engagement}", value: "{engagement}", "{person.name}" }
                                                }
                                            }
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-batch-position", "Target position" }
                                        select {
                                            id: "ppl-batch-position",
                                            class: "ppl-input",
                                            value: "{f_position_text}",
                                            onchange: move |event| f_position.set(event.value()),
                                            option { value: "", "Choose position" }
                                            for position in found.positions.clone() {
                                                if position.active {
                                                    option { key: "{position.id}", value: "{position.id}", "{position.title}" }
                                                }
                                            }
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-batch-manager", "Manager" }
                                        select {
                                            id: "ppl-batch-manager",
                                            class: "ppl-input",
                                            value: "{f_manager_text}",
                                            onchange: move |event| f_manager.set(event.value()),
                                            option { value: "", "Unchanged" }
                                            for person in found.roster.clone() {
                                                option { key: "{person.person_id}", value: "{person.person_id}", "{person.name}" }
                                            }
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-batch-leave", "Accept recommended leave" }
                                        input {
                                            id: "ppl-batch-leave",
                                            class: "ppl-input",
                                            r#type: "checkbox",
                                            checked: f_leave_now,
                                            onchange: move |event| f_leave.set(event.checked()),
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-batch-effective", "Effective at (epoch ms)" }
                                        input {
                                            id: "ppl-batch-effective",
                                            class: "ppl-input",
                                            r#type: "text",
                                            inputmode: "numeric",
                                            value: "{f_effective_text}",
                                            oninput: move |event| f_effective.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-batch-timezone", "Timezone" }
                                        input {
                                            id: "ppl-batch-timezone",
                                            class: "ppl-input",
                                            r#type: "text",
                                            value: "{f_timezone_text}",
                                            oninput: move |event| f_timezone.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-batch-reason", "Reason" }
                                        input {
                                            id: "ppl-batch-reason",
                                            class: "ppl-input",
                                            r#type: "text",
                                            value: "{f_reason_text}",
                                            oninput: move |event| f_reason.set(event.value()),
                                        }
                                    }
                                }
                                if !p_note_text.is_empty() {
                                    p { class: "ppl-error", role: "alert", "{p_note_text}" }
                                }
                                if let Some(Err(error)) = &p_result {
                                    p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                                }
                                div { class: "ppl-form-actions",
                                    button {
                                        class: "ppl-btn",
                                        disabled: p_busy,
                                        onclick: move |_| submit_preview.call(()),
                                        if p_busy { "Previewing…" } else { "Preview batch" }
                                    }
                                }
                                if let Some(preview) = &preview_now {
                                    h3 { class: "ppl-h2", if preview.ready { "Preview ready" } else { "Preview blocked" } }
                                    div { class: "ppl-rows",
                                        for item in preview.items.clone() {
                                            div { key: "{item.engagement_id}", class: "ppl-row",
                                                span {
                                                    span { class: "ppl-row-title", "{item.engagement_id}" }
                                                    span { class: "ppl-row-sub", "{item.blockers.join(\"; \")}" }
                                                }
                                                span { class: "ppl-row-amount", if item.ready { "ready" } else { "blocked" } }
                                            }
                                        }
                                    }
                                    if !s_note_text.is_empty() {
                                        p { class: "ppl-error", role: "alert", "{s_note_text}" }
                                    }
                                    if let Some(Ok(done)) = &s_result {
                                        p { class: "ppl-muted", role: "status", "Batch submitted · {done.count} placements" }
                                    }
                                    if let Some(Err(error)) = &s_result {
                                        p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                                    }
                                    div { class: "ppl-form-actions",
                                        button {
                                            class: "ppl-btn",
                                            disabled: s_busy || !submit_ready,
                                            onclick: move |_| submit_move.call(()),
                                            if s_busy { "Submitting…" } else { "Submit batch" }
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

pub fn payroll_summary_tiles(summary: &PayrollSummary) -> Vec<(String, String)> {
    vec![
        ("People".to_owned(), summary.people.to_string()),
        ("Active".to_owned(), summary.active.to_string()),
        ("Contractors".to_owned(), summary.contractors.to_string()),
        ("Payroll runs".to_owned(), summary.payroll_runs.to_string()),
        ("Pending leave".to_owned(), summary.pending_leave.to_string()),
    ]
}

pub fn named_rows(rows: &[NamedRow]) -> Vec<Row> {
    rows.iter()
        .map(|row| Row {
            id: row.id.clone(),
            title: row.label.clone(),
            sub: String::new(),
            amount: String::new(),
        })
        .collect()
}

#[allow(non_snake_case)]
pub fn PayrollDashboard(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let summary_res = use_resource(move || {
        let p = first.clone();
        async move { p.get_payroll_summary().await }
    });
    let second = port.clone();
    let runs_res = use_resource(move || {
        let p = second.clone();
        async move { p.list_runs().await }
    });
    let got_summary = summary_res.read();
    let got_runs = runs_res.read();
    let retry_summary = Callback::new(move |_: ()| {
        let mut r = summary_res;
        r.restart();
    });
    let retry_runs = Callback::new(move |_: ()| {
        let mut r = runs_res;
        r.restart();
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Payroll dashboard", &holding_slug)}
            section { class: "ppl-card", aria_label: "Payroll summary",
                h2 { class: "ppl-h2", "Payroll at a glance" }
                match view((*got_summary).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_summary),
                    View::Ready(summary) => rsx! {
                        div { class: "ppl-tiles",
                            for (label, value) in payroll_summary_tiles(summary) {
                                div { key: "{label}", class: "ppl-tile",
                                    span { class: "ppl-tile-label", "{label}" }
                                    span { class: "ppl-tile-value", "{value}" }
                                }
                            }
                        }
                    },
                }
            }
            section { class: "ppl-card", aria_label: "Recent payroll runs",
                h2 { class: "ppl-h2", "Recent payroll runs" }
                match view((*got_runs).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_runs),
                    View::Ready(page) => rsx! {
                        if page.items.is_empty() {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No payroll runs yet" }
                                p { class: "ppl-muted", "Payroll run history will appear here." }
                            }
                        }
                        div { class: "ppl-rows",
                            for row in page_slice(&run_rows(page), 0) {
                                div { key: "{row.id}", class: "ppl-row",
                                    span {
                                        span { class: "ppl-row-title", "{row.title}" }
                                        span { class: "ppl-row-sub", "{row.sub}" }
                                    }
                                    span { class: "ppl-row-amount", "{row.amount}" }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn thai_employee_of<'a>(
    configuration: &'a ThaiConfiguration,
    engagement_id: &str,
) -> Option<&'a ThaiEmployeeRow> {
    configuration
        .employees
        .iter()
        .find(|employee| employee.id == engagement_id.trim())
}

pub fn thai_profile_row(profile: &ThaiProfileRow, employees: &[ThaiEmployeeRow]) -> Row {
    let title = employees
        .iter()
        .find(|employee| employee.id == profile.engagement_id)
        .map(|employee| employee.legal_name.clone())
        .unwrap_or_else(|| profile.engagement_id.clone());
    let span = format!(
        "{} · {} – {}",
        profile.tax_year, profile.effective_from, profile.effective_to
    );
    Row {
        id: profile.id.clone(),
        title,
        sub: join_bits(&[&profile.status, &span]),
        amount: format!("record v{}", profile.version),
    }
}

pub fn thai_profile_rows(profiles: &[ThaiProfileRow], employees: &[ThaiEmployeeRow]) -> Vec<Row> {
    profiles
        .iter()
        .map(|profile| thai_profile_row(profile, employees))
        .collect()
}

pub fn thai_profile_statuses_of(profiles: &[ThaiProfileRow]) -> Vec<String> {
    distinct(profiles.iter().map(|profile| profile.status.clone()))
}

pub fn filter_thai_profiles(
    profiles: &[ThaiProfileRow],
    employees: &[ThaiEmployeeRow],
    query: &str,
    status: &str,
) -> Vec<ThaiProfileRow> {
    let needle = query.trim().to_lowercase();
    let status = status.trim();
    profiles
        .iter()
        .filter(|profile| status.is_empty() || profile.status.eq_ignore_ascii_case(status))
        .filter(|profile| {
            let tax_year = profile.tax_year.to_string();
            needle.is_empty()
                || [
                    profile.id.as_str(),
                    profile.engagement_id.as_str(),
                    employees
                        .iter()
                        .find(|employee| employee.id == profile.engagement_id)
                        .map(|employee| employee.legal_name.as_str())
                        .unwrap_or_default(),
                    profile.status.as_str(),
                    tax_year.as_str(),
                    profile.effective_from.as_str(),
                    profile.effective_to.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_thai_profile<'a>(
    profiles: &'a [ThaiProfileRow],
    id: &str,
) -> Option<&'a ThaiProfileRow> {
    profiles.iter().find(|profile| profile.id == id)
}

pub fn can_decide_thai_profile(profile: &ThaiProfileRow, action: &str) -> bool {
    matches!(
        (profile.status.trim(), action.trim()),
        ("draft", "approve") | ("approved", "supersede")
    )
}

pub fn thai_decide_actions(profile: &ThaiProfileRow) -> Vec<&'static str> {
    match profile.status.trim() {
        "draft" => vec!["approve"],
        "approved" => vec!["supersede"],
        _ => vec![],
    }
}

pub fn can_create_thai_profile(configuration: &ThaiConfiguration) -> bool {
    !configuration.employees.is_empty()
}

fn thai_minor_of(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let parsed: i128 = trimmed.parse().ok()?;
    if parsed > 9_007_199_254_740_991 {
        return None;
    }
    i64::try_from(parsed).ok()
}

fn thai_flag_of(value: &str) -> Option<bool> {
    match value.trim() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThaiProfileCreateForm {
    pub engagement_id: String,
    pub tax_year: String,
    pub effective_from: String,
    pub effective_to: String,
    pub verified_annual_deductions_minor: String,
    pub scheduled_pays_in_year: String,
    pub social_security_eligible: String,
    pub social_security_exemption_evidence: String,
    pub opening_through_date: String,
    pub opening_taxable_minor: String,
    pub opening_irregular_minor: String,
    pub opening_withheld_minor: String,
    pub prior_income_complete: String,
    pub evidence_ref: String,
}

impl ThaiProfileCreateForm {
    pub fn error(&self, configuration: &ThaiConfiguration) -> Option<String> {
        if thai_employee_of(configuration, &self.engagement_id).is_none() {
            return Some("Choose a listed THB employee.".to_owned());
        }
        let tax_year: i64 = match self.tax_year.trim().parse() {
            Ok(value) if (2000..=2200).contains(&value) => value,
            _ => return Some("taxYear must be an integer from 2000 to 2200.".to_owned()),
        };
        for value in [
            self.effective_from.trim(),
            self.effective_to.trim(),
            self.opening_through_date.trim(),
        ] {
            if !valid_date(value) {
                return Some("Field must be a valid date.".to_owned());
            }
        }
        match self.scheduled_pays_in_year.trim().parse::<i64>() {
            Ok(value) if (1..=12).contains(&value) => {}
            _ => {
                return Some(
                    "scheduledPaysInYear must be an integer from 1 to 12.".to_owned(),
                );
            }
        }
        for value in [
            self.verified_annual_deductions_minor.as_str(),
            self.opening_taxable_minor.as_str(),
            self.opening_irregular_minor.as_str(),
            self.opening_withheld_minor.as_str(),
        ] {
            if thai_minor_of(value).is_none() {
                return Some("Field must be a nonnegative integer amount.".to_owned());
            }
        }
        let eligible = match thai_flag_of(&self.social_security_eligible) {
            Some(value) => value,
            None => return Some("Choose whether Section 33 applies.".to_owned()),
        };
        let exemption = self.social_security_exemption_evidence.trim();
        if !eligible && exemption.is_empty() {
            return Some("Record the verified Section 33 exemption evidence.".to_owned());
        }
        if !exemption.is_empty() {
            let count = exemption.chars().count();
            if count < 3 {
                return Some("Field is too short.".to_owned());
            }
            if count > 2000 {
                return Some("Field is too long.".to_owned());
            }
        }
        if thai_flag_of(&self.prior_income_complete).is_none() {
            return Some("Confirm whether prior income is complete.".to_owned());
        }
        if !(8..=2000).contains(&self.evidence_ref.trim().chars().count()) {
            return Some("Evidence reference must be between 8 and 2000 characters.".to_owned());
        }
        let taxable = thai_minor_of(&self.opening_taxable_minor).unwrap_or(0);
        let irregular = thai_minor_of(&self.opening_irregular_minor).unwrap_or(0);
        let year = tax_year.to_string();
        let from = self.effective_from.trim();
        let to = self.effective_to.trim();
        if from > to
            || !from.starts_with(&year)
            || !to.starts_with(&year)
            || self.opening_through_date.trim() >= from
            || irregular > taxable
        {
            return Some(
                "Use an evidence interval within one tax year and opening YTD ending before it."
                    .to_owned(),
            );
        }
        None
    }

    pub fn ok(&self, configuration: &ThaiConfiguration) -> bool {
        self.error(configuration).is_none()
    }

    pub fn request(&self, configuration: &ThaiConfiguration) -> Option<ThaiProfileCreate> {
        if !self.ok(configuration) {
            return None;
        }
        let employee = thai_employee_of(configuration, &self.engagement_id)?;
        let exemption = self.social_security_exemption_evidence.trim();
        Some(ThaiProfileCreate {
            engagement_id: employee.id.clone(),
            expected_engagement_version: employee.version,
            tax_year: self.tax_year.trim().parse().ok()?,
            effective_from: self.effective_from.trim().to_owned(),
            effective_to: self.effective_to.trim().to_owned(),
            verified_annual_deductions_minor: thai_minor_of(
                &self.verified_annual_deductions_minor,
            )?,
            scheduled_pays_in_year: self.scheduled_pays_in_year.trim().parse().ok()?,
            social_security_eligible: thai_flag_of(&self.social_security_eligible)?,
            social_security_exemption_evidence: if exemption.is_empty() {
                None
            } else {
                Some(exemption.to_owned())
            },
            opening_through_date: self.opening_through_date.trim().to_owned(),
            opening_taxable_minor: thai_minor_of(&self.opening_taxable_minor)?,
            opening_irregular_minor: thai_minor_of(&self.opening_irregular_minor)?,
            opening_withheld_minor: thai_minor_of(&self.opening_withheld_minor)?,
            prior_income_complete: thai_flag_of(&self.prior_income_complete)?,
            evidence_ref: self.evidence_ref.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThaiProfileCreateDraft {
    pub req: ThaiProfileCreate,
    pub key: String,
}

pub fn plan_thai_profile_create(
    current: &Option<ThaiProfileCreateDraft>,
    form: &ThaiProfileCreateForm,
    configuration: &ThaiConfiguration,
) -> Option<ThaiProfileCreateDraft> {
    let req = form.request(configuration)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-thai-profile")?;
    Some(ThaiProfileCreateDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThaiProfileDecisionForm {
    pub action: String,
    pub reason: String,
}

impl ThaiProfileDecisionForm {
    pub fn error(&self, profile: &ThaiProfileRow) -> Option<String> {
        if !can_decide_thai_profile(profile, &self.action) {
            return Some("This profile cannot take that decision now.".to_owned());
        }
        if !(8..=2000).contains(&self.reason.trim().chars().count()) {
            return Some("Decision reason must be between 8 and 2000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self, profile: &ThaiProfileRow) -> bool {
        self.error(profile).is_none()
    }

    pub fn request(&self, profile: &ThaiProfileRow) -> Option<ThaiProfileDecision> {
        if !self.ok(profile) {
            return None;
        }
        Some(ThaiProfileDecision {
            id: profile.id.clone(),
            expected_version: profile.version,
            action: self.action.trim().to_owned(),
            reason: self.reason.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiProfileDecisionDraft {
    pub req: ThaiProfileDecision,
    pub key: String,
}

pub fn plan_thai_profile_decision(
    current: &Option<ThaiProfileDecisionDraft>,
    profile: &ThaiProfileRow,
    form: &ThaiProfileDecisionForm,
) -> Option<ThaiProfileDecisionDraft> {
    let req = form.request(profile)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-thai-profile-decision")?;
    Some(ThaiProfileDecisionDraft { req, key })
}

fn thai_profile_detail(profile: &ThaiProfileRow, employees: &[ThaiEmployeeRow]) -> Element {
    let named = employees
        .iter()
        .find(|employee| employee.id == profile.engagement_id)
        .map(|employee| employee.legal_name.clone())
        .unwrap_or_else(|| profile.engagement_id.clone());
    let span = format!("{} – {}", profile.effective_from, profile.effective_to);
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Employee" } dd { "{named}" } }
            div { class: "ppl-field", dt { "Tax year" } dd { "{profile.tax_year}" } }
            div { class: "ppl-field", dt { "Effective" } dd { "{span}" } }
            div { class: "ppl-field", dt { "Status" } dd { "{profile.status} · record v{profile.version}" } }
            div { class: "ppl-field", dt { "Created by" } dd { "{profile.created_by}" } }
        }
    }
}

pub fn PayrollSettings(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let options_res = use_resource(move || {
        let p = first.clone();
        async move { p.get_posting_options().await }
    });
    let second = port.clone();
    let thai_res = use_resource(move || {
        let p = second.clone();
        async move { p.get_thai_configuration().await }
    });
    let mut thai_query = use_signal(String::new);
    let mut thai_status = use_signal(String::new);
    let mut thai_page = use_signal(|| 0usize);
    let mut thai_selected = use_signal(String::new);
    let mut thai_create_employee = use_signal(String::new);
    let mut thai_create_tax_year = use_signal(String::new);
    let mut thai_create_from = use_signal(String::new);
    let mut thai_create_to = use_signal(String::new);
    let mut thai_create_deductions = use_signal(String::new);
    let mut thai_create_scheduled = use_signal(String::new);
    let mut thai_create_eligible = use_signal(String::new);
    let mut thai_create_exemption = use_signal(String::new);
    let mut thai_create_opening_through = use_signal(String::new);
    let mut thai_create_opening_taxable = use_signal(String::new);
    let mut thai_create_opening_irregular = use_signal(String::new);
    let mut thai_create_opening_withheld = use_signal(String::new);
    let mut thai_create_prior = use_signal(String::new);
    let mut thai_create_evidence = use_signal(String::new);
    let mut thai_create_held = use_signal(|| None::<ThaiProfileCreateDraft>);
    let mut thai_create_note = use_signal(String::new);
    let mut thai_decide_action = use_signal(String::new);
    let mut thai_decide_reason = use_signal(String::new);
    let mut thai_decide_held = use_signal(|| None::<ThaiProfileDecisionDraft>);
    let mut thai_decide_note = use_signal(String::new);
    let third = port.clone();
    let thai_create_sent = use_resource(move || {
        let p = third.clone();
        async move {
            match thai_create_held.read().clone() {
                Some(draft) => {
                    let result = p.create_thai_profile(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let fourth = port.clone();
    let thai_decide_sent = use_resource(move || {
        let p = fourth.clone();
        async move {
            match thai_decide_held.read().clone() {
                Some(draft) => {
                    let result = p.decide_thai_profile(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got_options = options_res.read();
    let got_thai = thai_res.read();
    let thai_now = match view((*got_thai).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let thai_total = thai_now.as_ref().map(|found| found.profiles.len()).unwrap_or(0);
    let thai_query_text = thai_query.read().clone();
    let thai_status_text = thai_status.read().clone();
    let thai_filtered = thai_now
        .as_ref()
        .map(|found| {
            filter_thai_profiles(
                &found.profiles,
                &found.employees,
                &thai_query_text,
                &thai_status_text,
            )
        })
        .unwrap_or_default();
    let thai_filtered_total = thai_filtered.len();
    let thai_page_now = clamp_page(thai_filtered_total, *thai_page.read());
    let thai_page_rows = page_slice(
        &thai_profile_rows(
            &thai_filtered,
            &thai_now.as_ref().map(|found| found.employees.clone()).unwrap_or_default(),
        ),
        thai_page_now,
    );
    let thai_status_options = thai_now
        .as_ref()
        .map(|found| thai_profile_statuses_of(&found.profiles))
        .unwrap_or_default();
    let thai_filter_active = !thai_query_text.trim().is_empty() || !thai_status_text.trim().is_empty();
    let thai_selected_profile = thai_now
        .as_ref()
        .and_then(|found| selected_thai_profile(&found.profiles, &thai_selected.read()))
        .cloned();
    let thai_create_held_now = thai_create_held.read().clone();
    let thai_create_paired = (*thai_create_sent.read()).clone().flatten();
    let thai_create_result = match (&thai_create_paired, &thai_create_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let thai_create_busy = thai_create_held_now.is_some() && thai_create_result.is_none();
    let thai_create_done = match &thai_create_result {
        Some(Ok(done)) => Some(format!(
            "Thai payroll profile created · {} · record v{}",
            done.status, done.version
        )),
        _ => None,
    };
    let thai_create_error = match &thai_create_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let thai_decide_held_now = thai_decide_held.read().clone();
    let thai_decide_paired = (*thai_decide_sent.read()).clone().flatten();
    let thai_decide_result = match (&thai_decide_paired, &thai_decide_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let thai_decide_busy = thai_decide_held_now.is_some() && thai_decide_result.is_none();
    let thai_decide_done = match &thai_decide_result {
        Some(Ok(done)) => Some(format!(
            "Thai payroll profile {} · record v{}",
            done.status, done.version
        )),
        _ => None,
    };
    let thai_decide_error = match &thai_decide_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let retry_options = Callback::new(move |_: ()| {
        let mut r = options_res;
        r.restart();
    });
    let retry_thai = Callback::new(move |_: ()| {
        let mut r = thai_res;
        r.restart();
    });
    let thai_clear_filters = Callback::new(move |_: ()| {
        thai_query.set(String::new());
        thai_status.set(String::new());
        thai_page.set(0);
    });
    let thai_prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(thai_filtered_total, *thai_page.read()).saturating_sub(1);
        thai_page.set(now);
    });
    let thai_next_page = Callback::new(move |_: ()| {
        let now = clamp_page(thai_filtered_total, *thai_page.read()) + 1;
        thai_page.set(now);
    });
    let thai_open_profile = {
        let profiles_snap = thai_now.clone();
        Callback::new(move |id: String| {
            thai_selected.set(id.clone());
            if let Some(profile) = profiles_snap
                .as_ref()
                .and_then(|found| selected_thai_profile(&found.profiles, &id))
            {
                thai_decide_action.set(
                    thai_decide_actions(profile)
                        .first()
                        .copied()
                        .unwrap_or_default()
                        .to_owned(),
                );
            }
        })
    };
    let thai_submit_create = {
        let config_snap = thai_now.clone();
        let sent_res = thai_create_sent;
        Callback::new(move |_: ()| {
            if thai_create_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            thai_create_note.set(String::new());
            let Some(configuration) = config_snap.clone() else {
                return;
            };
            let form = ThaiProfileCreateForm {
                engagement_id: thai_create_employee.read().clone(),
                tax_year: thai_create_tax_year.read().clone(),
                effective_from: thai_create_from.read().clone(),
                effective_to: thai_create_to.read().clone(),
                verified_annual_deductions_minor: thai_create_deductions.read().clone(),
                scheduled_pays_in_year: thai_create_scheduled.read().clone(),
                social_security_eligible: thai_create_eligible.read().clone(),
                social_security_exemption_evidence: thai_create_exemption.read().clone(),
                opening_through_date: thai_create_opening_through.read().clone(),
                opening_taxable_minor: thai_create_opening_taxable.read().clone(),
                opening_irregular_minor: thai_create_opening_irregular.read().clone(),
                opening_withheld_minor: thai_create_opening_withheld.read().clone(),
                prior_income_complete: thai_create_prior.read().clone(),
                evidence_ref: thai_create_evidence.read().clone(),
            };
            let held_now = thai_create_held.read().clone();
            match plan_thai_profile_create(&held_now, &form, &configuration) {
                Some(draft) => {
                    thai_create_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    thai_create_note.set(
                        form.error(&configuration)
                            .unwrap_or_else(|| "Review this profile and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let thai_submit_decide = {
        let profile_snap = thai_selected_profile.clone();
        let sent_res = thai_decide_sent;
        Callback::new(move |_: ()| {
            if thai_decide_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            thai_decide_note.set(String::new());
            let Some(profile) = profile_snap.clone() else {
                return;
            };
            let form = ThaiProfileDecisionForm {
                action: thai_decide_action.read().clone(),
                reason: thai_decide_reason.read().clone(),
            };
            let held_now = thai_decide_held.read().clone();
            match plan_thai_profile_decision(&held_now, &profile, &form) {
                Some(draft) => {
                    thai_decide_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    thai_decide_note.set(
                        form.error(&profile)
                            .unwrap_or_else(|| "Review this decision and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let thai_create_employee_text = thai_create_employee.read().clone();
    let thai_create_tax_year_text = thai_create_tax_year.read().clone();
    let thai_create_from_text = thai_create_from.read().clone();
    let thai_create_to_text = thai_create_to.read().clone();
    let thai_create_deductions_text = thai_create_deductions.read().clone();
    let thai_create_scheduled_text = thai_create_scheduled.read().clone();
    let thai_create_eligible_text = thai_create_eligible.read().clone();
    let thai_create_exemption_text = thai_create_exemption.read().clone();
    let thai_create_opening_through_text = thai_create_opening_through.read().clone();
    let thai_create_opening_taxable_text = thai_create_opening_taxable.read().clone();
    let thai_create_opening_irregular_text = thai_create_opening_irregular.read().clone();
    let thai_create_opening_withheld_text = thai_create_opening_withheld.read().clone();
    let thai_create_prior_text = thai_create_prior.read().clone();
    let thai_create_evidence_text = thai_create_evidence.read().clone();
    let thai_create_note_text = thai_create_note.read().clone();
    let thai_decide_action_text = thai_decide_action.read().clone();
    let thai_decide_reason_text = thai_decide_reason.read().clone();
    let thai_decide_note_text = thai_decide_note.read().clone();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Payroll settings", &holding_slug)}
            section { class: "ppl-card", aria_label: "Posting options",
                h2 { class: "ppl-h2", "Posting options" }
                p { class: "ppl-muted", "Finance posting setup visible at Company scope." }
                match view((*got_options).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_options),
                    View::Ready(found) => rsx! {
                        {
                            let sections: Vec<(&str, &Vec<NamedRow>)> = vec![
                                ("Charts", &found.charts),
                                ("Periods", &found.periods),
                                ("Accounts", &found.accounts),
                                ("Mappings", &found.mappings),
                                ("Pay groups", &found.groups),
                            ];
                            rsx! {
                                for (label, rows) in sections {
                                    h3 { class: "ppl-h2", "{label} · {rows.len()}" }
                                    if rows.is_empty() {
                                        p { class: "ppl-muted", "None configured." }
                                    }
                                    div { class: "ppl-rows",
                                        for row in named_rows(rows) {
                                            div { key: "{row.id}", class: "ppl-row",
                                                span {
                                                    span { class: "ppl-row-title", "{row.title}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
            }
            section { class: "ppl-card", aria_label: "Thai payroll configuration",
                h2 { class: "ppl-h2", "Thai payroll configuration" }
                p { class: "ppl-muted", "Verified Thai statutory evidence for one tax year per employee. A draft is approved by a different person with compensation approval; an approved profile is later superseded. Amounts are entered in minor units." }
                match view((*got_thai).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_thai),
                    View::Ready(found) => rsx! {
                        if thai_total > 0 {
                            div { class: "ppl-filters", role: "search",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-search", "Search profiles" }
                                    input {
                                        id: "ppl-thai-search",
                                        class: "ppl-input",
                                        r#type: "search",
                                        placeholder: "Employee, engagement, state or period",
                                        value: "{thai_query_text}",
                                        oninput: move |event| {
                                            thai_query.set(event.value());
                                            thai_page.set(0);
                                        },
                                    }
                                }
                                if thai_status_options.len() > 1 {
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-thai-state", "State" }
                                        select {
                                            id: "ppl-thai-state",
                                            class: "ppl-input",
                                            value: "{thai_status_text}",
                                            onchange: move |event| {
                                                thai_status.set(event.value());
                                                thai_page.set(0);
                                            },
                                            option { value: "", "All states" }
                                            for state in thai_status_options.clone() {
                                                option { key: "{state}", value: "{state}", "{state}" }
                                            }
                                        }
                                    }
                                }
                                if thai_filter_active {
                                    button {
                                        class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                        onclick: move |_| thai_clear_filters.call(()),
                                        "Clear search"
                                    }
                                }
                            }
                            p { class: "ppl-muted ppl-count", aria_live: "polite", "{thai_filtered_total} of {thai_total} profiles" }
                        }
                        if thai_total == 0 {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No Thai profiles yet" }
                                p { class: "ppl-muted", "Create statutory evidence for a listed THB employee below." }
                            }
                        }
                        if thai_total > 0 && thai_page_rows.is_empty() {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No profiles match" }
                                p { class: "ppl-muted", "Try a different search or clear the filters." }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    onclick: move |_| thai_clear_filters.call(()),
                                    "Clear search"
                                }
                            }
                        }
                        div { class: "ppl-rows",
                            for row in thai_page_rows.clone() {
                                div { key: "{row.id}", class: "ppl-row",
                                    span {
                                        span { class: "ppl-row-title", "{row.title}" }
                                        span { class: "ppl-row-sub", "{row.sub}" }
                                    }
                                    span { class: "ppl-row-amount", "{row.amount}" }
                                    button {
                                        class: "ppl-btn ppl-btn-ghost",
                                        onclick: {
                                            let row_id = row.id.clone();
                                            move |_| thai_open_profile.call(row_id.clone())
                                        },
                                        "Open"
                                    }
                                }
                            }
                        }
                        {pager(thai_filtered_total, thai_page_now, thai_prev_page, thai_next_page)}
                        if let Some(profile) = &thai_selected_profile {
                            {thai_profile_detail(profile, &found.employees)}
                            if !thai_decide_actions(profile).is_empty() {
                                h3 { class: "ppl-h2", "Decide this profile" }
                                div { class: "ppl-filters",
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-thai-action", "Decision" }
                                        select {
                                            id: "ppl-thai-action",
                                            class: "ppl-input",
                                            value: "{thai_decide_action_text}",
                                            onchange: move |event| thai_decide_action.set(event.value()),
                                            option { value: "", "Choose decision" }
                                            for action in thai_decide_actions(profile) {
                                                option { key: "{action}", value: "{action}", "{action}" }
                                            }
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-thai-reason", "Reason" }
                                        input {
                                            id: "ppl-thai-reason",
                                            class: "ppl-input",
                                            r#type: "text",
                                            placeholder: "Why this decision is sound",
                                            value: "{thai_decide_reason_text}",
                                            oninput: move |event| thai_decide_reason.set(event.value()),
                                        }
                                    }
                                }
                                if !thai_decide_note_text.is_empty() {
                                    p { class: "ppl-error", role: "alert", "{thai_decide_note_text}" }
                                }
                                if let Some(text) = thai_decide_done.clone() {
                                    p { class: "ppl-muted", role: "status", "{text}" }
                                }
                                if let Some(text) = thai_decide_error {
                                    p { class: "ppl-error", role: "alert", "{text}" }
                                }
                                div { class: "ppl-form-actions",
                                    button {
                                        class: "ppl-btn",
                                        disabled: thai_decide_busy,
                                        onclick: move |_| thai_submit_decide.call(()),
                                        if thai_decide_busy { "Deciding…" } else { "Decide profile" }
                                    }
                                    if thai_decide_done.is_some() {
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            onclick: move |_| retry_thai.call(()),
                                            "Reload profiles"
                                        }
                                    }
                                }
                            }
                        }
                        if can_create_thai_profile(found) {
                            h3 { class: "ppl-h2", "Create a Thai profile" }
                            div { class: "ppl-filters",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-employee", "Employee" }
                                    select {
                                        id: "ppl-thai-employee",
                                        class: "ppl-input",
                                        value: "{thai_create_employee_text}",
                                        onchange: move |event| thai_create_employee.set(event.value()),
                                        option { value: "", "Choose employee" }
                                        for employee in found.employees.clone() {
                                            option { key: "{employee.id}", value: "{employee.id}", "{employee.legal_name}" }
                                        }
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-year", "Tax year" }
                                    input {
                                        id: "ppl-thai-year",
                                        class: "ppl-input",
                                        r#type: "text",
                                        placeholder: "2026",
                                        value: "{thai_create_tax_year_text}",
                                        oninput: move |event| thai_create_tax_year.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-from", "Effective from" }
                                    input {
                                        id: "ppl-thai-from",
                                        class: "ppl-input",
                                        r#type: "text",
                                        placeholder: "2026-01-01",
                                        value: "{thai_create_from_text}",
                                        oninput: move |event| thai_create_from.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-to", "Effective to" }
                                    input {
                                        id: "ppl-thai-to",
                                        class: "ppl-input",
                                        r#type: "text",
                                        placeholder: "2026-12-31",
                                        value: "{thai_create_to_text}",
                                        oninput: move |event| thai_create_to.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-deductions", "Verified annual deductions (minor)" }
                                    input {
                                        id: "ppl-thai-deductions",
                                        class: "ppl-input",
                                        r#type: "text",
                                        placeholder: "6000000",
                                        value: "{thai_create_deductions_text}",
                                        oninput: move |event| thai_create_deductions.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-scheduled", "Scheduled pays in year" }
                                    input {
                                        id: "ppl-thai-scheduled",
                                        class: "ppl-input",
                                        r#type: "text",
                                        placeholder: "12",
                                        value: "{thai_create_scheduled_text}",
                                        oninput: move |event| thai_create_scheduled.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-eligible", "Section 33 eligible" }
                                    select {
                                        id: "ppl-thai-eligible",
                                        class: "ppl-input",
                                        value: "{thai_create_eligible_text}",
                                        onchange: move |event| thai_create_eligible.set(event.value()),
                                        option { value: "", "Choose" }
                                        option { value: "yes", "yes" }
                                        option { value: "no", "no" }
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-exemption", "Section 33 exemption evidence" }
                                    input {
                                        id: "ppl-thai-exemption",
                                        class: "ppl-input",
                                        r#type: "text",
                                        placeholder: "Required when not eligible",
                                        value: "{thai_create_exemption_text}",
                                        oninput: move |event| thai_create_exemption.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-opening-through", "Opening YTD through" }
                                    input {
                                        id: "ppl-thai-opening-through",
                                        class: "ppl-input",
                                        r#type: "text",
                                        placeholder: "2025-12-31",
                                        value: "{thai_create_opening_through_text}",
                                        oninput: move |event| thai_create_opening_through.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-opening-taxable", "Opening taxable (minor)" }
                                    input {
                                        id: "ppl-thai-opening-taxable",
                                        class: "ppl-input",
                                        r#type: "text",
                                        placeholder: "12000000",
                                        value: "{thai_create_opening_taxable_text}",
                                        oninput: move |event| thai_create_opening_taxable.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-opening-irregular", "Opening irregular (minor)" }
                                    input {
                                        id: "ppl-thai-opening-irregular",
                                        class: "ppl-input",
                                        r#type: "text",
                                        placeholder: "0",
                                        value: "{thai_create_opening_irregular_text}",
                                        oninput: move |event| thai_create_opening_irregular.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-opening-withheld", "Opening withheld (minor)" }
                                    input {
                                        id: "ppl-thai-opening-withheld",
                                        class: "ppl-input",
                                        r#type: "text",
                                        placeholder: "500000",
                                        value: "{thai_create_opening_withheld_text}",
                                        oninput: move |event| thai_create_opening_withheld.set(event.value()),
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-prior", "Prior income complete" }
                                    select {
                                        id: "ppl-thai-prior",
                                        class: "ppl-input",
                                        value: "{thai_create_prior_text}",
                                        onchange: move |event| thai_create_prior.set(event.value()),
                                        option { value: "", "Choose" }
                                        option { value: "yes", "yes" }
                                        option { value: "no", "no" }
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-thai-evidence", "Evidence reference" }
                                    input {
                                        id: "ppl-thai-evidence",
                                        class: "ppl-input",
                                        r#type: "text",
                                        placeholder: "rd-filing-ref-2026",
                                        value: "{thai_create_evidence_text}",
                                        oninput: move |event| thai_create_evidence.set(event.value()),
                                    }
                                }
                            }
                            if !thai_create_note_text.is_empty() {
                                p { class: "ppl-error", role: "alert", "{thai_create_note_text}" }
                            }
                            if let Some(text) = thai_create_done.clone() {
                                p { class: "ppl-muted", role: "status", "{text}" }
                            }
                            if let Some(text) = thai_create_error {
                                p { class: "ppl-error", role: "alert", "{text}" }
                            }
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn",
                                    disabled: thai_create_busy,
                                    onclick: move |_| thai_submit_create.call(()),
                                    if thai_create_busy { "Creating…" } else { "Create profile" }
                                }
                                if thai_create_done.is_some() {
                                    button {
                                        class: "ppl-btn ppl-btn-ghost",
                                        onclick: move |_| retry_thai.call(()),
                                        "Reload profiles"
                                    }
                                }
                            }
                        } else {
                            p { class: "ppl-muted", "No THB employees are listed for statutory evidence." }
                        }
                    },
                }
            }
        }
    }
}

pub fn posting_can_create(view: &PostingView, kind: &str) -> bool {
    if !view.available || view.selection.is_none() || view.context_key.is_none() {
        return false;
    }
    match kind.trim() {
        "chart" => view.can_create_chart,
        "account" => view.can_create_account,
        "period" => view.can_create_period,
        "rate" => view.can_confirm_rate,
        _ => false,
    }
}

fn posting_context(view: &PostingView, kind: &str) -> Option<(String, String)> {
    if !posting_can_create(view, kind) {
        return None;
    }
    Some((
        view.selection.as_ref()?.id.clone(),
        view.context_key.clone()?,
    ))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PostingChartForm {
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: String,
}

impl PostingChartForm {
    pub fn error(&self, view: &PostingView) -> Option<String> {
        if posting_context(view, "chart").is_none() {
            return Some("Choose a pay group with chart creation available.".to_owned());
        }
        if !(1..=160).contains(&self.name.trim().chars().count()) {
            return Some("Enter a chart name between 1 and 160 characters.".to_owned());
        }
        let currency = self.base_currency.trim();
        if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return Some("Choose the three-letter chart base currency.".to_owned());
        }
        if self.accounting_basis.trim().chars().count() > 40 {
            return Some("Keep the accounting basis within 40 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self, view: &PostingView) -> bool {
        self.error(view).is_none()
    }

    pub fn request(&self, view: &PostingView) -> Option<PostingChartCreate> {
        if !self.ok(view) {
            return None;
        }
        let (pay_group_id, context_key) = posting_context(view, "chart")?;
        Some(PostingChartCreate {
            pay_group_id,
            context_key,
            name: self.name.trim().to_owned(),
            base_currency: self.base_currency.trim().to_uppercase(),
            accounting_basis: self.accounting_basis.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingChartDraft {
    pub req: PostingChartCreate,
    pub key: String,
}

pub fn plan_posting_chart(
    current: &Option<PostingChartDraft>,
    view: &PostingView,
    form: &PostingChartForm,
) -> Option<PostingChartDraft> {
    let req = form.request(view)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-posting-chart")?;
    Some(PostingChartDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PostingAccountForm {
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub parent_id: String,
    pub currency: String,
    pub is_control: bool,
    pub control_kind: String,
}

impl PostingAccountForm {
    pub fn error(&self, view: &PostingView) -> Option<String> {
        if posting_context(view, "account").is_none() {
            return Some("Choose a pay group with account creation available.".to_owned());
        }
        if !view.charts.iter().any(|chart| chart.id == self.chart_id.trim()) {
            return Some("Choose a current chart for this account.".to_owned());
        }
        if !(1..=40).contains(&self.code.trim().chars().count())
            || !(1..=160).contains(&self.name.trim().chars().count())
        {
            return Some("Enter an account code and name within the shown limits.".to_owned());
        }
        if !crate::port::POSTING_ACCOUNT_CATEGORIES.contains(&self.category.trim()) {
            return Some("Choose asset, liability or expense for this account.".to_owned());
        }
        if self.parent_id.trim().chars().count() > 128 {
            return Some("Choose a shorter parent account reference.".to_owned());
        }
        let currency = self.currency.trim();
        if !currency.is_empty()
            && (currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()))
        {
            return Some("Choose the three-letter account currency.".to_owned());
        }
        let kind = self.control_kind.trim();
        if !matches!(kind, "none" | "bank") {
            return Some("Choose the account control kind.".to_owned());
        }
        if kind == "bank" && self.category.trim() != "asset" {
            return Some("A bank account must be an asset account.".to_owned());
        }
        if kind == "none" && self.is_control {
            return Some("Use an ordinary non-control account or choose a control kind.".to_owned());
        }
        None
    }

    pub fn ok(&self, view: &PostingView) -> bool {
        self.error(view).is_none()
    }

    pub fn request(&self, view: &PostingView) -> Option<PostingAccountCreate> {
        if !self.ok(view) {
            return None;
        }
        let (pay_group_id, context_key) = posting_context(view, "account")?;
        let parent = self.parent_id.trim();
        let currency = self.currency.trim();
        Some(PostingAccountCreate {
            pay_group_id,
            context_key,
            chart_id: self.chart_id.trim().to_owned(),
            code: self.code.trim().to_owned(),
            name: self.name.trim().to_owned(),
            category: self.category.trim().to_owned(),
            parent_id: if parent.is_empty() { None } else { Some(parent.to_owned()) },
            currency: if currency.is_empty() {
                None
            } else {
                Some(currency.to_uppercase())
            },
            is_control: self.is_control,
            control_kind: self.control_kind.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingAccountDraft {
    pub req: PostingAccountCreate,
    pub key: String,
}

pub fn plan_posting_account(
    current: &Option<PostingAccountDraft>,
    view: &PostingView,
    form: &PostingAccountForm,
) -> Option<PostingAccountDraft> {
    let req = form.request(view)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-posting-account")?;
    Some(PostingAccountDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PostingPeriodForm {
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

impl PostingPeriodForm {
    pub fn error(&self, view: &PostingView) -> Option<String> {
        if posting_context(view, "period").is_none() {
            return Some("Choose a pay group with period creation available.".to_owned());
        }
        if !(1..=100).contains(&self.name.trim().chars().count()) {
            return Some("Enter a period name between 1 and 100 characters.".to_owned());
        }
        if !valid_date(self.start_date.trim()) || !valid_date(self.end_date.trim()) {
            return Some("Choose the period start and end dates.".to_owned());
        }
        if self.end_date.trim() < self.start_date.trim() {
            return Some("The period end must be on or after its start.".to_owned());
        }
        None
    }

    pub fn ok(&self, view: &PostingView) -> bool {
        self.error(view).is_none()
    }

    pub fn request(&self, view: &PostingView) -> Option<PostingPeriodCreate> {
        if !self.ok(view) {
            return None;
        }
        let (pay_group_id, context_key) = posting_context(view, "period")?;
        Some(PostingPeriodCreate {
            pay_group_id,
            context_key,
            name: self.name.trim().to_owned(),
            start_date: self.start_date.trim().to_owned(),
            end_date: self.end_date.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingPeriodDraft {
    pub req: PostingPeriodCreate,
    pub key: String,
}

pub fn plan_posting_period(
    current: &Option<PostingPeriodDraft>,
    view: &PostingView,
    form: &PostingPeriodForm,
) -> Option<PostingPeriodDraft> {
    let req = form.request(view)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-posting-period")?;
    Some(PostingPeriodDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PostingRateForm {
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub note: String,
}

impl PostingRateForm {
    pub fn error(&self, view: &PostingView) -> Option<String> {
        if posting_context(view, "rate").is_none() {
            return Some("Choose a pay group with rate confirmation available.".to_owned());
        }
        let currency = self.currency.trim();
        if currency.len() != 3
            || !currency.bytes().all(|byte| byte.is_ascii_uppercase())
            || currency == "USD"
        {
            return Some("Choose a non-USD three-letter rate currency.".to_owned());
        }
        if !valid_date(self.effective_date.trim()) {
            return Some("Choose the rate effective date.".to_owned());
        }
        let rate = self.currency_per_usd.trim();
        let (whole, fraction) = match rate.split_once('.') {
            Some((whole, fraction)) => (whole, Some(fraction)),
            None => (rate, None),
        };
        let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        let rate_ok = (1..=20).contains(&whole.len())
            && digits(whole)
            && match fraction {
                None => true,
                Some(fraction) => (1..=18).contains(&fraction.len()) && digits(fraction),
            };
        if !rate_ok {
            return Some("Enter the currency-per-USD rate as a plain decimal.".to_owned());
        }
        if self.note.trim().chars().count() > 500 {
            return Some("Keep the rate note within 500 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self, view: &PostingView) -> bool {
        self.error(view).is_none()
    }

    pub fn request(&self, view: &PostingView) -> Option<PostingRateCreate> {
        if !self.ok(view) {
            return None;
        }
        let (pay_group_id, context_key) = posting_context(view, "rate")?;
        Some(PostingRateCreate {
            pay_group_id,
            context_key,
            currency: self.currency.trim().to_owned(),
            effective_date: self.effective_date.trim().to_owned(),
            currency_per_usd: self.currency_per_usd.trim().to_owned(),
            note: self.note.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingRateDraft {
    pub req: PostingRateCreate,
    pub key: String,
}

pub fn plan_posting_rate(
    current: &Option<PostingRateDraft>,
    view: &PostingView,
    form: &PostingRateForm,
) -> Option<PostingRateDraft> {
    let req = form.request(view)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-posting-rate")?;
    Some(PostingRateDraft { req, key })
}

#[allow(non_snake_case)]
pub fn PayrollPosting(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let mut group_pick = use_signal(String::new);
    let first = port.clone();
    let view_res = use_resource(move || {
        let p = first.clone();
        async move {
            let group = group_pick.read().clone();
            if group.trim().is_empty() {
                p.get_posting_prerequisites(None).await
            } else {
                p.get_posting_prerequisites(Some(&group)).await
            }
        }
    });
    let mut kind_pick = use_signal(|| "chart".to_owned());
    let mut c_name = use_signal(String::new);
    let mut c_currency = use_signal(String::new);
    let mut c_basis = use_signal(String::new);
    let mut c_held = use_signal(|| None::<PostingChartDraft>);
    let mut a_chart = use_signal(String::new);
    let mut a_code = use_signal(String::new);
    let mut a_name = use_signal(String::new);
    let mut a_category = use_signal(|| "asset".to_owned());
    let mut a_parent = use_signal(String::new);
    let mut a_currency = use_signal(String::new);
    let mut a_control = use_signal(|| false);
    let mut a_kind = use_signal(|| "none".to_owned());
    let mut a_held = use_signal(|| None::<PostingAccountDraft>);
    let mut p_name = use_signal(String::new);
    let mut p_start = use_signal(String::new);
    let mut p_end = use_signal(String::new);
    let mut p_held = use_signal(|| None::<PostingPeriodDraft>);
    let mut r_currency = use_signal(String::new);
    let mut r_date = use_signal(String::new);
    let mut r_rate = use_signal(String::new);
    let mut r_note = use_signal(String::new);
    let mut r_held = use_signal(|| None::<PostingRateDraft>);
    let mut note = use_signal(String::new);
    let second = port.clone();
    let c_sent = use_resource(move || {
        let p = second.clone();
        async move {
            match c_held.read().clone() {
                Some(draft) => {
                    let result = p.create_posting_chart(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let third = port.clone();
    let a_sent = use_resource(move || {
        let p = third.clone();
        async move {
            match a_held.read().clone() {
                Some(draft) => {
                    let result = p.create_posting_account(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let fourth = port.clone();
    let p_sent = use_resource(move || {
        let p = fourth.clone();
        async move {
            match p_held.read().clone() {
                Some(draft) => {
                    let result = p.create_posting_period(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let fifth = port.clone();
    let r_sent = use_resource(move || {
        let p = fifth.clone();
        async move {
            match r_held.read().clone() {
                Some(draft) => {
                    let result = p.create_posting_rate(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = view_res.read();
    let view_now = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let retry_view = Callback::new(move |_: ()| {
        let mut r = view_res;
        r.restart();
    });
    let c_result = match (&(*c_sent.read()).clone().flatten(), &c_held.read().clone()) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let a_result = match (&(*a_sent.read()).clone().flatten(), &a_held.read().clone()) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let p_result = match (&(*p_sent.read()).clone().flatten(), &p_held.read().clone()) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let r_result = match (&(*r_sent.read()).clone().flatten(), &r_held.read().clone()) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let kind_now = kind_pick.read().clone();
    let busy_any = (c_held.read().is_some() && c_result.is_none())
        || (a_held.read().is_some() && a_result.is_none())
        || (p_held.read().is_some() && p_result.is_none())
        || (r_held.read().is_some() && r_result.is_none());
    let submit = {
        let view_snap = view_now.clone();
        let c_res = c_sent;
        let a_res = a_sent;
        let p_res = p_sent;
        let r_res = r_sent;
        Callback::new(move |_: ()| {
            note.set(String::new());
            let Some(found) = view_snap.clone() else {
                return;
            };
            match kind_pick.read().trim() {
                "chart" => {
                    if c_held.read().is_some() && (*c_res.read()).is_none() {
                        return;
                    }
                    let form = PostingChartForm {
                        name: c_name.read().clone(),
                        base_currency: c_currency.read().clone(),
                        accounting_basis: c_basis.read().clone(),
                    };
                    let held_now = c_held.read().clone();
                    match plan_posting_chart(&held_now, &found, &form) {
                        Some(draft) => {
                            c_held.set(Some(draft));
                            let mut r = c_res;
                            r.restart();
                        }
                        None => {
                            note.set(
                                form.error(&found)
                                    .unwrap_or_else(|| "Review this chart and try again.".to_owned()),
                            );
                        }
                    }
                }
                "account" => {
                    if a_held.read().is_some() && (*a_res.read()).is_none() {
                        return;
                    }
                    let form = PostingAccountForm {
                        chart_id: a_chart.read().clone(),
                        code: a_code.read().clone(),
                        name: a_name.read().clone(),
                        category: a_category.read().clone(),
                        parent_id: a_parent.read().clone(),
                        currency: a_currency.read().clone(),
                        is_control: *a_control.read(),
                        control_kind: a_kind.read().clone(),
                    };
                    let held_now = a_held.read().clone();
                    match plan_posting_account(&held_now, &found, &form) {
                        Some(draft) => {
                            a_held.set(Some(draft));
                            let mut r = a_res;
                            r.restart();
                        }
                        None => {
                            note.set(
                                form.error(&found)
                                    .unwrap_or_else(|| "Review this account and try again.".to_owned()),
                            );
                        }
                    }
                }
                "period" => {
                    if p_held.read().is_some() && (*p_res.read()).is_none() {
                        return;
                    }
                    let form = PostingPeriodForm {
                        name: p_name.read().clone(),
                        start_date: p_start.read().clone(),
                        end_date: p_end.read().clone(),
                    };
                    let held_now = p_held.read().clone();
                    match plan_posting_period(&held_now, &found, &form) {
                        Some(draft) => {
                            p_held.set(Some(draft));
                            let mut r = p_res;
                            r.restart();
                        }
                        None => {
                            note.set(
                                form.error(&found)
                                    .unwrap_or_else(|| "Review this period and try again.".to_owned()),
                            );
                        }
                    }
                }
                "rate" => {
                    if r_held.read().is_some() && (*r_res.read()).is_none() {
                        return;
                    }
                    let form = PostingRateForm {
                        currency: r_currency.read().clone(),
                        effective_date: r_date.read().clone(),
                        currency_per_usd: r_rate.read().clone(),
                        note: r_note.read().clone(),
                    };
                    let held_now = r_held.read().clone();
                    match plan_posting_rate(&held_now, &found, &form) {
                        Some(draft) => {
                            r_held.set(Some(draft));
                            let mut r = r_res;
                            r.restart();
                        }
                        None => {
                            note.set(
                                form.error(&found)
                                    .unwrap_or_else(|| "Review this rate and try again.".to_owned()),
                            );
                        }
                    }
                }
                _ => {
                    note.set("Choose what to create.".to_owned());
                }
            }
        })
    };
    let reload_group = Callback::new(move |_: ()| {
        c_held.set(None);
        a_held.set(None);
        p_held.set(None);
        r_held.set(None);
        let mut r = view_res;
        r.restart();
    });
    let group_text = group_pick.read().clone();
    let c_name_text = c_name.read().clone();
    let c_currency_text = c_currency.read().clone();
    let c_basis_text = c_basis.read().clone();
    let a_chart_text = a_chart.read().clone();
    let a_code_text = a_code.read().clone();
    let a_name_text = a_name.read().clone();
    let a_category_text = a_category.read().clone();
    let a_parent_text = a_parent.read().clone();
    let a_currency_text = a_currency.read().clone();
    let a_control_now = *a_control.read();
    let a_kind_text = a_kind.read().clone();
    let p_name_text = p_name.read().clone();
    let p_start_text = p_start.read().clone();
    let p_end_text = p_end.read().clone();
    let r_currency_text = r_currency.read().clone();
    let r_date_text = r_date.read().clone();
    let r_rate_text = r_rate.read().clone();
    let r_note_text = r_note.read().clone();
    let note_text = note.read().clone();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Payroll posting", &holding_slug)}
            section { class: "ppl-card", aria_label: "Posting prerequisites",
                h2 { class: "ppl-h2", "Posting prerequisites" }
                p { class: "ppl-muted", "Charts, accounts, periods and exchange rates needed before Finance posts payroll. Create only what your Finance role allows." }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_view),
                    View::Ready(found) => rsx! {
                        if !found.available {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "Posting setup unavailable" }
                                p { class: "ppl-muted", "{found.unavailable_reason.clone().unwrap_or_default()}" }
                            }
                        }
                        div { class: "ppl-filters",
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-posting-group", "Pay group" }
                                select {
                                    id: "ppl-posting-group",
                                    class: "ppl-input",
                                    value: "{group_text}",
                                    onchange: move |event| {
                                        group_pick.set(event.value());
                                        reload_group.call(());
                                    },
                                    option { value: "", "Choose pay group" }
                                    for group in found.groups.clone() {
                                        option { key: "{group.id}", value: "{group.id}", "{group.name} · {group.currency}" }
                                    }
                                }
                            }
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-posting-kind", "Create" }
                                select {
                                    id: "ppl-posting-kind",
                                    class: "ppl-input",
                                    value: "{kind_now}",
                                    onchange: move |event| kind_pick.set(event.value()),
                                    for kind in crate::port::POSTING_KINDS {
                                        option { key: "{kind}", value: "{kind}", "{kind}" }
                                    }
                                }
                            }
                        }
                        {
                            let sections: Vec<(&str, usize)> = vec![
                                ("Charts", found.charts.len()),
                                ("Accounts", found.accounts.len()),
                                ("Periods", found.periods.len()),
                                ("Rates", found.rates.len()),
                            ];
                            rsx! {
                                div { class: "ppl-tiles",
                                    for (label, count) in sections {
                                        div { key: "{label}", class: "ppl-tile",
                                            span { class: "ppl-tile-label", "{label}" }
                                            span { class: "ppl-tile-value", "{count}" }
                                        }
                                    }
                                }
                            }
                        }
                        if kind_now == "chart" {
                            div { class: "ppl-filters",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-chart-name", "Chart name" }
                                    input { id: "ppl-posting-chart-name", class: "ppl-input", r#type: "text", value: "{c_name_text}", oninput: move |event| c_name.set(event.value()) }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-chart-currency", "Base currency" }
                                    input { id: "ppl-posting-chart-currency", class: "ppl-input", r#type: "text", value: "{c_currency_text}", oninput: move |event| c_currency.set(event.value()) }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-chart-basis", "Accounting basis" }
                                    input { id: "ppl-posting-chart-basis", class: "ppl-input", r#type: "text", value: "{c_basis_text}", oninput: move |event| c_basis.set(event.value()) }
                                }
                            }
                        }
                        if kind_now == "account" {
                            div { class: "ppl-filters",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-account-chart", "Chart" }
                                    select {
                                        id: "ppl-posting-account-chart",
                                        class: "ppl-input",
                                        value: "{a_chart_text}",
                                        onchange: move |event| a_chart.set(event.value()),
                                        option { value: "", "Choose chart" }
                                        for chart in found.charts.clone() {
                                            option { key: "{chart.id}", value: "{chart.id}", "{chart.name}" }
                                        }
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-account-code", "Code" }
                                    input { id: "ppl-posting-account-code", class: "ppl-input", r#type: "text", value: "{a_code_text}", oninput: move |event| a_code.set(event.value()) }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-account-name", "Name" }
                                    input { id: "ppl-posting-account-name", class: "ppl-input", r#type: "text", value: "{a_name_text}", oninput: move |event| a_name.set(event.value()) }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-account-category", "Category" }
                                    select {
                                        id: "ppl-posting-account-category",
                                        class: "ppl-input",
                                        value: "{a_category_text}",
                                        onchange: move |event| a_category.set(event.value()),
                                        for category in crate::port::POSTING_ACCOUNT_CATEGORIES {
                                            option { key: "{category}", value: "{category}", "{category}" }
                                        }
                                    }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-account-parent", "Parent account" }
                                    input { id: "ppl-posting-account-parent", class: "ppl-input", r#type: "text", value: "{a_parent_text}", oninput: move |event| a_parent.set(event.value()) }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-account-currency", "Currency" }
                                    input { id: "ppl-posting-account-currency", class: "ppl-input", r#type: "text", value: "{a_currency_text}", oninput: move |event| a_currency.set(event.value()) }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-account-control", "Control account" }
                                    input { id: "ppl-posting-account-control", class: "ppl-input", r#type: "checkbox", checked: a_control_now, onchange: move |event| a_control.set(event.checked()) }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-account-kind", "Control kind" }
                                    select {
                                        id: "ppl-posting-account-kind",
                                        class: "ppl-input",
                                        value: "{a_kind_text}",
                                        onchange: move |event| a_kind.set(event.value()),
                                        option { value: "none", "none" }
                                        option { value: "bank", "bank" }
                                    }
                                }
                            }
                        }
                        if kind_now == "period" {
                            div { class: "ppl-filters",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-period-name", "Period name" }
                                    input { id: "ppl-posting-period-name", class: "ppl-input", r#type: "text", value: "{p_name_text}", oninput: move |event| p_name.set(event.value()) }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-period-start", "Start" }
                                    input { id: "ppl-posting-period-start", class: "ppl-input", r#type: "date", value: "{p_start_text}", onchange: move |event| p_start.set(event.value()) }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-period-end", "End" }
                                    input { id: "ppl-posting-period-end", class: "ppl-input", r#type: "date", value: "{p_end_text}", onchange: move |event| p_end.set(event.value()) }
                                }
                            }
                        }
                        if kind_now == "rate" {
                            div { class: "ppl-filters",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-rate-currency", "Currency" }
                                    input { id: "ppl-posting-rate-currency", class: "ppl-input", r#type: "text", value: "{r_currency_text}", oninput: move |event| r_currency.set(event.value()) }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-rate-date", "Effective date" }
                                    input { id: "ppl-posting-rate-date", class: "ppl-input", r#type: "date", value: "{r_date_text}", onchange: move |event| r_date.set(event.value()) }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-rate-value", "Currency per USD" }
                                    input { id: "ppl-posting-rate-value", class: "ppl-input", r#type: "text", inputmode: "decimal", value: "{r_rate_text}", oninput: move |event| r_rate.set(event.value()) }
                                }
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-posting-rate-note", "Note" }
                                    input { id: "ppl-posting-rate-note", class: "ppl-input", r#type: "text", value: "{r_note_text}", oninput: move |event| r_note.set(event.value()) }
                                }
                            }
                        }
                        if !note_text.is_empty() {
                            p { class: "ppl-error", role: "alert", "{note_text}" }
                        }
                        if let Some(Ok(done)) = &c_result {
                            p { class: "ppl-muted", role: "status", "Chart created · {done.name} · {done.base_currency}" }
                        }
                        if let Some(Ok(done)) = &a_result {
                            p { class: "ppl-muted", role: "status", "Account created · {done.code} · {done.name}" }
                        }
                        if let Some(Ok(done)) = &p_result {
                            p { class: "ppl-muted", role: "status", "Period created · {done.name} · {done.state}" }
                        }
                        if let Some(Ok(done)) = &r_result {
                            p { class: "ppl-muted", role: "status", "Rate confirmed · {done.currency} {done.currency_per_usd}" }
                        }
                        if let Some(Err(error)) = &c_result {
                            p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                        }
                        if let Some(Err(error)) = &a_result {
                            p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                        }
                        if let Some(Err(error)) = &p_result {
                            p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                        }
                        if let Some(Err(error)) = &r_result {
                            p { class: "ppl-error", role: "alert", "{error_line(error)}" }
                        }
                        div { class: "ppl-form-actions",
                            button {
                                class: "ppl-btn",
                                disabled: busy_any || !posting_can_create(found, &kind_now),
                                onclick: move |_| submit.call(()),
                                if busy_any { "Creating…" } else { "Create {kind_now}" }
                            }
                        }
                    },
                }
            }
        }
    }
}

pub fn explorer_default_tab(kind: &str) -> &'static str {
    if kind.trim() == "person" {
        "Profile"
    } else {
        "Overview"
    }
}

pub fn explorer_rows(data: &LifecycleData, kind: &str) -> Vec<Row> {
    match kind.trim() {
        "person" => data
            .roster
            .iter()
            .filter_map(|person| {
                person.engagement_id.as_ref().map(|engagement| Row {
                    id: engagement.clone(),
                    title: person.name.clone(),
                    sub: join_bits(&[&person.status]),
                    amount: String::new(),
                })
            })
            .collect(),
        "position" => data
            .positions
            .iter()
            .map(|position| Row {
                id: position.id.clone(),
                title: position.title.clone(),
                sub: position.level_id.clone().unwrap_or_default(),
                amount: String::new(),
            })
            .collect(),
        "level" => {
            let mut rows = Vec::new();
            for position in &data.positions {
                if let Some(level) = &position.level_id {
                    if !rows.iter().any(|row: &Row| row.id == *level) {
                        rows.push(Row {
                            id: level.clone(),
                            title: level.clone(),
                            sub: position.title.clone(),
                            amount: String::new(),
                        });
                    }
                }
            }
            rows
        }
        "unassigned" => data
            .roster
            .iter()
            .filter(|person| person.position_id.is_none())
            .map(|person| Row {
                id: person.person_id.clone(),
                title: person.name.clone(),
                sub: person.status.clone(),
                amount: String::new(),
            })
            .collect(),
        kind => data
            .nodes
            .iter()
            .filter(|node| node.kind == kind)
            .map(|node| Row {
                id: node.id.clone(),
                title: node.name.clone(),
                sub: node.kind.clone(),
                amount: String::new(),
            })
            .collect(),
    }
}

pub fn explorer_available_kinds(data: &LifecycleData) -> Vec<&'static str> {
    EXPLORER_KINDS
        .into_iter()
        .filter(|kind| !explorer_rows(data, kind).is_empty())
        .collect()
}

pub fn can_open_explorer_tab(detail: &ExplorerDetail, tab: &str) -> bool {
    detail.tabs.iter().any(|found| found == tab.trim())
}

#[allow(non_snake_case)]
pub fn ExplorerList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move { p.get_lifecycle().await }
    });
    let mut kind_pick = use_signal(|| "person".to_owned());
    let mut item_pick = use_signal(String::new);
    let mut tab_pick = use_signal(|| "Profile".to_owned());
    let second = port.clone();
    let detail_res = use_resource(move || {
        let p = second.clone();
        async move {
            let kind = kind_pick.read().clone();
            let item = item_pick.read().clone();
            let tab = tab_pick.read().clone();
            if item.trim().is_empty() {
                return None;
            }
            Some(p.get_explorer_detail(&kind, &item, &tab).await)
        }
    });
    let got = loaded.read();
    let data_now = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let kind_text = kind_pick.read().clone();
    let rows_now = data_now
        .as_ref()
        .map(|found| explorer_rows(found, &kind_text))
        .unwrap_or_default();
    let got_detail = detail_res.read();
    let detail_now = (*got_detail).clone().flatten();
    let retry = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail_res;
        r.restart();
    });
    let open_detail = Callback::new(move |_: ()| {
        let mut r = detail_res;
        r.restart();
    });
    let item_text = item_pick.read().clone();
    let tab_text = tab_pick.read().clone();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Directory explorer", &holding_slug)}
            section { class: "ppl-card", aria_label: "Directory explorer",
                h2 { class: "ppl-h2", "Directory explorer" }
                p { class: "ppl-muted", "Browse people, positions and organization units, then open a section for the selected item." }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(_) => rsx! {
                        if let Some(found) = &data_now {
                            if explorer_available_kinds(found).is_empty() {
                                div { class: "ppl-empty",
                                    p { class: "ppl-empty-title", "Nothing to explore" }
                                    p { class: "ppl-muted", "Directory records in your scope will appear here." }
                                }
                            } else {
                                div { class: "ppl-filters",
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-explorer-kind", "Kind" }
                                        select {
                                            id: "ppl-explorer-kind",
                                            class: "ppl-input",
                                            value: "{kind_text}",
                                            onchange: move |event| {
                                                let next = event.value();
                                                tab_pick.set(explorer_default_tab(&next).to_owned());
                                                kind_pick.set(next);
                                                item_pick.set(String::new());
                                            },
                                            for kind in crate::port::EXPLORER_KINDS {
                                                option { key: "{kind}", value: "{kind}", "{kind}" }
                                            }
                                        }
                                    }
                                }
                                if rows_now.is_empty() {
                                    div { class: "ppl-empty",
                                        p { class: "ppl-empty-title", "No {kind_text} records" }
                                        p { class: "ppl-muted", "Records of this kind in your scope will appear here." }
                                    }
                                }
                                div { class: "ppl-rows",
                                    for row in rows_now.clone() {
                                        div { key: "{row.id}", class: "ppl-row",
                                            span {
                                                span { class: "ppl-row-title", "{row.title}" }
                                                span { class: "ppl-row-sub", "{row.sub}" }
                                            }
                                            button {
                                                class: "ppl-btn ppl-btn-ghost",
                                                onclick: {
                                                    let row_id = row.id.clone();
                                                    move |_| {
                                                        item_pick.set(row_id.clone());
                                                        open_detail.call(());
                                                    }
                                                },
                                                "Open"
                                            }
                                        }
                                    }
                                }
                                if !item_text.is_empty() {
                                    if detail_now.is_none() && (*got_detail).is_none() {
                                        p { class: "ppl-muted", "Loading…" }
                                    }
                                    if let Some(Err(error)) = &detail_now {
                                        if matches!(error, PeopleError::NotFound) {
                                            {not_found("Directory item")}
                                        } else {
                                            {fail_block(error, retry_detail)}
                                        }
                                    }
                                    if let Some(Ok(detail)) = &detail_now {
                                        p { class: "ppl-muted", "Opened {detail.kind} {detail.id} · {detail.tab}" }
                                        div { class: "ppl-filters",
                                            for tab in detail.tabs.clone() {
                                                button {
                                                    key: "{tab}",
                                                    class: if tab == tab_text { "ppl-btn" } else { "ppl-btn ppl-btn-ghost" },
                                                    disabled: !can_open_explorer_tab(detail, &tab),
                                                    onclick: {
                                                        let next_tab = tab.clone();
                                                        move |_| {
                                                            tab_pick.set(next_tab.clone());
                                                            open_detail.call(());
                                                        }
                                                    },
                                                    "{tab}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

pub fn country_pack_row(pack: &CountryPack) -> Row {
    let span = match (&pack.effective_from, &pack.effective_to) {
        (Some(from), Some(to)) => format!("{from} – {to}"),
        _ => String::new(),
    };
    Row {
        id: pack.id.clone(),
        title: format!("{} · {}", pack.country_code, pack.version),
        sub: join_bits(&[&pack.status, &span, &pack.adapter_id.clone().unwrap_or_default()]),
        amount: format!("record v{}", pack.record_version),
    }
}

pub fn country_pack_rows(packs: &[CountryPack]) -> Vec<Row> {
    packs.iter().map(country_pack_row).collect()
}

pub fn country_pack_statuses_of(packs: &[CountryPack]) -> Vec<String> {
    distinct(packs.iter().map(|pack| pack.status.clone()))
}

pub fn filter_country_packs(packs: &[CountryPack], query: &str, status: &str) -> Vec<CountryPack> {
    let needle = query.trim().to_lowercase();
    let status = status.trim();
    packs
        .iter()
        .filter(|pack| status.is_empty() || pack.status.eq_ignore_ascii_case(status))
        .filter(|pack| {
            needle.is_empty()
                || [
                    pack.id.as_str(),
                    pack.country_code.as_str(),
                    pack.version.as_str(),
                    pack.status.as_str(),
                    pack.adapter_id.as_deref().unwrap_or_default(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn selected_country_pack<'a>(packs: &'a [CountryPack], id: &str) -> Option<&'a CountryPack> {
    packs.iter().find(|pack| pack.id == id)
}

pub fn country_pack_next_status(pack: &CountryPack) -> Option<&'static str> {
    match pack.status.as_str() {
        "testing" => Some("validated"),
        "validated" => Some("active"),
        "active" => Some("superseded"),
        _ => None,
    }
}

pub fn can_transition_country_pack(pack: &CountryPack, target: &str) -> bool {
    country_pack_allowed_transition(pack.status.trim(), target.trim())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CountryPackCreateForm {
    pub country_code: String,
    pub version: String,
    pub rules: String,
    pub export_formats: String,
}

impl CountryPackCreateForm {
    fn formats(&self) -> Vec<String> {
        self.export_formats
            .split(',')
            .map(|item| item.trim().to_owned())
            .filter(|item| !item.is_empty())
            .collect()
    }

    fn rules_value(&self) -> Option<serde_json::Value> {
        serde_json::from_str(self.rules.trim()).ok()
    }

    pub fn error(&self) -> Option<String> {
        let country = self.country_code.trim();
        if country.chars().count() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return Some("Use a two-letter country code.".to_owned());
        }
        if !(1..=40).contains(&self.version.trim().chars().count()) {
            return Some("Enter a pack version between 1 and 40 characters.".to_owned());
        }
        if !matches!(self.rules_value(), Some(value) if value.is_object()) {
            return Some("Pack rules must be a JSON object.".to_owned());
        }
        let formats = self.formats();
        if formats.len() > 20 || formats.iter().any(|item| item.chars().count() > 80) {
            return Some("Use at most 20 export formats of at most 80 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self) -> Option<CountryPackCreate> {
        if !self.ok() {
            return None;
        }
        Some(CountryPackCreate {
            country_code: self.country_code.trim().to_ascii_uppercase(),
            version: self.version.trim().to_owned(),
            rules: self.rules_value()?,
            export_formats: self.formats(),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CountryPackCreateDraft {
    pub req: CountryPackCreate,
    pub key: String,
}

pub fn plan_country_pack_create(
    current: &Option<CountryPackCreateDraft>,
    form: &CountryPackCreateForm,
) -> Option<CountryPackCreateDraft> {
    let req = form.request()?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-country-pack")?;
    Some(CountryPackCreateDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CountryPackTransitionForm {
    pub status: String,
    pub proof: String,
}

impl CountryPackTransitionForm {
    pub fn error(&self, pack: &CountryPack) -> Option<String> {
        if !can_transition_country_pack(pack, &self.status) {
            return Some("This pack cannot take that status now.".to_owned());
        }
        if !(1..=2000).contains(&self.proof.trim().chars().count()) {
            return Some("Enter proof between 1 and 2000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self, pack: &CountryPack) -> bool {
        self.error(pack).is_none()
    }

    pub fn request(&self, pack: &CountryPack) -> Option<CountryPackTransition> {
        if !self.ok(pack) {
            return None;
        }
        Some(CountryPackTransition {
            id: pack.id.clone(),
            expected_version: pack.record_version,
            status: self.status.trim().to_owned(),
            proof: self.proof.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountryPackTransitionDraft {
    pub req: CountryPackTransition,
    pub key: String,
}

pub fn plan_country_pack_transition(
    current: &Option<CountryPackTransitionDraft>,
    pack: &CountryPack,
    form: &CountryPackTransitionForm,
) -> Option<CountryPackTransitionDraft> {
    let req = form.request(pack)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-country-pack-transition")?;
    Some(CountryPackTransitionDraft { req, key })
}

fn country_pack_detail(pack: &CountryPack) -> Element {
    let formats = pack.export_formats.join(", ");
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Country" } dd { "{pack.country_code} · {pack.version}" } }
            div { class: "ppl-field", dt { "Status" } dd { "{pack.status} · record v{pack.record_version}" } }
            div { class: "ppl-field", dt { "Adapter" } dd { "{pack.adapter_id.clone().unwrap_or_default()}" } }
            div { class: "ppl-field", dt { "Export formats" } dd { "{formats}" } }
            div { class: "ppl-field", dt { "Updated" } dd { "{pack.updated_at}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn CountryPacksList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move { p.list_country_packs().await }
    });
    let mut query = use_signal(String::new);
    let mut status_pick = use_signal(String::new);
    let mut page_no = use_signal(|| 0usize);
    let mut selected = use_signal(String::new);
    let mut c_country = use_signal(String::new);
    let mut c_version = use_signal(String::new);
    let mut c_rules = use_signal(String::new);
    let mut c_formats = use_signal(String::new);
    let mut c_held = use_signal(|| None::<CountryPackCreateDraft>);
    let mut c_note = use_signal(String::new);
    let mut t_status = use_signal(String::new);
    let mut t_proof = use_signal(String::new);
    let mut t_held = use_signal(|| None::<CountryPackTransitionDraft>);
    let mut t_note = use_signal(String::new);
    let second = port.clone();
    let c_sent = use_resource(move || {
        let p = second.clone();
        async move {
            match c_held.read().clone() {
                Some(draft) => {
                    let result = p.create_country_pack(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let third = port.clone();
    let t_sent = use_resource(move || {
        let p = third.clone();
        async move {
            match t_held.read().clone() {
                Some(draft) => {
                    let result = p.transition_country_pack(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = loaded.read();
    let packs_now = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let total = packs_now.as_ref().map(|found| found.len()).unwrap_or(0);
    let query_text = query.read().clone();
    let status_text = status_pick.read().clone();
    let filtered = packs_now
        .as_ref()
        .map(|found| filter_country_packs(found, &query_text, &status_text))
        .unwrap_or_default();
    let filtered_total = filtered.len();
    let page_now = clamp_page(filtered_total, *page_no.read());
    let page_rows = page_slice(&country_pack_rows(&filtered), page_now);
    let status_options = packs_now
        .as_ref()
        .map(|found| country_pack_statuses_of(found))
        .unwrap_or_default();
    let filtered_active = !query_text.trim().is_empty() || !status_text.trim().is_empty();
    let selected_text = selected.read().clone();
    let selected_pack = packs_now
        .as_ref()
        .and_then(|found| selected_country_pack(found, &selected_text))
        .cloned();
    let clear_filters = Callback::new(move |_: ()| {
        query.set(String::new());
        status_pick.set(String::new());
        page_no.set(0);
    });
    let prev_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()).saturating_sub(1);
        page_no.set(now);
    });
    let next_page = Callback::new(move |_: ()| {
        let now = clamp_page(filtered_total, *page_no.read()) + 1;
        page_no.set(now);
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let c_held_now = c_held.read().clone();
    let c_paired = (*c_sent.read()).clone().flatten();
    let c_result = match (&c_paired, &c_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let c_busy = c_held_now.is_some() && c_result.is_none();
    let t_held_now = t_held.read().clone();
    let t_paired = (*t_sent.read()).clone().flatten();
    let t_result = match (&t_paired, &t_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let t_busy = t_held_now.is_some() && t_result.is_none();
    let c_done = match &c_result {
        Some(Ok(done)) => Some(format!(
            "Country pack created · {} {} · {} · record v{}",
            done.country_code, done.version, done.status, done.record_version
        )),
        _ => None,
    };
    let c_error = match &c_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let t_done = match &t_result {
        Some(Ok(done)) => Some(format!(
            "Country pack moved to {} · record v{}",
            done.status, done.record_version
        )),
        _ => None,
    };
    let t_error = match &t_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let submit_create = {
        let sent_res = c_sent;
        Callback::new(move |_: ()| {
            if c_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            c_note.set(String::new());
            let form = CountryPackCreateForm {
                country_code: c_country.read().clone(),
                version: c_version.read().clone(),
                rules: c_rules.read().clone(),
                export_formats: c_formats.read().clone(),
            };
            let held_now = c_held.read().clone();
            match plan_country_pack_create(&held_now, &form) {
                Some(draft) => {
                    c_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    c_note.set(
                        form.error()
                            .unwrap_or_else(|| "Review this pack and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_transition = {
        let pack_snap = selected_pack.clone();
        let sent_res = t_sent;
        Callback::new(move |_: ()| {
            if t_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            t_note.set(String::new());
            let Some(pack) = pack_snap.clone() else {
                return;
            };
            let form = CountryPackTransitionForm {
                status: t_status.read().clone(),
                proof: t_proof.read().clone(),
            };
            let held_now = t_held.read().clone();
            match plan_country_pack_transition(&held_now, &pack, &form) {
                Some(draft) => {
                    t_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    t_note.set(
                        form.error(&pack)
                            .unwrap_or_else(|| "Review this pack and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let c_country_text = c_country.read().clone();
    let c_version_text = c_version.read().clone();
    let c_rules_text = c_rules.read().clone();
    let c_formats_text = c_formats.read().clone();
    let c_note_text = c_note.read().clone();
    let t_status_text = t_status.read().clone();
    let t_proof_text = t_proof.read().clone();
    let t_note_text = t_note.read().clone();
    let open_pack = {
        let packs_snap = packs_now.clone();
        Callback::new(move |id: String| {
            selected.set(id.clone());
            if let Some(pack) = packs_snap
                .as_ref()
                .and_then(|found| selected_country_pack(found, &id))
            {
                t_status.set(country_pack_next_status(pack).unwrap_or_default().to_owned());
            }
        })
    };
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Country packs", &holding_slug)}
            section { class: "ppl-card", aria_label: "Country packs",
                h2 { class: "ppl-h2", "Country packs" }
                p { class: "ppl-muted", "Statutory rule packs move testing to validated to active before a payroll run can use them, then to superseded. The person who created a pack cannot decide it." }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_list),
                    View::Ready(_) => rsx! {
                        if total > 0 {
                            div { class: "ppl-filters", role: "search",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-pack-search", "Search packs" }
                                    input {
                                        id: "ppl-pack-search",
                                        class: "ppl-input",
                                        r#type: "search",
                                        placeholder: "Country, version, state or adapter",
                                        value: "{query_text}",
                                        oninput: move |event| {
                                            query.set(event.value());
                                            page_no.set(0);
                                        },
                                    }
                                }
                                if status_options.len() > 1 {
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-pack-state", "State" }
                                        select {
                                            id: "ppl-pack-state",
                                            class: "ppl-input",
                                            value: "{status_text}",
                                            onchange: move |event| {
                                                status_pick.set(event.value());
                                                page_no.set(0);
                                            },
                                            option { value: "", "All states" }
                                            for state in status_options.clone() {
                                                option { key: "{state}", value: "{state}", "{state}" }
                                            }
                                        }
                                    }
                                }
                                if filtered_active {
                                    button {
                                        class: "ppl-btn ppl-btn-ghost ppl-filter-clear",
                                        onclick: move |_| clear_filters.call(()),
                                        "Clear search"
                                    }
                                }
                            }
                            p { class: "ppl-muted ppl-count", aria_live: "polite", "{filtered_total} of {total} packs" }
                        }
                        if total == 0 {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No country packs yet" }
                                p { class: "ppl-muted", "Create the first statutory rule pack below." }
                            }
                        }
                        if total > 0 && page_rows.is_empty() {
                            div { class: "ppl-empty",
                                p { class: "ppl-empty-title", "No packs match" }
                                p { class: "ppl-muted", "Try a different search or clear the filters." }
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    onclick: move |_| clear_filters.call(()),
                                    "Clear search"
                                }
                            }
                        }
                        div { class: "ppl-rows",
                            for row in page_rows.clone() {
                                div { key: "{row.id}", class: "ppl-row",
                                    span {
                                        span { class: "ppl-row-title", "{row.title}" }
                                        span { class: "ppl-row-sub", "{row.sub}" }
                                    }
                                    span { class: "ppl-row-amount", "{row.amount}" }
                                    button {
                                        class: "ppl-btn ppl-btn-ghost",
                                        onclick: {
                                            let row_id = row.id.clone();
                                            move |_| open_pack.call(row_id.clone())
                                        },
                                        "Open"
                                    }
                                }
                            }
                        }
                        {pager(filtered_total, page_now, prev_page, next_page)}
                        if let Some(pack) = &selected_pack {
                            {country_pack_detail(pack)}
                            if country_pack_next_status(pack).is_some() {
                                h3 { class: "ppl-h2", "Move this pack" }
                                div { class: "ppl-filters",
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-pack-tstatus", "Status" }
                                        select {
                                            id: "ppl-pack-tstatus",
                                            class: "ppl-input",
                                            value: "{t_status_text}",
                                            onchange: move |event| t_status.set(event.value()),
                                            option { value: "", "Choose status" }
                                            for target in ["validated", "active", "superseded"] {
                                                option { key: "{target}", value: "{target}", "{target}" }
                                            }
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-pack-proof", "Proof" }
                                        input {
                                            id: "ppl-pack-proof",
                                            class: "ppl-input",
                                            r#type: "text",
                                            value: "{t_proof_text}",
                                            oninput: move |event| t_proof.set(event.value()),
                                        }
                                    }
                                }
                                if !t_note_text.is_empty() {
                                    p { class: "ppl-error", role: "alert", "{t_note_text}" }
                                }
                                if let Some(text) = t_done {
                                    p { class: "ppl-muted", role: "status", "{text}" }
                                }
                                if let Some(text) = t_error {
                                    p { class: "ppl-error", role: "alert", "{text}" }
                                }
                                div { class: "ppl-form-actions",
                                    button {
                                        class: "ppl-btn",
                                        disabled: t_busy,
                                        onclick: move |_| submit_transition.call(()),
                                        if t_busy { "Moving…" } else { "Move pack" }
                                    }
                                }
                            }
                        }
                        h3 { class: "ppl-h2", "Create a country pack" }
                        div { class: "ppl-filters",
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-pack-country", "Country" }
                                input {
                                    id: "ppl-pack-country",
                                    class: "ppl-input",
                                    r#type: "text",
                                    placeholder: "TH",
                                    value: "{c_country_text}",
                                    oninput: move |event| c_country.set(event.value()),
                                }
                            }
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-pack-version", "Version" }
                                input {
                                    id: "ppl-pack-version",
                                    class: "ppl-input",
                                    r#type: "text",
                                    value: "{c_version_text}",
                                    oninput: move |event| c_version.set(event.value()),
                                }
                            }
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-pack-rules", "Rules JSON" }
                                input {
                                    id: "ppl-pack-rules",
                                    class: "ppl-input",
                                    r#type: "text",
                                    placeholder: "JSON object",
                                    value: "{c_rules_text}",
                                    oninput: move |event| c_rules.set(event.value()),
                                }
                            }
                            div { class: "ppl-filter",
                                label { class: "ppl-label", r#for: "ppl-pack-formats", "Export formats" }
                                input {
                                    id: "ppl-pack-formats",
                                    class: "ppl-input",
                                    r#type: "text",
                                    placeholder: "csv, xml",
                                    value: "{c_formats_text}",
                                    oninput: move |event| c_formats.set(event.value()),
                                }
                            }
                        }
                        if !c_note_text.is_empty() {
                            p { class: "ppl-error", role: "alert", "{c_note_text}" }
                        }
                        if let Some(text) = c_done {
                            p { class: "ppl-muted", role: "status", "{text}" }
                        }
                        if let Some(text) = c_error {
                            p { class: "ppl-error", role: "alert", "{text}" }
                        }
                        div { class: "ppl-form-actions",
                            button {
                                class: "ppl-btn",
                                disabled: c_busy,
                                onclick: move |_| submit_create.call(()),
                                if c_busy { "Creating…" } else { "Create pack" }
                            }
                        }
                    },
                }
            }
        }
    }
}

fn time_entry_id_ok(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty()
        && value.len() <= 200
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'-'
                || byte == b'_'
                || byte == b'.'
                || byte == b':'
        })
}

fn time_hours_of(text: &str) -> Option<f64> {
    let hours: f64 = text.trim().parse().ok()?;
    if hours.is_finite() && (0.0..=24.0).contains(&hours) {
        Some(hours)
    } else {
        None
    }
}

fn time_version_of(text: &str) -> Option<i64> {
    let version: i64 = text.trim().parse().ok()?;
    if version >= 1 { Some(version) } else { None }
}

fn time_work_error(
    work_date: &str,
    regular: &str,
    overtime: &str,
    note: &str,
) -> Option<String> {
    if !valid_date(work_date.trim()) {
        return Some("Choose a valid work date.".to_owned());
    }
    let regular_hours = time_hours_of(regular);
    let overtime_hours = if overtime.trim().is_empty() {
        Some(0.0)
    } else {
        time_hours_of(overtime)
    };
    let (regular_hours, overtime_hours) = match (regular_hours, overtime_hours) {
        (Some(regular), Some(overtime)) => (regular, overtime),
        _ => return Some("Enter regular and overtime hours between 0 and 24.".to_owned()),
    };
    let total = regular_hours + overtime_hours;
    if total <= 0.0 || total > 24.0 {
        return Some("Enter a positive total of at most 24 hours per day.".to_owned());
    }
    if note.chars().count() > 500 {
        return Some("Keep the note within 500 characters.".to_owned());
    }
    None
}

fn time_work_parts(regular: &str, overtime: &str) -> Option<(f64, f64)> {
    let regular_hours = time_hours_of(regular)?;
    let overtime_hours = if overtime.trim().is_empty() {
        Some(0.0)
    } else {
        time_hours_of(overtime)
    }?;
    Some((regular_hours, overtime_hours))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimeEntryCreateForm {
    pub engagement_id: String,
    pub work_date: String,
    pub regular_hours: String,
    pub overtime_hours: String,
    pub note: String,
}

impl TimeEntryCreateForm {
    pub fn error(&self) -> Option<String> {
        if !time_entry_id_ok(&self.engagement_id) {
            return Some("Choose the current employee placement for this time entry.".to_owned());
        }
        time_work_error(
            &self.work_date,
            &self.regular_hours,
            &self.overtime_hours,
            &self.note,
        )
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self) -> Option<TimeEntryCreate> {
        if !self.ok() {
            return None;
        }
        let (regular_hours, overtime_hours) =
            time_work_parts(&self.regular_hours, &self.overtime_hours)?;
        Some(TimeEntryCreate {
            engagement_id: self.engagement_id.trim().to_owned(),
            work_date: self.work_date.trim().to_owned(),
            regular_hours,
            overtime_hours,
            note: self.note.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimeEntryCreateDraft {
    pub req: TimeEntryCreate,
    pub key: String,
}

pub fn plan_time_entry_create(
    current: &Option<TimeEntryCreateDraft>,
    form: &TimeEntryCreateForm,
) -> Option<TimeEntryCreateDraft> {
    let req = form.request()?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-time-entry")?;
    Some(TimeEntryCreateDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimeEntryUpdateForm {
    pub id: String,
    pub work_date: String,
    pub regular_hours: String,
    pub overtime_hours: String,
    pub note: String,
    pub expected_version: String,
    pub attachment_set_ids: String,
}

impl TimeEntryUpdateForm {
    fn attachments(&self) -> Vec<String> {
        self.attachment_set_ids
            .split(',')
            .map(|item| item.trim().to_owned())
            .filter(|item| !item.is_empty())
            .collect()
    }

    pub fn error(&self) -> Option<String> {
        if !time_entry_id_ok(&self.id) {
            return Some("Enter the time entry reference to correct.".to_owned());
        }
        if time_version_of(&self.expected_version).is_none() {
            return Some("Reload the current time entry before saving.".to_owned());
        }
        if self.attachments().len() > 20 {
            return Some("Bind at most 20 correction proof attachments.".to_owned());
        }
        time_work_error(
            &self.work_date,
            &self.regular_hours,
            &self.overtime_hours,
            &self.note,
        )
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self) -> Option<TimeEntryUpdate> {
        if !self.ok() {
            return None;
        }
        let (regular_hours, overtime_hours) =
            time_work_parts(&self.regular_hours, &self.overtime_hours)?;
        Some(TimeEntryUpdate {
            id: self.id.trim().to_owned(),
            work_date: self.work_date.trim().to_owned(),
            regular_hours,
            overtime_hours,
            note: self.note.trim().to_owned(),
            expected_version: time_version_of(&self.expected_version)?,
            attachment_set_ids: self.attachments(),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimeEntryUpdateDraft {
    pub req: TimeEntryUpdate,
    pub key: String,
}

pub fn plan_time_entry_update(
    current: &Option<TimeEntryUpdateDraft>,
    form: &TimeEntryUpdateForm,
) -> Option<TimeEntryUpdateDraft> {
    let req = form.request()?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-time-entry-update")?;
    Some(TimeEntryUpdateDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimeEntryReviewForm {
    pub id: String,
    pub expected_version: String,
    pub reason: String,
}

impl TimeEntryReviewForm {
    fn base_error(&self) -> Option<String> {
        if !time_entry_id_ok(&self.id) {
            return Some("Enter the time entry reference to review.".to_owned());
        }
        if time_version_of(&self.expected_version).is_none() {
            return Some("Reload the current time entry before deciding.".to_owned());
        }
        None
    }

    pub fn approve_error(&self) -> Option<String> {
        self.base_error()
    }

    pub fn reject_error(&self) -> Option<String> {
        if let Some(error) = self.base_error() {
            return Some(error);
        }
        if !(3..=500).contains(&self.reason.trim().chars().count()) {
            return Some("Give a reason between 3 and 500 characters.".to_owned());
        }
        None
    }

    pub fn approve_request(&self) -> Option<TimeEntryApprove> {
        if self.approve_error().is_some() {
            return None;
        }
        Some(TimeEntryApprove {
            id: self.id.trim().to_owned(),
            expected_version: time_version_of(&self.expected_version)?,
        })
    }

    pub fn reject_request(&self) -> Option<TimeEntryReview> {
        if self.reject_error().is_some() {
            return None;
        }
        Some(TimeEntryReview {
            id: self.id.trim().to_owned(),
            expected_version: time_version_of(&self.expected_version)?,
            reason: self.reason.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeEntryReviewDraft {
    pub req: TimeEntryReview,
    pub key: String,
}

pub fn plan_time_entry_reject(
    current: &Option<TimeEntryReviewDraft>,
    form: &TimeEntryReviewForm,
) -> Option<TimeEntryReviewDraft> {
    let req = form.reject_request()?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-time-entry-reject")?;
    Some(TimeEntryReviewDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeEntryApproveDraft {
    pub req: TimeEntryApprove,
    pub key: String,
}

pub fn plan_time_entry_approve(
    current: &Option<TimeEntryApproveDraft>,
    form: &TimeEntryReviewForm,
) -> Option<TimeEntryApproveDraft> {
    let req = form.approve_request()?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-time-entry-approve")?;
    Some(TimeEntryApproveDraft { req, key })
}

#[allow(non_snake_case)]
pub fn TimeEntries(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let mut c_engagement = use_signal(String::new);
    let mut c_date = use_signal(String::new);
    let mut c_regular = use_signal(String::new);
    let mut c_ot = use_signal(String::new);
    let mut c_note_text = use_signal(String::new);
    let mut c_held = use_signal(|| None::<TimeEntryCreateDraft>);
    let mut c_msg = use_signal(String::new);
    let mut u_id = use_signal(String::new);
    let mut u_version = use_signal(String::new);
    let mut u_date = use_signal(String::new);
    let mut u_regular = use_signal(String::new);
    let mut u_ot = use_signal(String::new);
    let mut u_note_text = use_signal(String::new);
    let mut u_attach = use_signal(String::new);
    let mut u_held = use_signal(|| None::<TimeEntryUpdateDraft>);
    let mut u_msg = use_signal(String::new);
    let mut r_id = use_signal(String::new);
    let mut r_version = use_signal(String::new);
    let mut r_reason = use_signal(String::new);
    let mut rej_held = use_signal(|| None::<TimeEntryReviewDraft>);
    let mut rej_msg = use_signal(String::new);
    let mut app_held = use_signal(|| None::<TimeEntryApproveDraft>);
    let mut app_msg = use_signal(String::new);
    let first = port.clone();
    let c_sent = use_resource(move || {
        let p = first.clone();
        async move {
            match c_held.read().clone() {
                Some(draft) => {
                    let result = p.create_time_entry(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let second = port.clone();
    let u_sent = use_resource(move || {
        let p = second.clone();
        async move {
            match u_held.read().clone() {
                Some(draft) => {
                    let result = p.update_time_entry(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let third = port.clone();
    let rej_sent = use_resource(move || {
        let p = third.clone();
        async move {
            match rej_held.read().clone() {
                Some(draft) => {
                    let result = p.reject_time_entry(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let fourth = port.clone();
    let app_sent = use_resource(move || {
        let p = fourth.clone();
        async move {
            match app_held.read().clone() {
                Some(draft) => {
                    let result = p.approve_time_entry(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let c_held_now = c_held.read().clone();
    let c_paired = (*c_sent.read()).clone().flatten();
    let c_result = match (&c_paired, &c_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let c_busy = c_held_now.is_some() && c_result.is_none();
    let c_done = match &c_result {
        Some(Ok(done)) => Some(format!(
            "Time entry submitted · {} · {} · v{}",
            done.id, done.status, done.version
        )),
        _ => None,
    };
    let c_error = match &c_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let u_held_now = u_held.read().clone();
    let u_paired = (*u_sent.read()).clone().flatten();
    let u_result = match (&u_paired, &u_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let u_busy = u_held_now.is_some() && u_result.is_none();
    let u_done = match &u_result {
        Some(Ok(done)) => Some(format!(
            "Time entry saved · {} · {} · v{}",
            done.id, done.status, done.version
        )),
        _ => None,
    };
    let u_error = match &u_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let rej_held_now = rej_held.read().clone();
    let rej_paired = (*rej_sent.read()).clone().flatten();
    let rej_result = match (&rej_paired, &rej_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let rej_busy = rej_held_now.is_some() && rej_result.is_none();
    let rej_done = match &rej_result {
        Some(Ok(done)) => Some(format!(
            "Time entry rejected · {} · {} · v{}",
            done.id, done.status, done.version
        )),
        _ => None,
    };
    let rej_error = match &rej_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let app_held_now = app_held.read().clone();
    let app_paired = (*app_sent.read()).clone().flatten();
    let app_result = match (&app_paired, &app_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let app_busy = app_held_now.is_some() && app_result.is_none();
    let app_done = match &app_result {
        Some(Ok(done)) => Some(format!(
            "Time entry approved · {} · {} · v{}",
            done.id, done.status, done.version
        )),
        _ => None,
    };
    let app_error = match &app_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let submit_create = {
        let sent_res = c_sent;
        Callback::new(move |_: ()| {
            if c_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            c_msg.set(String::new());
            let form = TimeEntryCreateForm {
                engagement_id: c_engagement.read().clone(),
                work_date: c_date.read().clone(),
                regular_hours: c_regular.read().clone(),
                overtime_hours: c_ot.read().clone(),
                note: c_note_text.read().clone(),
            };
            let held_now = c_held.read().clone();
            match plan_time_entry_create(&held_now, &form) {
                Some(draft) => {
                    c_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    c_msg.set(
                        form.error()
                            .unwrap_or_else(|| "Review this time entry and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_update = {
        let sent_res = u_sent;
        Callback::new(move |_: ()| {
            if u_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            u_msg.set(String::new());
            let form = TimeEntryUpdateForm {
                id: u_id.read().clone(),
                work_date: u_date.read().clone(),
                regular_hours: u_regular.read().clone(),
                overtime_hours: u_ot.read().clone(),
                note: u_note_text.read().clone(),
                expected_version: u_version.read().clone(),
                attachment_set_ids: u_attach.read().clone(),
            };
            let held_now = u_held.read().clone();
            match plan_time_entry_update(&held_now, &form) {
                Some(draft) => {
                    u_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    u_msg.set(
                        form.error()
                            .unwrap_or_else(|| "Review this time entry and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_reject = {
        let sent_res = rej_sent;
        Callback::new(move |_: ()| {
            if rej_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            rej_msg.set(String::new());
            let form = TimeEntryReviewForm {
                id: r_id.read().clone(),
                expected_version: r_version.read().clone(),
                reason: r_reason.read().clone(),
            };
            let held_now = rej_held.read().clone();
            match plan_time_entry_reject(&held_now, &form) {
                Some(draft) => {
                    rej_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    rej_msg.set(
                        form.reject_error()
                            .unwrap_or_else(|| "Review this time entry and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_approve = {
        let sent_res = app_sent;
        Callback::new(move |_: ()| {
            if app_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            app_msg.set(String::new());
            let form = TimeEntryReviewForm {
                id: r_id.read().clone(),
                expected_version: r_version.read().clone(),
                reason: r_reason.read().clone(),
            };
            let held_now = app_held.read().clone();
            match plan_time_entry_approve(&held_now, &form) {
                Some(draft) => {
                    app_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    app_msg.set(
                        form.approve_error()
                            .unwrap_or_else(|| "Review this time entry and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let c_engagement_text = c_engagement.read().clone();
    let c_date_text = c_date.read().clone();
    let c_regular_text = c_regular.read().clone();
    let c_ot_text = c_ot.read().clone();
    let c_note_field = c_note_text.read().clone();
    let c_msg_text = c_msg.read().clone();
    let u_id_text = u_id.read().clone();
    let u_version_text = u_version.read().clone();
    let u_date_text = u_date.read().clone();
    let u_regular_text = u_regular.read().clone();
    let u_ot_text = u_ot.read().clone();
    let u_note_field = u_note_text.read().clone();
    let u_attach_text = u_attach.read().clone();
    let u_msg_text = u_msg.read().clone();
    let r_id_text = r_id.read().clone();
    let r_version_text = r_version.read().clone();
    let r_reason_text = r_reason.read().clone();
    let rej_msg_text = rej_msg.read().clone();
    let app_msg_text = app_msg.read().clone();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Time entries", &holding_slug)}
            section { class: "ppl-card", aria_label: "Time entries",
                h2 { class: "ppl-h2", "Time entries" }
                p { class: "ppl-muted", "Submit recorded time for your own placement, correct a returned entry, or review an entry as a time manager. The server checks ownership and the time-manager role on every submit, and correction proof can be bound only while resubmitting a rejected entry." }
                h3 { class: "ppl-h2", "Submit time" }
                div { class: "ppl-filters",
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-engagement", "Placement" }
                        input {
                            id: "ppl-time-engagement",
                            class: "ppl-input",
                            r#type: "text",
                            value: "{c_engagement_text}",
                            oninput: move |event| c_engagement.set(event.value()),
                        }
                    }
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-date", "Work date" }
                        input {
                            id: "ppl-time-date",
                            class: "ppl-input",
                            r#type: "text",
                            placeholder: "2026-09-03",
                            value: "{c_date_text}",
                            oninput: move |event| c_date.set(event.value()),
                        }
                    }
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-regular", "Regular hours" }
                        input {
                            id: "ppl-time-regular",
                            class: "ppl-input",
                            r#type: "text",
                            placeholder: "8",
                            value: "{c_regular_text}",
                            oninput: move |event| c_regular.set(event.value()),
                        }
                    }
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-overtime", "Overtime hours" }
                        input {
                            id: "ppl-time-overtime",
                            class: "ppl-input",
                            r#type: "text",
                            placeholder: "0",
                            value: "{c_ot_text}",
                            oninput: move |event| c_ot.set(event.value()),
                        }
                    }
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-note", "Note" }
                        input {
                            id: "ppl-time-note",
                            class: "ppl-input",
                            r#type: "text",
                            value: "{c_note_field}",
                            oninput: move |event| c_note_text.set(event.value()),
                        }
                    }
                }
                if !c_msg_text.is_empty() {
                    p { class: "ppl-error", role: "alert", "{c_msg_text}" }
                }
                if let Some(text) = c_done {
                    p { class: "ppl-muted", role: "status", "{text}" }
                }
                if let Some(text) = c_error {
                    p { class: "ppl-error", role: "alert", "{text}" }
                }
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn",
                        disabled: c_busy,
                        onclick: move |_| submit_create.call(()),
                        if c_busy { "Submitting…" } else { "Submit time" }
                    }
                }
                h3 { class: "ppl-h2", "Correct time" }
                div { class: "ppl-filters",
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-uid", "Entry" }
                        input {
                            id: "ppl-time-uid",
                            class: "ppl-input",
                            r#type: "text",
                            value: "{u_id_text}",
                            oninput: move |event| u_id.set(event.value()),
                        }
                    }
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-uversion", "Version" }
                        input {
                            id: "ppl-time-uversion",
                            class: "ppl-input",
                            r#type: "text",
                            value: "{u_version_text}",
                            oninput: move |event| u_version.set(event.value()),
                        }
                    }
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-udate", "Work date" }
                        input {
                            id: "ppl-time-udate",
                            class: "ppl-input",
                            r#type: "text",
                            placeholder: "2026-09-03",
                            value: "{u_date_text}",
                            oninput: move |event| u_date.set(event.value()),
                        }
                    }
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-uregular", "Regular hours" }
                        input {
                            id: "ppl-time-uregular",
                            class: "ppl-input",
                            r#type: "text",
                            placeholder: "8",
                            value: "{u_regular_text}",
                            oninput: move |event| u_regular.set(event.value()),
                        }
                    }
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-uot", "Overtime hours" }
                        input {
                            id: "ppl-time-uot",
                            class: "ppl-input",
                            r#type: "text",
                            placeholder: "0",
                            value: "{u_ot_text}",
                            oninput: move |event| u_ot.set(event.value()),
                        }
                    }
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-unote", "Note" }
                        input {
                            id: "ppl-time-unote",
                            class: "ppl-input",
                            r#type: "text",
                            value: "{u_note_field}",
                            oninput: move |event| u_note_text.set(event.value()),
                        }
                    }
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-uattach", "Correction proof" }
                        input {
                            id: "ppl-time-uattach",
                            class: "ppl-input",
                            r#type: "text",
                            placeholder: "Attachment sets, comma separated",
                            value: "{u_attach_text}",
                            oninput: move |event| u_attach.set(event.value()),
                        }
                    }
                }
                if !u_msg_text.is_empty() {
                    p { class: "ppl-error", role: "alert", "{u_msg_text}" }
                }
                if let Some(text) = u_done {
                    p { class: "ppl-muted", role: "status", "{text}" }
                }
                if let Some(text) = u_error {
                    p { class: "ppl-error", role: "alert", "{text}" }
                }
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn",
                        disabled: u_busy,
                        onclick: move |_| submit_update.call(()),
                        if u_busy { "Saving…" } else { "Save correction" }
                    }
                }
                h3 { class: "ppl-h2", "Review time" }
                p { class: "ppl-muted", "Approving or returning an entry needs the time-manager role. Without it the server refuses the decision and this screen shows the refusal." }
                div { class: "ppl-filters",
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-rid", "Entry" }
                        input {
                            id: "ppl-time-rid",
                            class: "ppl-input",
                            r#type: "text",
                            value: "{r_id_text}",
                            oninput: move |event| r_id.set(event.value()),
                        }
                    }
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-rversion", "Version" }
                        input {
                            id: "ppl-time-rversion",
                            class: "ppl-input",
                            r#type: "text",
                            value: "{r_version_text}",
                            oninput: move |event| r_version.set(event.value()),
                        }
                    }
                    div { class: "ppl-filter",
                        label { class: "ppl-label", r#for: "ppl-time-rreason", "Reason" }
                        input {
                            id: "ppl-time-rreason",
                            class: "ppl-input",
                            r#type: "text",
                            value: "{r_reason_text}",
                            oninput: move |event| r_reason.set(event.value()),
                        }
                    }
                }
                if !rej_msg_text.is_empty() {
                    p { class: "ppl-error", role: "alert", "{rej_msg_text}" }
                }
                if !app_msg_text.is_empty() {
                    p { class: "ppl-error", role: "alert", "{app_msg_text}" }
                }
                if let Some(text) = rej_done {
                    p { class: "ppl-muted", role: "status", "{text}" }
                }
                if let Some(text) = rej_error {
                    p { class: "ppl-error", role: "alert", "{text}" }
                }
                if let Some(text) = app_done {
                    p { class: "ppl-muted", role: "status", "{text}" }
                }
                if let Some(text) = app_error {
                    p { class: "ppl-error", role: "alert", "{text}" }
                }
                div { class: "ppl-form-actions",
                    button {
                        class: "ppl-btn",
                        disabled: rej_busy,
                        onclick: move |_| submit_reject.call(()),
                        if rej_busy { "Returning…" } else { "Return entry" }
                    }
                    button {
                        class: "ppl-btn",
                        disabled: app_busy,
                        onclick: move |_| submit_approve.call(()),
                        if app_busy { "Approving…" } else { "Approve entry" }
                    }
                }
            }
        }
    }
}

pub fn payment_item_row(item: &PaymentItem) -> Row {
    Row {
        id: item.id.clone(),
        title: item.payee_name.clone(),
        sub: join_bits(&[&item.reference, &item.status]),
        amount: money(item.amount_minor, &item.currency),
    }
}

pub fn payment_item_rows(items: &[PaymentItem]) -> Vec<Row> {
    items.iter().map(payment_item_row).collect()
}

pub fn payment_outstanding(view: &PaymentBatchView) -> Vec<PaymentItem> {
    view.items
        .iter()
        .filter(|item| matches!(item.status.as_str(), "outstanding" | "failed"))
        .cloned()
        .collect()
}

pub fn payment_failed_count(view: &PaymentBatchView) -> usize {
    view.items.iter().filter(|item| item.status == "failed").count()
}

pub fn payment_creator(batch: &PaymentBatch) -> &str {
    batch
        .retry_requested_by
        .as_deref()
        .unwrap_or(batch.created_by.as_str())
}

fn payment_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 180
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'-'
                || byte == b'_'
                || byte == b'.'
                || byte == b':'
        })
}

fn payment_perm(view: &PaymentBatchView, permission: &str) -> bool {
    view.permissions.iter().any(|held| held == permission)
}

fn payment_scope(view: &PaymentBatchView) -> bool {
    !view.actor_id.trim().is_empty()
        && view.branch_id.is_none()
        && view.department_id.is_none()
}

pub fn can_prepare_payment(view: &PaymentBatchView) -> bool {
    view.run_state == "posted"
        && view.batch.is_none()
        && payment_scope(view)
        && payment_perm(view, "payroll.payment.prepare")
        && !view.run_id.trim().is_empty()
}

pub fn can_approve_payment(view: &PaymentBatchView) -> bool {
    let Some(batch) = &view.batch else {
        return false;
    };
    batch.status == "draft"
        && batch.version >= 1
        && !batch.id.trim().is_empty()
        && payment_scope(view)
        && payment_perm(view, "finance.pay")
        && view.actor_id != payment_creator(batch)
}

pub fn can_export_payment(view: &PaymentBatchView) -> bool {
    let Some(batch) = &view.batch else {
        return false;
    };
    batch.status == "approved"
        && batch.version >= 1
        && !batch.id.trim().is_empty()
        && payment_scope(view)
        && payment_perm(view, "payroll.payment.execute")
}

pub fn can_retry_payment(view: &PaymentBatchView) -> bool {
    let Some(batch) = &view.batch else {
        return false;
    };
    batch.status == "partially_settled"
        && batch.version >= 1
        && !batch.id.trim().is_empty()
        && payment_scope(view)
        && payment_perm(view, "payroll.payment.prepare")
        && payment_failed_count(view) > 0
}

pub fn can_confirm_payment(view: &PaymentBatchView) -> bool {
    let Some(batch) = &view.batch else {
        return false;
    };
    matches!(batch.status.as_str(), "exported" | "partially_settled")
        && batch.version >= 1
        && !batch.id.trim().is_empty()
        && payment_scope(view)
        && payment_perm(view, "finance.pay")
        && !payment_outstanding(view).is_empty()
}

pub fn can_download_payment_file(view: &PaymentBatchView) -> bool {
    let Some(batch) = &view.batch else {
        return false;
    };
    matches!(
        batch.status.as_str(),
        "exported" | "partially_settled" | "settled"
    ) && !batch.id.trim().is_empty()
        && payment_perm(view, "payroll.payment.read")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentCreateForm {
    pub format_code: String,
    pub bank_account_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentCreateDraft {
    pub req: PaymentCreate,
    pub key: String,
}

pub fn plan_payment_create(
    current: &Option<PaymentCreateDraft>,
    view: &PaymentBatchView,
    form: &PaymentCreateForm,
) -> Option<PaymentCreateDraft> {
    if !can_prepare_payment(view) {
        return None;
    }
    let format_code = form.format_code.trim();
    if !PAYMENT_FORMATS.contains(&format_code) {
        return None;
    }
    let bank_text = form.bank_account_id.trim();
    let bank_account_id = if bank_text.is_empty() {
        None
    } else if payment_id_ok(bank_text) {
        Some(bank_text.to_owned())
    } else {
        return None;
    };
    let req = PaymentCreate {
        source_type: "payroll".to_owned(),
        source_id: view.run_id.clone(),
        format_code: format_code.to_owned(),
        bank_account_id,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payment-create")?;
    Some(PaymentCreateDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentApproveDraft {
    pub req: PaymentApprove,
    pub key: String,
}

pub fn plan_payment_approve(
    current: &Option<PaymentApproveDraft>,
    view: &PaymentBatchView,
) -> Option<PaymentApproveDraft> {
    if !can_approve_payment(view) {
        return None;
    }
    let batch = view.batch.as_ref()?;
    let req = PaymentApprove {
        id: batch.id.clone(),
        expected_version: batch.version,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payment-approve")?;
    Some(PaymentApproveDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentRetryDraft {
    pub req: PaymentRetry,
    pub key: String,
}

pub fn plan_payment_retry(
    current: &Option<PaymentRetryDraft>,
    view: &PaymentBatchView,
) -> Option<PaymentRetryDraft> {
    if !can_retry_payment(view) {
        return None;
    }
    let batch = view.batch.as_ref()?;
    let req = PaymentRetry {
        id: batch.id.clone(),
        expected_version: batch.version,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payment-retry")?;
    Some(PaymentRetryDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentExportDraft {
    pub req: PaymentExport,
    pub key: String,
}

pub fn plan_payment_export(
    current: &Option<PaymentExportDraft>,
    view: &PaymentBatchView,
) -> Option<PaymentExportDraft> {
    if !can_export_payment(view) {
        return None;
    }
    let batch = view.batch.as_ref()?;
    let req = PaymentExport {
        id: batch.id.clone(),
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payment-export")?;
    Some(PaymentExportDraft { req, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentConfirmLine {
    pub reference: String,
    pub status: String,
    pub confirmation_ref: String,
    pub bank_transaction_id: String,
    pub bank_version: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentConfirmDraft {
    pub req: PaymentConfirm,
    pub key: String,
}

pub fn payment_confirm_lines(view: &PaymentBatchView) -> Vec<PaymentConfirmLine> {
    payment_outstanding(view)
        .iter()
        .map(|item| PaymentConfirmLine {
            reference: item.reference.clone(),
            status: "confirmed".to_owned(),
            confirmation_ref: String::new(),
            bank_transaction_id: String::new(),
            bank_version: String::new(),
        })
        .collect()
}

pub fn plan_payment_confirm(
    current: &Option<PaymentConfirmDraft>,
    view: &PaymentBatchView,
    lines: &[PaymentConfirmLine],
) -> Option<PaymentConfirmDraft> {
    if !can_confirm_payment(view) {
        return None;
    }
    let batch = view.batch.as_ref()?;
    let wants: Vec<String> = payment_outstanding(view)
        .iter()
        .map(|item| item.reference.clone())
        .collect();
    let got: Vec<String> = lines.iter().map(|line| line.reference.clone()).collect();
    if wants != got {
        return None;
    }
    let mut rows: Vec<PaymentConfirmRow> = Vec::with_capacity(lines.len());
    for line in lines {
        let status = line.status.trim();
        let confirmation = line.confirmation_ref.trim();
        let bank_id = line.bank_transaction_id.trim();
        let bank_version = line.bank_version.trim();
        let row = match status {
            "confirmed" => {
                if confirmation.is_empty()
                    || confirmation.chars().count() > 160
                    || !payment_id_ok(bank_id)
                {
                    return None;
                }
                let version: i64 = bank_version.parse().ok()?;
                if version < 1 {
                    return None;
                }
                PaymentConfirmRow {
                    reference: line.reference.clone(),
                    status: "confirmed".to_owned(),
                    confirmation_ref: Some(confirmation.to_owned()),
                    bank_transaction_id: Some(bank_id.to_owned()),
                    bank_version: Some(version),
                }
            }
            "failed" => {
                if !bank_id.is_empty() || !bank_version.is_empty() {
                    return None;
                }
                if confirmation.chars().count() > 160 {
                    return None;
                }
                PaymentConfirmRow {
                    reference: line.reference.clone(),
                    status: "failed".to_owned(),
                    confirmation_ref: if confirmation.is_empty() {
                        None
                    } else {
                        Some(confirmation.to_owned())
                    },
                    bank_transaction_id: None,
                    bank_version: None,
                }
            }
            _ => return None,
        };
        rows.push(row);
    }
    let req = PaymentConfirm {
        id: batch.id.clone(),
        rows,
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-payment-confirm")?;
    Some(PaymentConfirmDraft { req, key })
}

fn payment_lines_match(lines: &[PaymentConfirmLine], view: &PaymentBatchView) -> bool {
    let wants: Vec<String> = payment_outstanding(view)
        .iter()
        .map(|item| item.reference.clone())
        .collect();
    let got: Vec<String> = lines.iter().map(|line| line.reference.clone()).collect();
    wants == got
}

fn payment_with_line(
    lines: &[PaymentConfirmLine],
    index: usize,
    apply: impl Fn(&mut PaymentConfirmLine),
) -> Vec<PaymentConfirmLine> {
    let mut next = lines.to_vec();
    if let Some(line) = next.get_mut(index) {
        apply(line);
    }
    next
}

#[allow(non_snake_case)]
pub fn PaymentBatchPanel(port: Arc<dyn PeoplePort>, run_id: String) -> Element {
    let first = port.clone();
    let want = run_id.clone();
    let view_res = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_payment_batch(&want).await }
    });
    let mut create_held = use_signal(|| None::<PaymentCreateDraft>);
    let mut create_error = use_signal(String::new);
    let mut format_text = use_signal(|| "generic-csv".to_owned());
    let mut bank_text = use_signal(String::new);
    let second = port.clone();
    let create_res = use_resource(move || {
        let p = second.clone();
        async move {
            match create_held.read().clone() {
                Some(draft) => {
                    let result = p.create_payment_batch(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut approve_held = use_signal(|| None::<PaymentApproveDraft>);
    let mut approve_error = use_signal(String::new);
    let third = port.clone();
    let approve_res = use_resource(move || {
        let p = third.clone();
        async move {
            match approve_held.read().clone() {
                Some(draft) => {
                    let result = p.approve_payment_batch(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut retry_held = use_signal(|| None::<PaymentRetryDraft>);
    let mut retry_error = use_signal(String::new);
    let fourth = port.clone();
    let retry_res = use_resource(move || {
        let p = fourth.clone();
        async move {
            match retry_held.read().clone() {
                Some(draft) => {
                    let result = p.retry_payment_batch(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut export_held = use_signal(|| None::<PaymentExportDraft>);
    let mut export_error = use_signal(String::new);
    let fifth = port.clone();
    let export_res = use_resource(move || {
        let p = fifth.clone();
        async move {
            match export_held.read().clone() {
                Some(draft) => {
                    let result = p.export_payment_batch(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut confirm_held = use_signal(|| None::<PaymentConfirmDraft>);
    let mut confirm_error = use_signal(String::new);
    let mut confirm_lines = use_signal(Vec::<PaymentConfirmLine>::new);
    let sixth = port.clone();
    let confirm_res = use_resource(move || {
        let p = sixth.clone();
        async move {
            match confirm_held.read().clone() {
                Some(draft) => {
                    let result = p.confirm_payment_batch(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut file_for = use_signal(|| None::<String>);
    let seventh = port.clone();
    let file_res = use_resource(move || {
        let p = seventh.clone();
        async move {
            match file_for.read().clone() {
                Some(mid) => Some((mid.clone(), p.get_payment_batch_file(&mid).await)),
                None => None,
            }
        }
    });
    let got = view_res.read();
    let retry_view = Callback::new(move |_: ()| {
        let mut r = view_res;
        r.restart();
    });
    let view_now = match view((*got).as_ref()) {
        View::Ready(found) if found.run_id == run_id => Some(found.clone()),
        _ => None,
    };
    let stored_lines = confirm_lines.read().clone();
    let lines_now = match &view_now {
        Some(found) if payment_lines_match(&stored_lines, found) => stored_lines.clone(),
        Some(found) => payment_confirm_lines(found),
        None => Vec::new(),
    };
    let create_held_now = create_held.read().clone();
    let got_create = create_res.read();
    let create_paired = (*got_create).clone().flatten();
    let create_result = match (&create_paired, &create_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let create_done = match &create_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let create_call_error = match &create_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let creating = create_held_now.is_some() && create_result.is_none();
    let approve_held_now = approve_held.read().clone();
    let got_approve = approve_res.read();
    let approve_paired = (*got_approve).clone().flatten();
    let approve_result = match (&approve_paired, &approve_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let approve_done = match &approve_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let approve_call_error = match &approve_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let approving = approve_held_now.is_some() && approve_result.is_none();
    let retry_held_now = retry_held.read().clone();
    let got_retry = retry_res.read();
    let retry_paired = (*got_retry).clone().flatten();
    let retry_result = match (&retry_paired, &retry_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let retry_done = match &retry_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let retry_call_error = match &retry_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let retrying = retry_held_now.is_some() && retry_result.is_none();
    let export_held_now = export_held.read().clone();
    let got_export = export_res.read();
    let export_paired = (*got_export).clone().flatten();
    let export_result = match (&export_paired, &export_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let export_done = match &export_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let export_call_error = match &export_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let exporting = export_held_now.is_some() && export_result.is_none();
    let confirm_held_now = confirm_held.read().clone();
    let got_confirm = confirm_res.read();
    let confirm_paired = (*got_confirm).clone().flatten();
    let confirm_result = match (&confirm_paired, &confirm_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let confirm_done = match &confirm_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let confirm_call_error = match &confirm_result {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let confirming = confirm_held_now.is_some() && confirm_result.is_none();
    let file_asked = file_for.read().clone();
    let got_file = file_res.read();
    let file_paired = (*got_file).clone().flatten();
    let file_result = match (&file_paired, &file_asked) {
        (Some((mid, result)), Some(asked)) if mid == asked => Some(result.clone()),
        _ => None,
    };
    let downloading = file_asked.is_some() && file_result.is_none();
    let submit_create = {
        let view_c = view_now.clone();
        let res = create_res;
        Callback::new(move |_: ()| {
            if create_held.read().is_some() && (*res.read()).is_none() {
                return;
            }
            create_error.set(String::new());
            let Some(found) = view_c.clone() else {
                return;
            };
            let form = PaymentCreateForm {
                format_code: format_text.read().clone(),
                bank_account_id: bank_text.read().clone(),
            };
            let held_now = create_held.read().clone();
            match plan_payment_create(&held_now, &found, &form) {
                Some(draft) => {
                    create_held.set(Some(draft));
                    let mut r = res;
                    r.restart();
                }
                None => {
                    create_error.set("Review the export format and bank account.".to_owned());
                }
            }
        })
    };
    let submit_approve = {
        let view_c = view_now.clone();
        let res = approve_res;
        Callback::new(move |_: ()| {
            if approve_held.read().is_some() && (*res.read()).is_none() {
                return;
            }
            approve_error.set(String::new());
            let Some(found) = view_c.clone() else {
                return;
            };
            let held_now = approve_held.read().clone();
            match plan_payment_approve(&held_now, &found) {
                Some(draft) => {
                    approve_held.set(Some(draft));
                    let mut r = res;
                    r.restart();
                }
                None => {
                    approve_error.set("Reload the payment batch before approving it.".to_owned());
                }
            }
        })
    };
    let submit_retry = {
        let view_c = view_now.clone();
        let res = retry_res;
        Callback::new(move |_: ()| {
            if retry_held.read().is_some() && (*res.read()).is_none() {
                return;
            }
            retry_error.set(String::new());
            let Some(found) = view_c.clone() else {
                return;
            };
            let held_now = retry_held.read().clone();
            match plan_payment_retry(&held_now, &found) {
                Some(draft) => {
                    retry_held.set(Some(draft));
                    let mut r = res;
                    r.restart();
                }
                None => {
                    retry_error.set("Refresh the payment batch before preparing a retry.".to_owned());
                }
            }
        })
    };
    let submit_export = {
        let view_c = view_now.clone();
        let res = export_res;
        Callback::new(move |_: ()| {
            if export_held.read().is_some() && (*res.read()).is_none() {
                return;
            }
            export_error.set(String::new());
            let Some(found) = view_c.clone() else {
                return;
            };
            let held_now = export_held.read().clone();
            match plan_payment_export(&held_now, &found) {
                Some(draft) => {
                    export_held.set(Some(draft));
                    let mut r = res;
                    r.restart();
                }
                None => {
                    export_error.set("Reload the payment batch before exporting it.".to_owned());
                }
            }
        })
    };
    let submit_confirm = {
        let view_c = view_now.clone();
        let base_lines = lines_now.clone();
        let res = confirm_res;
        Callback::new(move |_: ()| {
            if confirm_held.read().is_some() && (*res.read()).is_none() {
                return;
            }
            confirm_error.set(String::new());
            let Some(found) = view_c.clone() else {
                return;
            };
            let held_now = confirm_held.read().clone();
            match plan_payment_confirm(&held_now, &found, &base_lines) {
                Some(draft) => {
                    confirm_held.set(Some(draft));
                    let mut r = res;
                    r.restart();
                }
                None => {
                    confirm_error.set(
                        "Match bank evidence for confirmed rows, then try again.".to_owned(),
                    );
                }
            }
        })
    };
    let fetch_file = {
        let view_c = view_now.clone();
        let res = file_res;
        Callback::new(move |_: ()| {
            if downloading {
                return;
            }
            let Some(found) = view_c.clone() else {
                return;
            };
            let Some(batch) = found.batch.clone() else {
                return;
            };
            if !can_download_payment_file(&found) {
                return;
            }
            file_for.set(Some(batch.id.clone()));
            let mut r = res;
            r.restart();
        })
    };
    let retry_create = Callback::new(move |_: ()| {
        let mut r = create_res;
        r.restart();
    });
    let retry_approve = Callback::new(move |_: ()| {
        let mut r = approve_res;
        r.restart();
    });
    let retry_retry = Callback::new(move |_: ()| {
        let mut r = retry_res;
        r.restart();
    });
    let retry_export = Callback::new(move |_: ()| {
        let mut r = export_res;
        r.restart();
    });
    let retry_confirm = Callback::new(move |_: ()| {
        let mut r = confirm_res;
        r.restart();
    });
    let retry_file = Callback::new(move |_: ()| {
        let mut r = file_res;
        r.restart();
    });
    let reload_panel = Callback::new(move |_: ()| {
        create_held.set(None);
        approve_held.set(None);
        retry_held.set(None);
        export_held.set(None);
        confirm_held.set(None);
        file_for.set(None);
        confirm_lines.set(Vec::new());
        create_error.set(String::new());
        approve_error.set(String::new());
        retry_error.set(String::new());
        export_error.set(String::new());
        confirm_error.set(String::new());
        let mut r = view_res;
        r.restart();
    });
    let format_now = format_text.read().clone();
    let bank_now = bank_text.read().clone();
    let create_note = create_error.read().clone();
    let approve_note = approve_error.read().clone();
    let retry_note = retry_error.read().clone();
    let export_note = export_error.read().clone();
    let confirm_note = confirm_error.read().clone();
    rsx! {
        section { class: "ppl-card", aria_label: "Payment batch",
            p { class: "ppl-label ppl-section-label", "Payment batch" }
            match view((*got).as_ref()) {
                View::Wait => rsx! { p { class: "ppl-muted", "Loading payment batch…" } },
                View::Fail(error) => fail_block(error, retry_view),
                View::Ready(found) => {
                    if found.run_id != run_id {
                        rsx! { p { class: "ppl-muted", "Loading payment batch…" } }
                    } else {
                        rsx! {
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    onclick: move |_| reload_panel.call(()),
                                    "Reload payment batch"
                                }
                            }
                            match &found.batch {
                                None => {
                                    rsx! {
                                        p { class: "ppl-muted", "No payment batch yet." }
                                        if can_prepare_payment(found) {
                                            div { class: "ppl-fields",
                                                div { class: "ppl-field",
                                                    label { class: "ppl-label", r#for: "ppl-pay-format", "Export format" }
                                                    select {
                                                        id: "ppl-pay-format",
                                                        class: "ppl-input",
                                                        value: "{format_now}",
                                                        onchange: move |event| format_text.set(event.value()),
                                                        option { value: "generic-csv", "Generic CSV sandbox" }
                                                        option { value: "iso20022", "ISO 20022 sandbox" }
                                                    }
                                                }
                                                div { class: "ppl-field",
                                                    label { class: "ppl-label", r#for: "ppl-pay-bank", "Finance bank account ID" }
                                                    input {
                                                        id: "ppl-pay-bank",
                                                        class: "ppl-input",
                                                        value: "{bank_now}",
                                                        placeholder: "Finance bank account",
                                                        oninput: move |event| bank_text.set(event.value()),
                                                    }
                                                }
                                            }
                                            p { class: "ppl-muted", "Prepare from posted net payable, then approve and export the instruction." }
                                            div { class: "ppl-form-actions",
                                                button {
                                                    class: "ppl-btn",
                                                    disabled: creating,
                                                    onclick: move |_| submit_create.call(()),
                                                    if creating { "Preparing…" } else { "Prepare batch" }
                                                }
                                            }
                                        }
                                        if !create_note.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{create_note}" }
                                        }
                                        if let Some(done) = &create_done {
                                            p { class: "ppl-muted", aria_live: "polite", "Batch prepared — {done.status}, {done.item_count} payees, {done.total_minor} minor units. Reload to approve it." }
                                        }
                                        if let Some(error) = &create_call_error {
                                            {fail_block(error, retry_create)}
                                        }
                                    }
                                }
                                Some(batch) => {
                                    let rows = payment_item_rows(&found.items);
                                    rsx! {
                                        dl { class: "ppl-fields",
                                            div { class: "ppl-field", dt { "Status" } dd { "{batch.status}" } }
                                            div { class: "ppl-field", dt { "Format" } dd { "{batch.format_code}" } }
                                            div { class: "ppl-field", dt { "Total" } dd { "{money(batch.total_minor, &batch.currency)}" } }
                                            div { class: "ppl-field", dt { "Payees" } dd { "{found.items.len()}" } }
                                            div { class: "ppl-field", dt { "Version" } dd { "{batch.version}" } }
                                        }
                                        p { class: "ppl-muted", "Exported instructions do not transfer funds from this page." }
                                        div { class: "ppl-rows",
                                            for row in rows {
                                                div { class: "ppl-row", key: "{row.id}",
                                                    div {
                                                        span { class: "ppl-row-title", "{row.title}" }
                                                        span { class: "ppl-row-sub", "{row.sub}" }
                                                    }
                                                    span { class: "ppl-row-amount", "{row.amount}" }
                                                }
                                            }
                                        }
                                        div { class: "ppl-form-actions",
                                            if can_approve_payment(found) {
                                                button {
                                                    class: "ppl-btn",
                                                    disabled: approving,
                                                    onclick: move |_| submit_approve.call(()),
                                                    if approving { "Approving…" } else { "Approve batch" }
                                                }
                                            }
                                            if can_export_payment(found) {
                                                button {
                                                    class: "ppl-btn",
                                                    disabled: exporting,
                                                    onclick: move |_| submit_export.call(()),
                                                    if exporting { "Exporting…" } else { "Export instruction" }
                                                }
                                            }
                                            if can_retry_payment(found) {
                                                button {
                                                    class: "ppl-btn ppl-btn-ghost",
                                                    disabled: retrying,
                                                    onclick: move |_| submit_retry.call(()),
                                                    if retrying { "Preparing…" } else { "Prepare retry for rejected rows" }
                                                }
                                            }
                                            if can_download_payment_file(found) {
                                                button {
                                                    class: "ppl-btn ppl-btn-ghost",
                                                    disabled: downloading,
                                                    onclick: move |_| fetch_file.call(()),
                                                    if downloading { "Loading file…" } else { "Download file" }
                                                }
                                            }
                                        }
                                        if batch.status == "partially_settled" {
                                            p { class: "ppl-muted", "A retry requires another approval. The new file includes rejected rows only." }
                                        }
                                        if !approve_note.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{approve_note}" }
                                        }
                                        if let Some(done) = &approve_done {
                                            p { class: "ppl-muted", aria_live: "polite", "Approved — {done.status} (version {done.version}). Reload to export it." }
                                        }
                                        if let Some(error) = &approve_call_error {
                                            {fail_block(error, retry_approve)}
                                        }
                                        if !export_note.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{export_note}" }
                                        }
                                        if let Some(done) = &export_done {
                                            p { class: "ppl-muted", aria_live: "polite", "Exported — {done.item_count} payees. Reload to download or reconcile it." }
                                        }
                                        if let Some(error) = &export_call_error {
                                            {fail_block(error, retry_export)}
                                        }
                                        if !retry_note.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{retry_note}" }
                                        }
                                        if let Some(done) = &retry_done {
                                            p { class: "ppl-muted", aria_live: "polite", "Retry prepared — {done.retry_items} rejected rows (version {done.version}). Reload to approve it." }
                                        }
                                        if let Some(error) = &retry_call_error {
                                            {fail_block(error, retry_retry)}
                                        }
                                        match &file_result {
                                            Some(Ok(text)) => {
                                                rsx! { pre { class: "ppl-file", "{text}" } }
                                            }
                                            Some(Err(error)) => fail_block(error, retry_file),
                                            None => rsx! {},
                                        }
                                        if can_confirm_payment(found) {
                                            {
                                                let base_lines = lines_now.clone();
                                                rsx! {
                                                    p { class: "ppl-label ppl-section-label", "Reconcile bank results" }
                                                    p { class: "ppl-muted", "Confirm only accepted payments with transaction ID and version from Bank transactions. Rejected rows remain payable." }
                                                    for (index, line) in base_lines.iter().enumerate() {
                                                        div { class: "ppl-fields", key: "{line.reference}",
                                                            div { class: "ppl-field",
                                                                dt { "Payee" }
                                                                dd { "{line.reference}" }
                                                            }
                                                            div { class: "ppl-field",
                                                                label { class: "ppl-label", r#for: "ppl-pay-status-{index}", "Result" }
                                                                select {
                                                                    id: "ppl-pay-status-{index}",
                                                                    class: "ppl-input",
                                                                    value: "{line.status}",
                                                                    onchange: {
                                                                        let lines_c = base_lines.clone();
                                                                        move |event| {
                                                                            let value = event.value();
                                                                            confirm_lines.set(payment_with_line(&lines_c, index, move |held| held.status = value.clone()));
                                                                        }
                                                                    },
                                                                    option { value: "confirmed", "Confirmed" }
                                                                    option { value: "failed", "Failed" }
                                                                }
                                                            }
                                                            div { class: "ppl-field",
                                                                label { class: "ppl-label", r#for: "ppl-pay-ref-{index}", "Bank reference" }
                                                                input {
                                                                    id: "ppl-pay-ref-{index}",
                                                                    class: "ppl-input",
                                                                    value: "{line.confirmation_ref}",
                                                                    oninput: {
                                                                        let lines_c = base_lines.clone();
                                                                        move |event| {
                                                                            let value = event.value();
                                                                            confirm_lines.set(payment_with_line(&lines_c, index, move |held| held.confirmation_ref = value.clone()));
                                                                        }
                                                                    },
                                                                }
                                                            }
                                                            div { class: "ppl-field",
                                                                label { class: "ppl-label", r#for: "ppl-pay-bankid-{index}", "Bank transaction ID" }
                                                                input {
                                                                    id: "ppl-pay-bankid-{index}",
                                                                    class: "ppl-input",
                                                                    value: "{line.bank_transaction_id}",
                                                                    oninput: {
                                                                        let lines_c = base_lines.clone();
                                                                        move |event| {
                                                                            let value = event.value();
                                                                            confirm_lines.set(payment_with_line(&lines_c, index, move |held| held.bank_transaction_id = value.clone()));
                                                                        }
                                                                    },
                                                                }
                                                            }
                                                            div { class: "ppl-field",
                                                                label { class: "ppl-label", r#for: "ppl-pay-bankver-{index}", "Bank transaction version" }
                                                                input {
                                                                    id: "ppl-pay-bankver-{index}",
                                                                    class: "ppl-input",
                                                                    r#type: "number",
                                                                    min: "1",
                                                                    step: "1",
                                                                    value: "{line.bank_version}",
                                                                    oninput: {
                                                                        let lines_c = base_lines.clone();
                                                                        move |event| {
                                                                            let value = event.value();
                                                                            confirm_lines.set(payment_with_line(&lines_c, index, move |held| held.bank_version = value.clone()));
                                                                        }
                                                                    },
                                                                }
                                                            }
                                                        }
                                                    }
                                                    div { class: "ppl-form-actions",
                                                        button {
                                                            class: "ppl-btn",
                                                            disabled: confirming,
                                                            onclick: move |_| submit_confirm.call(()),
                                                            if confirming { "Confirming…" } else { "Confirm results" }
                                                        }
                                                    }
                                                    if !confirm_note.is_empty() {
                                                        p { class: "ppl-error", role: "alert", "{confirm_note}" }
                                                    }
                                                    if let Some(done) = &confirm_done {
                                                        p { class: "ppl-muted", aria_live: "polite", "Confirmed {done.confirmed}, failed {done.failed} — {done.status}. Reload to review remaining items." }
                                                    }
                                                    if let Some(error) = &confirm_call_error {
                                                        {fail_block(error, retry_confirm)}
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn mapping_field_label(field: &str) -> &'static str {
    match field {
        "chartId" => "Chart",
        "expenseAccountId" => "Expense account",
        "netPayableAccountId" => "Net payable account",
        "taxPayableAccountId" => "Tax payable account",
        "employerContributionAccountId" => "Employer contribution account",
        "employerExpenseAccountId" => "Employer expense account",
        "socialSecurityPayableAccountId" => "Social security payable account",
        "advanceReceivableAccountId" => "Advance receivable account",
        "benefitPayableAccountId" => "Benefit payable account",
        "otherDeductionPayableAccountId" => "Other deduction payable account",
        "serviceChargeExpenseAccountId" => "Service charge expense account",
        "overtimeExpenseAccountId" => "Overtime expense account",
        "bonusExpenseAccountId" => "Bonus expense account",
        _ => "Account",
    }
}

pub fn mapping_group<'a>(
    workspace: &'a MappingWorkspace,
    id: &str,
) -> Option<&'a crate::port::MappingGroup> {
    workspace.groups.iter().find(|group| group.id == id.trim())
}

pub fn mapping_chart<'a>(
    workspace: &'a MappingWorkspace,
    id: &str,
) -> Option<&'a crate::port::MappingChart> {
    workspace.charts.iter().find(|chart| chart.id == id.trim())
}

pub fn mapping_account_options(
    workspace: &MappingWorkspace,
    group_id: &str,
    chart_id: &str,
    field: &str,
) -> Vec<MappingAccount> {
    let Some(group) = mapping_group(workspace, group_id) else {
        return Vec::new();
    };
    let required = mapping_required_category(field);
    workspace
        .accounts
        .iter()
        .filter(|account| {
            account.chart_id == chart_id.trim()
                && account.category == required
                && account.currency == group.currency
        })
        .cloned()
        .collect()
}

pub fn can_save_mapping(workspace: &MappingWorkspace) -> bool {
    !workspace.groups.is_empty() && !workspace.charts.is_empty() && !workspace.accounts.is_empty()
}

pub fn payroll_mapping_row(row: &PayrollMappingRow, workspace: &MappingWorkspace) -> Row {
    let group = mapping_group(workspace, &row.pay_group_id)
        .map(|group| group.name.clone())
        .unwrap_or_else(|| row.pay_group_id.clone());
    let chart = mapping_chart(workspace, &row.chart_id)
        .map(|chart| chart.name.clone())
        .unwrap_or_else(|| row.chart_id.clone());
    Row {
        id: row.id.clone(),
        title: group,
        sub: join_bits(&[&chart, &row.status]),
        amount: format!("record v{}", row.version),
    }
}

pub fn payroll_mapping_rows(workspace: &MappingWorkspace) -> Vec<Row> {
    workspace
        .mappings
        .iter()
        .map(|row| payroll_mapping_row(row, workspace))
        .collect()
}

pub fn selected_payroll_mapping<'a>(
    workspace: &'a MappingWorkspace,
    id: &str,
) -> Option<&'a PayrollMappingRow> {
    workspace.mappings.iter().find(|row| row.id == id)
}

pub fn can_approve_payroll_mapping(row: &PayrollMappingRow) -> bool {
    row.status.trim() == "draft"
}

pub fn cost_assignment_row(row: &CostAssignmentRow) -> Row {
    let span = match &row.effective_to {
        Some(to) => format!("{} – {}", row.effective_from, to),
        None => row.effective_from.clone(),
    };
    Row {
        id: row.id.clone(),
        title: span,
        sub: join_bits(&[&row.evidence_status, &row.source]),
        amount: format!("record v{}", row.version),
    }
}

pub fn cost_assignment_rows(rows: &[CostAssignmentRow]) -> Vec<Row> {
    rows.iter().map(cost_assignment_row).collect()
}

pub fn selected_cost_assignment<'a>(
    rows: &'a [CostAssignmentRow],
    id: &str,
) -> Option<&'a CostAssignmentRow> {
    rows.iter().find(|row| row.id == id)
}

pub fn can_verify_cost_assignment(row: &CostAssignmentRow) -> bool {
    row.evidence_status.trim() == "legacy_unverified" && row.source.trim() == "migration"
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingSaveForm {
    pub pay_group_id: String,
    pub chart_id: String,
    pub expense_account_id: String,
    pub net_payable_account_id: String,
    pub optionals: Vec<String>,
}

impl MappingSaveForm {
    pub fn new() -> Self {
        Self {
            pay_group_id: String::new(),
            chart_id: String::new(),
            expense_account_id: String::new(),
            net_payable_account_id: String::new(),
            optionals: vec![String::new(); MAPPING_ACCOUNT_FIELDS.len() - 3],
        }
    }

    fn account_for(&self, field: &str) -> String {
        match field {
            "chartId" => self.chart_id.clone(),
            "expenseAccountId" => self.expense_account_id.clone(),
            "netPayableAccountId" => self.net_payable_account_id.clone(),
            _ => MAPPING_ACCOUNT_FIELDS[3..]
                .iter()
                .position(|seen| *seen == field)
                .and_then(|index| self.optionals.get(index))
                .cloned()
                .unwrap_or_default(),
        }
    }

    fn check_account(
        &self,
        workspace: &MappingWorkspace,
        field: &str,
        required: bool,
    ) -> Option<String> {
        let value = self.account_for(field);
        let value = value.trim();
        if value.is_empty() {
            if required {
                return Some(format!(
                    "Choose the {} for this mapping.",
                    mapping_field_label(field).to_lowercase()
                ));
            }
            return None;
        }
        let options = mapping_account_options(
            workspace,
            &self.pay_group_id,
            &self.chart_id,
            field,
        );
        if options.iter().any(|account| account.id == value) {
            None
        } else {
            Some(format!(
                "{} must point to an active {} account in the selected chart.",
                mapping_field_label(field),
                mapping_required_category(field)
            ))
        }
    }

    pub fn error(&self, workspace: &MappingWorkspace) -> Option<String> {
        let Some(group) = mapping_group(workspace, &self.pay_group_id) else {
            return Some("Choose a pay group.".to_owned());
        };
        let Some(chart) = mapping_chart(workspace, &self.chart_id) else {
            return Some("Choose a chart.".to_owned());
        };
        if chart.base_currency != group.currency {
            return Some("Payroll chart must use the pay-group currency.".to_owned());
        }
        for field in ["expenseAccountId", "netPayableAccountId"] {
            if let Some(message) = self.check_account(workspace, field, true) {
                return Some(message);
            }
        }
        for field in &MAPPING_ACCOUNT_FIELDS[3..] {
            if let Some(message) = self.check_account(workspace, field, false) {
                return Some(message);
            }
        }
        None
    }

    pub fn ok(&self, workspace: &MappingWorkspace) -> bool {
        if mapping_group(workspace, &self.pay_group_id).is_none()
            || mapping_chart(workspace, &self.chart_id).is_none()
        {
            return false;
        }
        self.error(workspace).is_none()
    }

    pub fn request(&self, workspace: &MappingWorkspace) -> Option<AccountMappingSave> {
        if !self.ok(workspace) {
            return None;
        }
        let mut accounts = vec![
            ("chartId".to_owned(), self.chart_id.trim().to_owned()),
            (
                "expenseAccountId".to_owned(),
                self.expense_account_id.trim().to_owned(),
            ),
            (
                "netPayableAccountId".to_owned(),
                self.net_payable_account_id.trim().to_owned(),
            ),
        ];
        for (index, field) in MAPPING_ACCOUNT_FIELDS[3..].iter().enumerate() {
            let value = self
                .optionals
                .get(index)
                .map(|value| value.trim().to_owned())
                .unwrap_or_default();
            if !value.is_empty() {
                accounts.push((field.to_string(), value));
            }
        }
        Some(AccountMappingSave {
            pay_group_id: self.pay_group_id.trim().to_owned(),
            accounts,
        })
    }
}

impl Default for MappingSaveForm {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingSaveDraft {
    pub req: AccountMappingSave,
    pub key: String,
}

pub fn plan_mapping_save(
    current: &Option<MappingSaveDraft>,
    form: &MappingSaveForm,
    workspace: &MappingWorkspace,
) -> Option<MappingSaveDraft> {
    let req = form.request(workspace)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-mapping-save")?;
    Some(MappingSaveDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MappingApproveForm {
    pub expected_version: String,
}

impl MappingApproveForm {
    pub fn error(&self, row: &PayrollMappingRow) -> Option<String> {
        if !can_approve_payroll_mapping(row) {
            return Some("Only a draft mapping can be approved.".to_owned());
        }
        match self.expected_version.trim().parse::<i64>() {
            Ok(value) if value == row.version => None,
            _ => Some("Refresh this mapping before approval.".to_owned()),
        }
    }

    pub fn ok(&self, row: &PayrollMappingRow) -> bool {
        self.error(row).is_none()
    }

    pub fn request(&self, row: &PayrollMappingRow) -> Option<AccountMappingApprove> {
        if !self.ok(row) {
            return None;
        }
        Some(AccountMappingApprove {
            id: row.id.clone(),
            expected_version: row.version,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingApproveDraft {
    pub req: AccountMappingApprove,
    pub key: String,
}

pub fn plan_mapping_approve(
    current: &Option<MappingApproveDraft>,
    row: &PayrollMappingRow,
    form: &MappingApproveForm,
) -> Option<MappingApproveDraft> {
    let req = form.request(row)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-mapping-approve")?;
    Some(MappingApproveDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CostVerifyForm {
    pub evidence_ref: String,
}

impl CostVerifyForm {
    pub fn error(&self, row: &CostAssignmentRow) -> Option<String> {
        if !can_verify_cost_assignment(row) {
            return Some("Only an unchanged imported interval can be verified here.".to_owned());
        }
        if !(8..=500).contains(&self.evidence_ref.trim().chars().count()) {
            return Some("Evidence reference must be between 8 and 500 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self, row: &CostAssignmentRow) -> bool {
        self.error(row).is_none()
    }

    pub fn request(&self, row: &CostAssignmentRow) -> Option<CostAssignmentVerify> {
        if !self.ok(row) {
            return None;
        }
        Some(CostAssignmentVerify {
            id: row.id.clone(),
            expected_version: row.version,
            evidence_ref: self.evidence_ref.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostVerifyDraft {
    pub req: CostAssignmentVerify,
    pub key: String,
}

pub fn plan_cost_assignment_verify(
    current: &Option<CostVerifyDraft>,
    row: &CostAssignmentRow,
    form: &CostVerifyForm,
) -> Option<CostVerifyDraft> {
    let req = form.request(row)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-cost-verify")?;
    Some(CostVerifyDraft { req, key })
}

fn mapping_account_label(account: &MappingAccount) -> String {
    format!("{} · {}", account.code, account.name)
}

fn payroll_mapping_detail(row: &PayrollMappingRow, workspace: &MappingWorkspace) -> Element {
    let group = mapping_group(workspace, &row.pay_group_id)
        .map(|group| group.name.clone())
        .unwrap_or_else(|| row.pay_group_id.clone());
    let chart = mapping_chart(workspace, &row.chart_id)
        .map(|chart| chart.name.clone())
        .unwrap_or_else(|| row.chart_id.clone());
    let approved_by = row.approved_by.clone().unwrap_or_default();
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Pay group" } dd { "{group}" } }
            div { class: "ppl-field", dt { "Chart" } dd { "{chart}" } }
            div { class: "ppl-field", dt { "Status" } dd { "{row.status} · record v{row.version}" } }
            div { class: "ppl-field", dt { "Created by" } dd { "{row.created_by}" } }
            if !approved_by.is_empty() {
                div { class: "ppl-field", dt { "Approved by" } dd { "{approved_by}" } }
            }
        }
        p { class: "ppl-muted", "A different Finance approver must approve this mapping." }
    }
}

fn cost_assignment_detail(row: &CostAssignmentRow) -> Element {
    let branch = row.branch_id.clone().unwrap_or_default();
    let department = row.department_id.clone().unwrap_or_default();
    let evidence = row.evidence_ref.clone().unwrap_or_default();
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Effective" } dd { "{row.effective_from}" } }
            div { class: "ppl-field", dt { "Evidence" } dd { "{row.evidence_status} · {row.source} · record v{row.version}" } }
            if !branch.is_empty() {
                div { class: "ppl-field", dt { "Branch" } dd { "{branch}" } }
            }
            if !department.is_empty() {
                div { class: "ppl-field", dt { "Department" } dd { "{department}" } }
            }
            if !evidence.is_empty() {
                div { class: "ppl-field", dt { "Evidence reference" } dd { "{evidence}" } }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PayrollMappings(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let ws_res = use_resource(move || {
        let p = first.clone();
        async move { p.get_mapping_workspace().await }
    });
    let mut save_held = use_signal(|| None::<MappingSaveDraft>);
    let mut save_error = use_signal(String::new);
    let mut group_text = use_signal(String::new);
    let mut chart_text = use_signal(String::new);
    let mut expense_text = use_signal(String::new);
    let mut netpay_text = use_signal(String::new);
    let mut opt_texts = use_signal(|| vec![String::new(); MAPPING_ACCOUNT_FIELDS.len() - 3]);
    let second = port.clone();
    let save_res = use_resource(move || {
        let p = second.clone();
        async move {
            match save_held.read().clone() {
                Some(draft) => {
                    let result = p.save_account_mapping(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut selected_mapping = use_signal(String::new);
    let mut approve_held = use_signal(|| None::<MappingApproveDraft>);
    let mut approve_error = use_signal(String::new);
    let mut approve_version = use_signal(String::new);
    let third = port.clone();
    let approve_res = use_resource(move || {
        let p = third.clone();
        async move {
            match approve_held.read().clone() {
                Some(draft) => {
                    let result = p.approve_account_mapping(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let mut cost_text = use_signal(String::new);
    let mut cost_asked = use_signal(|| None::<String>);
    let fourth = port.clone();
    let cost_res = use_resource(move || {
        let p = fourth.clone();
        async move {
            match cost_asked.read().clone() {
                Some(id) => {
                    let result = p.list_cost_assignments(&id).await;
                    Some((id, result))
                }
                None => None,
            }
        }
    });
    let mut selected_cost = use_signal(String::new);
    let mut verify_held = use_signal(|| None::<CostVerifyDraft>);
    let mut verify_error = use_signal(String::new);
    let mut evidence_text = use_signal(String::new);
    let fifth = port.clone();
    let verify_res = use_resource(move || {
        let p = fifth.clone();
        async move {
            match verify_held.read().clone() {
                Some(draft) => {
                    let result = p.verify_cost_assignment(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = ws_res.read();
    let ws_now = match view((*got).as_ref()) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let save_held_now = save_held.read().clone();
    let save_paired = (*save_res.read()).clone().flatten();
    let save_result = match (&save_paired, &save_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let save_busy = save_held_now.is_some() && save_result.is_none();
    let save_done = match &save_result {
        Some(Ok(done)) => Some(format!(
            "Draft mapping saved · {} · {} · {} · record v{}",
            done.id, done.pay_group_id, done.status, done.version
        )),
        _ => None,
    };
    let save_call_error = match &save_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let approve_held_now = approve_held.read().clone();
    let approve_paired = (*approve_res.read()).clone().flatten();
    let approve_result = match (&approve_paired, &approve_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let approve_busy = approve_held_now.is_some() && approve_result.is_none();
    let approve_done = match &approve_result {
        Some(Ok(done)) => Some(format!(
            "Mapping approved · {} · {} · record v{}",
            done.id, done.status, done.version
        )),
        _ => None,
    };
    let approve_call_error = match &approve_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let verify_held_now = verify_held.read().clone();
    let verify_paired = (*verify_res.read()).clone().flatten();
    let verify_result = match (&verify_paired, &verify_held_now) {
        (Some((draft, result)), Some(held)) if draft == held => Some(result.clone()),
        _ => None,
    };
    let verify_busy = verify_held_now.is_some() && verify_result.is_none();
    let verify_done = match &verify_result {
        Some(Ok(done)) => Some(format!(
            "Cost assignment verified · {} · {} · record v{}",
            done.id, done.status, done.version
        )),
        _ => None,
    };
    let verify_call_error = match &verify_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let cost_asked_now = cost_asked.read().clone();
    let cost_paired = (*cost_res.read()).clone().flatten();
    let cost_result = match (&cost_paired, &cost_asked_now) {
        (Some((id, result)), Some(asked)) if id == asked => Some(result.clone()),
        _ => None,
    };
    let cost_busy = cost_asked_now.is_some() && cost_result.is_none();
    let cost_rows_now = match &cost_result {
        Some(Ok(rows)) => Some(rows.clone()),
        _ => None,
    };
    let cost_call_error = match &cost_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };

    let save_form_now = MappingSaveForm {
        pay_group_id: group_text.read().clone(),
        chart_id: chart_text.read().clone(),
        expense_account_id: expense_text.read().clone(),
        net_payable_account_id: netpay_text.read().clone(),
        optionals: opt_texts.read().clone(),
    };
    let selected_mapping_text = selected_mapping.read().clone();
    let selected_row = ws_now
        .as_ref()
        .and_then(|workspace| selected_payroll_mapping(workspace, &selected_mapping_text))
        .cloned();
    let selected_cost_text = selected_cost.read().clone();
    let selected_cost_row = cost_rows_now
        .as_ref()
        .and_then(|rows| selected_cost_assignment(rows, &selected_cost_text))
        .cloned();
    let retry_ws = Callback::new(move |_: ()| {
        let mut r = ws_res;
        r.restart();
    });
    let submit_save = {
        let ws_snap = ws_now.clone();
        let sent_res = save_res;
        Callback::new(move |_: ()| {
            if save_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            save_error.set(String::new());
            let Some(workspace) = ws_snap.clone() else {
                return;
            };
            let form = MappingSaveForm {
                pay_group_id: group_text.read().clone(),
                chart_id: chart_text.read().clone(),
                expense_account_id: expense_text.read().clone(),
                net_payable_account_id: netpay_text.read().clone(),
                optionals: opt_texts.read().clone(),
            };
            let held_now = save_held.read().clone();
            match plan_mapping_save(&held_now, &form, &workspace) {
                Some(draft) => {
                    save_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    save_error.set(
                        form.error(&workspace)
                            .unwrap_or_else(|| "Review this mapping and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_approve = {
        let row_snap = selected_row.clone();
        let sent_res = approve_res;
        Callback::new(move |_: ()| {
            if approve_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            approve_error.set(String::new());
            let Some(row) = row_snap.clone() else {
                return;
            };
            let form = MappingApproveForm {
                expected_version: approve_version.read().clone(),
            };
            let held_now = approve_held.read().clone();
            match plan_mapping_approve(&held_now, &row, &form) {
                Some(draft) => {
                    approve_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    approve_error.set(
                        form.error(&row)
                            .unwrap_or_else(|| "Review this mapping and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_verify = {
        let row_snap = selected_cost_row.clone();
        let sent_res = verify_res;
        Callback::new(move |_: ()| {
            if verify_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            verify_error.set(String::new());
            let Some(row) = row_snap.clone() else {
                return;
            };
            let form = CostVerifyForm {
                evidence_ref: evidence_text.read().clone(),
            };
            let held_now = verify_held.read().clone();
            match plan_cost_assignment_verify(&held_now, &row, &form) {
                Some(draft) => {
                    verify_held.set(Some(draft));
                    let mut r = sent_res;
                    r.restart();
                }
                None => {
                    verify_error.set(
                        form.error(&row)
                            .unwrap_or_else(|| "Review this verification and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let load_cost = {
        let sent_res = cost_res;
        Callback::new(move |_: ()| {
            let id = cost_text.read().trim().to_owned();
            if id.is_empty() {
                return;
            }
            cost_asked.set(Some(id));
            selected_cost.set(String::new());
            let mut r = sent_res;
            r.restart();
        })
    };
    let open_mapping = {
        let ws_snap = ws_now.clone();
        Callback::new(move |id: String| {
            selected_mapping.set(id.clone());
            approve_error.set(String::new());
            if let Some(workspace) = ws_snap.as_ref() {
                if let Some(row) = selected_payroll_mapping(workspace, &id) {
                    approve_version.set(row.version.to_string());
                }
            }
        })
    };
    let open_cost = Callback::new(move |id: String| {
        selected_cost.set(id);
        verify_error.set(String::new());
    });
    let group_now = group_text.read().clone();
    let chart_now = chart_text.read().clone();
    let expense_now = expense_text.read().clone();
    let netpay_now = netpay_text.read().clone();
    let opt_now = opt_texts.read().clone();
    let approve_version_now = approve_version.read().clone();
    let cost_text_now = cost_text.read().clone();
    let evidence_now = evidence_text.read().clone();
    let save_error_now = save_error.read().clone();
    let approve_error_now = approve_error.read().clone();
    let verify_error_now = verify_error.read().clone();

    let group_options: Vec<(String, String)> = ws_now
        .as_ref()
        .map(|workspace| {
            workspace
                .groups
                .iter()
                .map(|group| (group.id.clone(), format!("{} · {}", group.name, group.currency)))
                .collect()
        })
        .unwrap_or_default();
    let chart_options: Vec<(String, String)> = ws_now
        .as_ref()
        .map(|workspace| {
            workspace
                .charts
                .iter()
                .map(|chart| {
                    (
                        chart.id.clone(),
                        format!("{} · {}", chart.name, chart.base_currency),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let account_option_list = |field: &str| -> Vec<(String, String)> {
        ws_now
            .as_ref()
            .map(|workspace| {
                mapping_account_options(workspace, &group_now, &chart_now, field)
                    .iter()
                    .map(|account| (account.id.clone(), mapping_account_label(account)))
                    .collect()
            })
            .unwrap_or_default()
    };
    let expense_options = account_option_list("expenseAccountId");
    let netpay_options = account_option_list("netPayableAccountId");
    let optional_fields: Vec<(usize, &'static str, Vec<(String, String)>)> =
        MAPPING_ACCOUNT_FIELDS[3..]
            .iter()
            .enumerate()
            .map(|(index, field)| (index, *field, account_option_list(field)))
            .collect();
    let clear_accounts = Callback::new(move |_: ()| {
        expense_text.set(String::new());
        netpay_text.set(String::new());
        opt_texts.set((0..MAPPING_ACCOUNT_FIELDS.len() - 3).map(|_| String::new()).collect());
    });
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Payroll account mappings", &holding_slug)}
            section { class: "ppl-card", aria_label: "Payroll account mappings",
                h2 { class: "ppl-h2", "Payroll account mappings" }
                p { class: "ppl-muted", "Map each pay group to its finance ledger accounts, approve the mapping with a second Finance approver, and verify imported cost assignments. Saving and approval need company Finance access; verification needs company Payroll access." }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading payroll account mappings…" } },
                    View::Fail(error) => fail_block(error, retry_ws),
                    View::Ready(_) => rsx! {
                        if let Some(workspace) = &ws_now {
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    onclick: move |_| retry_ws.call(()),
                                    "Reload mappings"
                                }
                            }
                            h3 { class: "ppl-h2", "Save a mapping" }
                            if !can_save_mapping(workspace) {
                                p { class: "ppl-muted", "No active pay group, chart and account set is available to map." }
                            } else {
                                div { class: "ppl-filters",
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-map-group", "Pay group" }
                                        select {
                                            id: "ppl-map-group",
                                            class: "ppl-input",
                                            value: "{group_now}",
                                            onchange: move |event| {
                                                group_text.set(event.value());
                                                clear_accounts.call(());
                                            },
                                            option { value: "", "Choose a pay group" }
                                            for (value, label) in group_options.clone() {
                                                option { key: "{value}", value: "{value}", "{label}" }
                                            }
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-map-chart", "Chart" }
                                        select {
                                            id: "ppl-map-chart",
                                            class: "ppl-input",
                                            value: "{chart_now}",
                                            onchange: move |event| {
                                                chart_text.set(event.value());
                                                clear_accounts.call(());
                                            },
                                            option { value: "", "Choose a chart" }
                                            for (value, label) in chart_options.clone() {
                                                option { key: "{value}", value: "{value}", "{label}" }
                                            }
                                        }
                                    }
                                }
                                div { class: "ppl-filters",
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-map-expense", "Expense account" }
                                        select {
                                            id: "ppl-map-expense",
                                            class: "ppl-input",
                                            value: "{expense_now}",
                                            onchange: move |event| expense_text.set(event.value()),
                                            option { value: "", "Choose an expense account" }
                                            for (value, label) in expense_options.clone() {
                                                option { key: "{value}", value: "{value}", "{label}" }
                                            }
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-map-netpay", "Net payable account" }
                                        select {
                                            id: "ppl-map-netpay",
                                            class: "ppl-input",
                                            value: "{netpay_now}",
                                            onchange: move |event| netpay_text.set(event.value()),
                                            option { value: "", "Choose a net payable account" }
                                            for (value, label) in netpay_options.clone() {
                                                option { key: "{value}", value: "{value}", "{label}" }
                                            }
                                        }
                                    }
                                }
                                div { class: "ppl-filters",
                                    for (index, field, options) in optional_fields.clone() {
                                        div { class: "ppl-filter", key: "{field}",
                                            label { class: "ppl-label", r#for: "ppl-map-opt-{index}", "{mapping_field_label(field)}" }
                                            select {
                                                id: "ppl-map-opt-{index}",
                                                class: "ppl-input",
                                                value: "{opt_now.get(index).cloned().unwrap_or_default()}",
                                                onchange: move |event| {
                                                    let mut values = opt_texts.read().clone();
                                                    if let Some(slot) = values.get_mut(index) {
                                                        *slot = event.value();
                                                    }
                                                    opt_texts.set(values);
                                                },
                                                option { value: "", "Not mapped" }
                                                for (value, label) in options.clone() {
                                                    option { key: "{value}", value: "{value}", "{label}" }
                                                }
                                            }
                                        }
                                    }
                                }
                                div { class: "ppl-form-actions",
                                    button {
                                        class: "ppl-btn",
                                        disabled: save_busy || !save_form_now.ok(workspace),
                                        onclick: move |_| submit_save.call(()),
                                        if save_busy { "Saving…" } else { "Save draft mapping" }
                                    }
                                }
                                if !save_error_now.is_empty() {
                                    p { class: "ppl-error", role: "alert", "{save_error_now}" }
                                }
                                if let Some(done) = &save_done {
                                    p { class: "ppl-muted", aria_live: "polite", "{done} Reload mappings to approve it." }
                                }
                                if let Some(message) = &save_call_error {
                                    p { class: "ppl-error", role: "alert", "{message}" }
                                }
                            }
                            h3 { class: "ppl-h2", "Existing mappings" }
                            if workspace.mappings.is_empty() {
                                p { class: "ppl-muted", "No payroll account mappings yet." }
                            } else {
                                div { class: "ppl-rows",
                                    for row in payroll_mapping_rows(workspace) {
                                        button {
                                            key: "{row.id}",
                                            class: if selected_mapping_text == row.id { "ppl-row ppl-row-active" } else { "ppl-row" },
                                            aria_pressed: if selected_mapping_text == row.id { "true" } else { "false" },
                                            onclick: move |_| open_mapping.call(row.id.clone()),
                                            span {
                                                span { class: "ppl-row-title", "{row.title}" }
                                                span { class: "ppl-row-sub", "{row.sub}" }
                                            }
                                            span { class: "ppl-row-amount", "{row.amount}" }
                                        }
                                    }
                                }
                            }
                            if let Some(row) = &selected_row {
                                {payroll_mapping_detail(row, workspace)}
                                if can_approve_payroll_mapping(row) {
                                    div { class: "ppl-filters",
                                        div { class: "ppl-filter",
                                            label { class: "ppl-label", r#for: "ppl-approve-version", "Record version" }
                                            input {
                                                id: "ppl-approve-version",
                                                class: "ppl-input",
                                                r#type: "text",
                                                value: "{approve_version_now}",
                                                oninput: move |event| approve_version.set(event.value()),
                                            }
                                        }
                                    }
                                    div { class: "ppl-form-actions",
                                        button {
                                            class: "ppl-btn",
                                            disabled: approve_busy,
                                            onclick: move |_| submit_approve.call(()),
                                            if approve_busy { "Approving…" } else { "Approve mapping" }
                                        }
                                    }
                                } else {
                                    p { class: "ppl-muted", "This mapping is already approved." }
                                }
                                if !approve_error_now.is_empty() {
                                    p { class: "ppl-error", role: "alert", "{approve_error_now}" }
                                }
                                if let Some(done) = &approve_done {
                                    p { class: "ppl-muted", aria_live: "polite", "{done} Reload mappings to refresh its status." }
                                }
                                if let Some(message) = &approve_call_error {
                                    p { class: "ppl-error", role: "alert", "{message}" }
                                }
                            }
                            h3 { class: "ppl-h2", "Cost assignments" }
                            p { class: "ppl-muted", "Load the dated cost assignments for one engagement, then verify an unchanged imported interval with its evidence reference." }
                            div { class: "ppl-filters",
                                div { class: "ppl-filter",
                                    label { class: "ppl-label", r#for: "ppl-cost-engagement", "Engagement ID" }
                                    input {
                                        id: "ppl-cost-engagement",
                                        class: "ppl-input",
                                        r#type: "text",
                                        placeholder: "Engagement reference",
                                        value: "{cost_text_now}",
                                        oninput: move |event| cost_text.set(event.value()),
                                    }
                                }
                            }
                            div { class: "ppl-form-actions",
                                button {
                                    class: "ppl-btn ppl-btn-ghost",
                                    disabled: cost_busy || cost_text_now.trim().is_empty(),
                                    onclick: move |_| load_cost.call(()),
                                    if cost_busy { "Loading…" } else { "Load cost assignments" }
                                }
                            }
                            if let Some(message) = &cost_call_error {
                                p { class: "ppl-error", role: "alert", "{message}" }
                            }
                            if let Some(rows) = &cost_rows_now {
                                if rows.is_empty() {
                                    p { class: "ppl-muted", "No cost assignments for this engagement." }
                                } else {
                                    div { class: "ppl-rows",
                                        for row in cost_assignment_rows(rows) {
                                            button {
                                                key: "{row.id}",
                                                class: if selected_cost_text == row.id { "ppl-row ppl-row-active" } else { "ppl-row" },
                                                aria_pressed: if selected_cost_text == row.id { "true" } else { "false" },
                                                onclick: move |_| open_cost.call(row.id.clone()),
                                                span {
                                                    span { class: "ppl-row-title", "{row.title}" }
                                                    span { class: "ppl-row-sub", "{row.sub}" }
                                                }
                                                span { class: "ppl-row-amount", "{row.amount}" }
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(row) = &selected_cost_row {
                                {cost_assignment_detail(row)}
                                if can_verify_cost_assignment(row) {
                                    div { class: "ppl-filters",
                                        div { class: "ppl-filter",
                                            label { class: "ppl-label", r#for: "ppl-cost-evidence", "Evidence reference" }
                                            input {
                                                id: "ppl-cost-evidence",
                                                class: "ppl-input",
                                                r#type: "text",
                                                placeholder: "Evidence reference from the source review",
                                                value: "{evidence_now}",
                                                oninput: move |event| evidence_text.set(event.value()),
                                            }
                                        }
                                    }
                                    div { class: "ppl-form-actions",
                                        button {
                                            class: "ppl-btn",
                                            disabled: verify_busy,
                                            onclick: move |_| submit_verify.call(()),
                                            if verify_busy { "Verifying…" } else { "Verify cost assignment" }
                                        }
                                    }
                                } else {
                                    p { class: "ppl-muted", "Only an unchanged imported interval can be verified here." }
                                }
                                if !verify_error_now.is_empty() {
                                    p { class: "ppl-error", role: "alert", "{verify_error_now}" }
                                }
                                if let Some(done) = &verify_done {
                                    p { class: "ppl-muted", aria_live: "polite", "{done} Load the assignments again to refresh." }
                                }
                                if let Some(message) = &verify_call_error {
                                    p { class: "ppl-error", role: "alert", "{message}" }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod payment_tests {
    use super::*;

    fn batch(status: &str, version: i64, created_by: &str, retry_by: Option<&str>) -> PaymentBatch {
        PaymentBatch {
            id: "batch-1".to_owned(),
            source_type: "payroll".to_owned(),
            source_id: "run-1".to_owned(),
            currency: "THB".to_owned(),
            status: status.to_owned(),
            format_code: "generic-csv".to_owned(),
            file_key: None,
            file_checksum: None,
            total_minor: 150000,
            version,
            created_by: created_by.to_owned(),
            approved_by: None,
            exported_at: None,
            bank_account_id: Some("bank-1".to_owned()),
            retry_requested_by: retry_by.map(str::to_owned),
        }
    }

    fn item(reference: &str, status: &str, amount: i64) -> PaymentItem {
        PaymentItem {
            id: format!("item-{reference}"),
            batch_id: "batch-1".to_owned(),
            engagement_id: Some("eng-1".to_owned()),
            person_id: Some("person-1".to_owned()),
            reference: reference.to_owned(),
            payee_name: "Ada Lovelace".to_owned(),
            amount_minor: amount,
            currency: "THB".to_owned(),
            status: status.to_owned(),
            confirmation_ref: None,
            settled_at: None,
        }
    }

    fn view(batch: Option<PaymentBatch>, items: Vec<PaymentItem>) -> PaymentBatchView {
        PaymentBatchView {
            run_id: "run-1".to_owned(),
            run_state: "posted".to_owned(),
            batch,
            items,
            actor_id: "user-2".to_owned(),
            permissions: vec![
                "payroll.payment.prepare".to_owned(),
                "payroll.payment.execute".to_owned(),
                "payroll.payment.read".to_owned(),
                "finance.pay".to_owned(),
            ],
            branch_id: None,
            department_id: None,
        }
    }

    fn sample_items(status_a: &str, status_b: &str) -> Vec<PaymentItem> {
        vec![
            item("PAY-run-1-item-1", status_a, 100000),
            item("PAY-run-1-item-2", status_b, 50000),
        ]
    }

    #[test]
    fn payment_gate_matrix_matches_server() {
        let empty = view(None, Vec::new());
        assert!(can_prepare_payment(&empty));
        assert!(!can_approve_payment(&empty));

        let mut unposted = view(None, Vec::new());
        unposted.run_state = "approved".to_owned();
        assert!(!can_prepare_payment(&unposted));

        let mut scoped = view(None, Vec::new());
        scoped.branch_id = Some("branch-1".to_owned());
        assert!(!can_prepare_payment(&scoped));

        let mut no_perm = view(None, Vec::new());
        no_perm.permissions.retain(|held| held != "payroll.payment.prepare");
        assert!(!can_prepare_payment(&no_perm));

        let draft = view(
            Some(batch("draft", 1, "user-1", None)),
            sample_items("outstanding", "outstanding"),
        );
        assert!(can_approve_payment(&draft));
        assert!(!can_prepare_payment(&draft));
        assert!(!can_export_payment(&draft));
        assert!(!can_confirm_payment(&draft));
        assert!(!can_download_payment_file(&draft));

        let own = view(
            Some(batch("draft", 1, "user-2", None)),
            sample_items("outstanding", "outstanding"),
        );
        assert!(!can_approve_payment(&own));

        let retry_owned = view(
            Some(batch("draft", 2, "user-1", Some("user-2"))),
            sample_items("failed", "settled"),
        );
        assert!(!can_approve_payment(&retry_owned));
        assert_eq!(payment_creator(retry_owned.batch.as_ref().unwrap()), "user-2");

        let approved = view(
            Some(batch("approved", 2, "user-1", None)),
            sample_items("outstanding", "outstanding"),
        );
        assert!(can_export_payment(&approved));
        assert!(!can_approve_payment(&approved));

        let exported = view(
            Some(batch("exported", 3, "user-1", None)),
            sample_items("outstanding", "outstanding"),
        );
        assert!(can_confirm_payment(&exported));
        assert!(can_download_payment_file(&exported));
        assert!(!can_retry_payment(&exported));

        let partial = view(
            Some(batch("partially_settled", 4, "user-1", None)),
            sample_items("settled", "failed"),
        );
        assert!(can_retry_payment(&partial));
        assert_eq!(payment_failed_count(&partial), 1);
        assert_eq!(payment_outstanding(&partial).len(), 1);

        let settled = view(
            Some(batch("settled", 5, "user-1", None)),
            sample_items("settled", "settled"),
        );
        assert!(!can_confirm_payment(&settled));
        assert!(can_download_payment_file(&settled));

        let mut no_reader = exported.clone();
        no_reader.permissions.retain(|held| held != "payroll.payment.read");
        assert!(!can_download_payment_file(&no_reader));
    }

    #[test]
    fn payment_rows_and_total_text() {
        let draft = view(
            Some(batch("draft", 1, "user-1", None)),
            sample_items("outstanding", "failed"),
        );
        let rows = payment_item_rows(&draft.items);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "Ada Lovelace");
        assert!(rows[0].sub.contains("outstanding"));
        assert_eq!(rows[0].amount, "1,000.00 THB");
        assert_eq!(payment_item_row(&draft.items[1]).amount, "500.00 THB");
    }

    #[test]
    fn payment_create_plan_gates_and_key_replay() {
        let empty = view(None, Vec::new());
        let form = PaymentCreateForm {
            format_code: "generic-csv".to_owned(),
            bank_account_id: "bank-1".to_owned(),
        };
        let first = plan_payment_create(&None, &empty, &form).expect("create plan");
        assert_eq!(first.req.source_type, "payroll");
        assert_eq!(first.req.source_id, "run-1");
        assert_eq!(first.req.bank_account_id.as_deref(), Some("bank-1"));
        assert!(key_ok(&first.key));

        let replay = plan_payment_create(&Some(first.clone()), &empty, &form).expect("replay");
        assert_eq!(replay, first);

        let changed = PaymentCreateForm {
            bank_account_id: "bank-9".to_owned(),
            ..form.clone()
        };
        let reminted = plan_payment_create(&Some(first.clone()), &empty, &changed).expect("remint");
        assert_ne!(reminted.key, first.key);

        let bare = PaymentCreateForm {
            format_code: "iso20022".to_owned(),
            bank_account_id: "  ".to_owned(),
        };
        let bare_plan = plan_payment_create(&None, &empty, &bare).expect("bare plan");
        assert!(bare_plan.req.bank_account_id.is_none());

        let bad_format = PaymentCreateForm {
            format_code: "edi".to_owned(),
            bank_account_id: String::new(),
        };
        assert!(plan_payment_create(&None, &empty, &bad_format).is_none());

        let bad_bank = PaymentCreateForm {
            format_code: "generic-csv".to_owned(),
            bank_account_id: "not a bank".to_owned(),
        };
        assert!(plan_payment_create(&None, &empty, &bad_bank).is_none());

        let drafted = view(
            Some(batch("draft", 1, "user-1", None)),
            sample_items("outstanding", "outstanding"),
        );
        assert!(plan_payment_create(&None, &drafted, &form).is_none());
    }

    #[test]
    fn payment_command_plans_and_key_replay() {
        let draft = view(
            Some(batch("draft", 1, "user-1", None)),
            sample_items("outstanding", "outstanding"),
        );
        let approve = plan_payment_approve(&None, &draft).expect("approve plan");
        assert_eq!(approve.req.expected_version, 1);
        let replay = plan_payment_approve(&Some(approve.clone()), &draft).expect("approve replay");
        assert_eq!(replay, approve);
        assert!(plan_payment_export(&None, &draft).is_none());

        let approved = view(
            Some(batch("approved", 2, "user-1", None)),
            sample_items("outstanding", "outstanding"),
        );
        let export = plan_payment_export(&None, &approved).expect("export plan");
        assert_eq!(export.req.id, "batch-1");
        assert!(key_ok(&export.key));

        let partial = view(
            Some(batch("partially_settled", 4, "user-1", None)),
            sample_items("failed", "failed"),
        );
        let retry = plan_payment_retry(&None, &partial).expect("retry plan");
        assert_eq!(retry.req.expected_version, 4);

        let no_failed = view(
            Some(batch("partially_settled", 4, "user-1", None)),
            sample_items("settled", "outstanding"),
        );
        assert!(plan_payment_retry(&None, &no_failed).is_none());
    }

    #[test]
    fn payment_confirm_plan_gates_and_key_replay() {
        let exported = view(
            Some(batch("exported", 3, "user-1", None)),
            sample_items("outstanding", "outstanding"),
        );
        let defaults = payment_confirm_lines(&exported);
        assert_eq!(defaults.len(), 2);
        assert!(plan_payment_confirm(&None, &exported, &defaults).is_none());

        let ready = vec![
            PaymentConfirmLine {
                reference: "PAY-run-1-item-1".to_owned(),
                status: "confirmed".to_owned(),
                confirmation_ref: "bank-ref-1".to_owned(),
                bank_transaction_id: "btx-1".to_owned(),
                bank_version: "2".to_owned(),
            },
            PaymentConfirmLine {
                reference: "PAY-run-1-item-2".to_owned(),
                status: "failed".to_owned(),
                confirmation_ref: String::new(),
                bank_transaction_id: String::new(),
                bank_version: String::new(),
            },
        ];
        let first = plan_payment_confirm(&None, &exported, &ready).expect("confirm plan");
        assert_eq!(first.req.rows.len(), 2);
        assert_eq!(first.req.rows[0].bank_version, Some(2));
        assert!(first.req.rows[1].confirmation_ref.is_none());
        let replay = plan_payment_confirm(&Some(first.clone()), &exported, &ready).expect("replay");
        assert_eq!(replay, first);

        let mut changed = ready.clone();
        changed[0].bank_version = "3".to_owned();
        let reminted = plan_payment_confirm(&Some(first.clone()), &exported, &changed).expect("remint");
        assert_ne!(reminted.key, first.key);

        let mut failed_with_bank = ready.clone();
        failed_with_bank[1].bank_transaction_id = "btx-9".to_owned();
        assert!(plan_payment_confirm(&None, &exported, &failed_with_bank).is_none());

        let partial_lines = ready[..1].to_vec();
        assert!(plan_payment_confirm(&None, &exported, &partial_lines).is_none());

        let mut bad_version = ready.clone();
        bad_version[0].bank_version = "0".to_owned();
        assert!(plan_payment_confirm(&None, &exported, &bad_version).is_none());
    }
}

#[cfg(test)]
mod thai_tests {
    use super::*;

    fn thai_configuration() -> ThaiConfiguration {
        ThaiConfiguration {
            profiles: vec![
                ThaiProfileRow {
                    id: "profile-1".to_owned(),
                    engagement_id: "eng-1".to_owned(),
                    tax_year: 2026,
                    effective_from: "2026-01-01".to_owned(),
                    effective_to: "2026-12-31".to_owned(),
                    status: "draft".to_owned(),
                    version: 1,
                    created_by: "user-1".to_owned(),
                },
                ThaiProfileRow {
                    id: "profile-2".to_owned(),
                    engagement_id: "eng-2".to_owned(),
                    tax_year: 2026,
                    effective_from: "2026-01-01".to_owned(),
                    effective_to: "2026-12-31".to_owned(),
                    status: "approved".to_owned(),
                    version: 3,
                    created_by: "user-2".to_owned(),
                },
            ],
            employees: vec![
                ThaiEmployeeRow {
                    id: "eng-1".to_owned(),
                    version: 4,
                    status: "active".to_owned(),
                    legal_name: "Ada Lovelace".to_owned(),
                },
                ThaiEmployeeRow {
                    id: "eng-2".to_owned(),
                    version: 2,
                    status: "active".to_owned(),
                    legal_name: "Grace Hopper".to_owned(),
                },
            ],
        }
    }

    fn thai_create_form() -> ThaiProfileCreateForm {
        ThaiProfileCreateForm {
            engagement_id: "eng-1".to_owned(),
            tax_year: "2026".to_owned(),
            effective_from: "2026-01-01".to_owned(),
            effective_to: "2026-12-31".to_owned(),
            verified_annual_deductions_minor: "6000000".to_owned(),
            scheduled_pays_in_year: "12".to_owned(),
            social_security_eligible: "yes".to_owned(),
            social_security_exemption_evidence: String::new(),
            opening_through_date: "2025-12-31".to_owned(),
            opening_taxable_minor: "12000000".to_owned(),
            opening_irregular_minor: "0".to_owned(),
            opening_withheld_minor: "500000".to_owned(),
            prior_income_complete: "yes".to_owned(),
            evidence_ref: "rd-filing-ref-1".to_owned(),
        }
    }

    #[test]
    fn thai_create_form_gates_match_server() {
        let configuration = thai_configuration();
        let form = thai_create_form();
        assert!(form.error(&configuration).is_none());
        let req = form.request(&configuration).expect("valid request");
        assert_eq!(req.engagement_id, "eng-1");
        assert_eq!(req.expected_engagement_version, 4);
        assert_eq!(req.verified_annual_deductions_minor, 6_000_000);
        assert_eq!(req.social_security_exemption_evidence, None);
        assert_eq!(req.evidence_ref, "rd-filing-ref-1");

        let mut unlisted = thai_create_form();
        unlisted.engagement_id = "eng-9".to_owned();
        assert!(unlisted.error(&configuration).is_some());

        let mut bad_year = thai_create_form();
        bad_year.tax_year = "1999".to_owned();
        assert!(bad_year.error(&configuration).is_some());

        let mut bad_date = thai_create_form();
        bad_date.effective_from = "2026-02-30".to_owned();
        assert!(bad_date.error(&configuration).is_some());

        for scheduled in ["0", "13", "monthly"] {
            let mut form = thai_create_form();
            form.scheduled_pays_in_year = scheduled.to_owned();
            assert!(form.error(&configuration).is_some(), "{scheduled}");
        }
        for amount in ["12.5", "-1", "9007199254740992", ""] {
            let mut form = thai_create_form();
            form.opening_withheld_minor = amount.to_owned();
            assert!(form.error(&configuration).is_some(), "{amount}");
        }

        let mut no_sso_evidence = thai_create_form();
        no_sso_evidence.social_security_eligible = "no".to_owned();
        assert_eq!(
            no_sso_evidence.error(&configuration).unwrap(),
            "Record the verified Section 33 exemption evidence."
        );
        let mut short_exemption = thai_create_form();
        short_exemption.social_security_eligible = "no".to_owned();
        short_exemption.social_security_exemption_evidence = "ab".to_owned();
        assert!(short_exemption.error(&configuration).is_some());

        let mut exempt = thai_create_form();
        exempt.social_security_eligible = "no".to_owned();
        exempt.social_security_exemption_evidence = " sso-letter-7 ".to_owned();
        assert!(exempt.error(&configuration).is_none());
        assert_eq!(
            exempt.request(&configuration).unwrap().social_security_exemption_evidence,
            Some("sso-letter-7".to_owned())
        );

        let mut no_prior = thai_create_form();
        no_prior.prior_income_complete = String::new();
        assert!(no_prior.error(&configuration).is_some());

        let mut short_evidence = thai_create_form();
        short_evidence.evidence_ref = "short".to_owned();
        assert!(short_evidence.error(&configuration).is_some());

        let mut reversed = thai_create_form();
        reversed.effective_from = "2026-12-31".to_owned();
        reversed.effective_to = "2026-01-01".to_owned();
        assert!(reversed.error(&configuration).is_some());

        let mut cross_year = thai_create_form();
        cross_year.effective_to = "2027-01-01".to_owned();
        assert!(cross_year.error(&configuration).is_some());

        let mut opening_same_day = thai_create_form();
        opening_same_day.opening_through_date = "2026-01-01".to_owned();
        assert!(opening_same_day.error(&configuration).is_some());

        let mut irregular_over = thai_create_form();
        irregular_over.opening_irregular_minor = "12000001".to_owned();
        assert!(irregular_over.error(&configuration).is_some());
    }

    #[test]
    fn thai_decide_gates_match_server_states() {
        let configuration = thai_configuration();
        let draft = &configuration.profiles[0];
        let approved = &configuration.profiles[1];
        assert!(can_decide_thai_profile(draft, "approve"));
        assert!(!can_decide_thai_profile(draft, "supersede"));
        assert!(can_decide_thai_profile(approved, "supersede"));
        assert!(!can_decide_thai_profile(approved, "approve"));
        assert_eq!(thai_decide_actions(draft), vec!["approve"]);
        assert_eq!(thai_decide_actions(approved), vec!["supersede"]);

        let mut superseded = approved.clone();
        superseded.status = "superseded".to_owned();
        assert!(thai_decide_actions(&superseded).is_empty());
        assert!(!can_decide_thai_profile(&superseded, "approve"));
        assert!(!can_decide_thai_profile(&superseded, "supersede"));

        let form = ThaiProfileDecisionForm {
            action: "approve".to_owned(),
            reason: "Verified against current RD and SSO rules".to_owned(),
        };
        assert!(form.error(draft).is_none());
        let req = form.request(draft).expect("decision request");
        assert_eq!(req.id, "profile-1");
        assert_eq!(req.expected_version, 1);

        let mut short_reason = form.clone();
        short_reason.reason = "short".to_owned();
        assert!(short_reason.error(draft).is_some());

        let supersede = ThaiProfileDecisionForm {
            action: "supersede".to_owned(),
            reason: "Replaced by a corrected filing".to_owned(),
        };
        assert_eq!(supersede.request(approved).unwrap().expected_version, 3);
    }

    #[test]
    fn thai_plans_reuse_key_until_input_changes() {
        let configuration = thai_configuration();
        let form = thai_create_form();
        let first = plan_thai_profile_create(&None, &form, &configuration).expect("create plan");
        assert!(key_ok(&first.key));
        let replay =
            plan_thai_profile_create(&Some(first.clone()), &form, &configuration).expect("replay");
        assert_eq!(replay, first);

        let mut changed = form.clone();
        changed.opening_withheld_minor = "600000".to_owned();
        let reminted =
            plan_thai_profile_create(&Some(first.clone()), &changed, &configuration)
                .expect("remint");
        assert_ne!(reminted.key, first.key);

        let mut invalid = form.clone();
        invalid.tax_year = "1999".to_owned();
        assert!(plan_thai_profile_create(&None, &invalid, &configuration).is_none());

        let profile = &configuration.profiles[0];
        let decision = ThaiProfileDecisionForm {
            action: "approve".to_owned(),
            reason: "Verified against current RD and SSO rules".to_owned(),
        };
        let first =
            plan_thai_profile_decision(&None, profile, &decision).expect("decision plan");
        assert!(key_ok(&first.key));
        let replay =
            plan_thai_profile_decision(&Some(first.clone()), profile, &decision).expect("replay");
        assert_eq!(replay, first);

        let mut changed_reason = decision.clone();
        changed_reason.reason = "Rechecked against the latest RD filing".to_owned();
        let reminted = plan_thai_profile_decision(&Some(first.clone()), profile, &changed_reason)
            .expect("remint");
        assert_ne!(reminted.key, first.key);
    }

    #[test]
    fn thai_rows_filter_and_selection() {
        let configuration = thai_configuration();
        assert!(can_create_thai_profile(&configuration));
        let empty = ThaiConfiguration {
            profiles: vec![],
            employees: vec![],
        };
        assert!(!can_create_thai_profile(&empty));

        let rows = thai_profile_rows(&configuration.profiles, &configuration.employees);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "Ada Lovelace");
        assert!(rows[0].sub.contains("draft"));
        assert_eq!(rows[0].amount, "record v1");
        assert_eq!(rows[1].title, "Grace Hopper");

        let mut orphan = configuration.profiles[0].clone();
        orphan.engagement_id = "eng-unknown".to_owned();
        assert_eq!(
            thai_profile_row(&orphan, &configuration.employees).title,
            "eng-unknown"
        );

        assert_eq!(
            thai_profile_statuses_of(&configuration.profiles),
            vec!["approved".to_owned(), "draft".to_owned()]
        );
        let by_name = filter_thai_profiles(
            &configuration.profiles,
            &configuration.employees,
            "grace",
            "",
        );
        assert_eq!(by_name.len(), 1);
        assert_eq!(by_name[0].id, "profile-2");
        let by_status = filter_thai_profiles(
            &configuration.profiles,
            &configuration.employees,
            "",
            "approved",
        );
        assert_eq!(by_status.len(), 1);
        assert_eq!(
            selected_thai_profile(&configuration.profiles, "profile-1").unwrap().status,
            "draft"
        );
        assert!(selected_thai_profile(&configuration.profiles, "profile-9").is_none());
    }
}

#[cfg(test)]
mod mapping_tests {
    use super::*;

    fn workspace() -> MappingWorkspace {
        MappingWorkspace {
            groups: vec![
                crate::port::MappingGroup {
                    id: "group-1".to_owned(),
                    name: "Monthly salaries".to_owned(),
                    currency: "THB".to_owned(),
                },
                crate::port::MappingGroup {
                    id: "group-2".to_owned(),
                    name: "USD contractors".to_owned(),
                    currency: "USD".to_owned(),
                },
            ],
            charts: vec![
                crate::port::MappingChart {
                    id: "chart-1".to_owned(),
                    name: "Main chart".to_owned(),
                    base_currency: "THB".to_owned(),
                },
                crate::port::MappingChart {
                    id: "chart-2".to_owned(),
                    name: "Dollar chart".to_owned(),
                    base_currency: "USD".to_owned(),
                },
            ],
            accounts: vec![
                MappingAccount {
                    id: "acc-exp".to_owned(),
                    chart_id: "chart-1".to_owned(),
                    code: "5100".to_owned(),
                    name: "Salaries expense".to_owned(),
                    category: "expense".to_owned(),
                    currency: "THB".to_owned(),
                },
                MappingAccount {
                    id: "acc-net".to_owned(),
                    chart_id: "chart-1".to_owned(),
                    code: "2110".to_owned(),
                    name: "Net payable".to_owned(),
                    category: "liability".to_owned(),
                    currency: "THB".to_owned(),
                },
                MappingAccount {
                    id: "acc-tax".to_owned(),
                    chart_id: "chart-1".to_owned(),
                    code: "2120".to_owned(),
                    name: "Tax payable".to_owned(),
                    category: "liability".to_owned(),
                    currency: "THB".to_owned(),
                },
                MappingAccount {
                    id: "acc-adv".to_owned(),
                    chart_id: "chart-1".to_owned(),
                    code: "1310".to_owned(),
                    name: "Advances receivable".to_owned(),
                    category: "asset".to_owned(),
                    currency: "THB".to_owned(),
                },
            ],
            mappings: vec![
                PayrollMappingRow {
                    id: "mapping-1".to_owned(),
                    pay_group_id: "group-1".to_owned(),
                    chart_id: "chart-1".to_owned(),
                    status: "draft".to_owned(),
                    version: 1,
                    created_by: "user-1".to_owned(),
                    approved_by: None,
                },
                PayrollMappingRow {
                    id: "mapping-2".to_owned(),
                    pay_group_id: "group-1".to_owned(),
                    chart_id: "chart-1".to_owned(),
                    status: "approved".to_owned(),
                    version: 2,
                    created_by: "user-1".to_owned(),
                    approved_by: Some("user-2".to_owned()),
                },
            ],
        }
    }

    fn save_form() -> MappingSaveForm {
        let mut form = MappingSaveForm::new();
        form.pay_group_id = "group-1".to_owned();
        form.chart_id = "chart-1".to_owned();
        form.expense_account_id = "acc-exp".to_owned();
        form.net_payable_account_id = "acc-net".to_owned();
        form.optionals[0] = "acc-tax".to_owned();
        form
    }

    fn cost_rows() -> Vec<CostAssignmentRow> {
        vec![
            CostAssignmentRow {
                id: "cost-1".to_owned(),
                effective_from: "2026-01-01".to_owned(),
                effective_to: None,
                branch_id: Some("branch-1".to_owned()),
                department_id: None,
                evidence_status: "legacy_unverified".to_owned(),
                source: "migration".to_owned(),
                version: 2,
                evidence_ref: None,
                verified_by: None,
            },
            CostAssignmentRow {
                id: "cost-2".to_owned(),
                effective_from: "2025-01-01".to_owned(),
                effective_to: Some("2025-12-31".to_owned()),
                branch_id: None,
                department_id: None,
                evidence_status: "verified".to_owned(),
                source: "review".to_owned(),
                version: 3,
                evidence_ref: Some("evidence-2025".to_owned()),
                verified_by: Some("user-2".to_owned()),
            },
        ]
    }

    #[test]
    fn mapping_save_form_gates_and_request() {
        let ws = workspace();
        let form = save_form();
        assert!(form.ok(&ws));
        let req = form.request(&ws).expect("mapping request");
        assert_eq!(req.pay_group_id, "group-1");
        assert_eq!(req.accounts.len(), 4);
        assert_eq!(req.accounts[0], ("chartId".to_owned(), "chart-1".to_owned()));
        assert_eq!(
            req.accounts[1],
            ("expenseAccountId".to_owned(), "acc-exp".to_owned())
        );
        assert_eq!(
            req.accounts[2],
            ("netPayableAccountId".to_owned(), "acc-net".to_owned())
        );
        assert_eq!(
            req.accounts[3],
            ("taxPayableAccountId".to_owned(), "acc-tax".to_owned())
        );

        let blank = MappingSaveForm::new();
        assert!(!blank.ok(&ws));
        assert_eq!(blank.error(&ws).unwrap(), "Choose a pay group.");

        let mut wrong_category = save_form();
        wrong_category.expense_account_id = "acc-net".to_owned();
        assert!(!wrong_category.ok(&ws));
        assert!(wrong_category
            .error(&ws)
            .unwrap()
            .contains("active expense account"));

        let mut wrong_chart = save_form();
        wrong_chart.chart_id = "chart-2".to_owned();
        wrong_chart.expense_account_id = "acc-exp".to_owned();
        assert_eq!(
            wrong_chart.error(&ws).unwrap(),
            "Payroll chart must use the pay-group currency."
        );

        let mut wrong_optional = save_form();
        wrong_optional.optionals[4] = "acc-exp".to_owned();
        assert!(!wrong_optional.ok(&ws));
    }

    #[test]
    fn mapping_options_rows_and_selection() {
        let ws = workspace();
        let expense = mapping_account_options(&ws, "group-1", "chart-1", "expenseAccountId");
        assert_eq!(expense.len(), 1);
        assert_eq!(expense[0].id, "acc-exp");
        let advance =
            mapping_account_options(&ws, "group-1", "chart-1", "advanceReceivableAccountId");
        assert_eq!(advance.len(), 1);
        assert_eq!(advance[0].category, "asset");
        assert!(mapping_account_options(&ws, "group-2", "chart-1", "expenseAccountId").is_empty());
        assert!(can_save_mapping(&ws));
        assert!(!can_save_mapping(&MappingWorkspace {
            groups: vec![],
            charts: vec![],
            accounts: vec![],
            mappings: vec![],
        }));

        let rows = payroll_mapping_rows(&ws);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "Monthly salaries");
        assert!(rows[0].sub.contains("Main chart"));
        assert!(rows[0].sub.contains("draft"));
        assert_eq!(rows[0].amount, "record v1");
        assert_eq!(
            selected_payroll_mapping(&ws, "mapping-2").unwrap().status,
            "approved"
        );
        assert!(selected_payroll_mapping(&ws, "mapping-9").is_none());
        assert!(can_approve_payroll_mapping(&ws.mappings[0]));
        assert!(!can_approve_payroll_mapping(&ws.mappings[1]));

        let rows = cost_rows();
        let rendered = cost_assignment_rows(&rows);
        assert_eq!(rendered[0].title, "2026-01-01");
        assert_eq!(rendered[1].title, "2025-01-01 – 2025-12-31");
        assert!(can_verify_cost_assignment(&rows[0]));
        assert!(!can_verify_cost_assignment(&rows[1]));
        assert_eq!(
            selected_cost_assignment(&rows, "cost-2").unwrap().version,
            3
        );
    }

    #[test]
    fn mapping_approve_and_cost_verify_gates_and_plans() {
        let ws = workspace();
        let draft = &ws.mappings[0];
        let form = MappingApproveForm {
            expected_version: "1".to_owned(),
        };
        assert!(form.ok(draft));
        let req = form.request(draft).expect("approve request");
        assert_eq!(req.id, "mapping-1");
        assert_eq!(req.expected_version, 1);
        let stale = MappingApproveForm {
            expected_version: "9".to_owned(),
        };
        assert!(!stale.ok(draft));
        assert!(!form.ok(&ws.mappings[1]));

        let first = plan_mapping_approve(&None, draft, &form).expect("first plan");
        let second = plan_mapping_approve(&Some(first.clone()), draft, &form).expect("second plan");
        assert_eq!(first.key, second.key);
        assert!(key_ok(&first.key));

        let rows = cost_rows();
        let verify_form = CostVerifyForm {
            evidence_ref: " migration-evidence-7 ".to_owned(),
        };
        assert!(verify_form.ok(&rows[0]));
        let req = verify_form.request(&rows[0]).expect("verify request");
        assert_eq!(req.id, "cost-1");
        assert_eq!(req.expected_version, 2);
        assert_eq!(req.evidence_ref, "migration-evidence-7");
        assert!(!verify_form.ok(&rows[1]));
        let short = CostVerifyForm {
            evidence_ref: "short".to_owned(),
        };
        assert!(!short.ok(&rows[0]));

        let first = plan_cost_assignment_verify(&None, &rows[0], &verify_form).expect("first plan");
        let second =
            plan_cost_assignment_verify(&Some(first.clone()), &rows[0], &verify_form)
                .expect("second plan");
        assert_eq!(first.key, second.key);

        let save_first = plan_mapping_save(&None, &save_form(), &ws).expect("save plan");
        let save_second =
            plan_mapping_save(&Some(save_first.clone()), &save_form(), &ws).expect("save plan 2");
        assert_eq!(save_first.key, save_second.key);
        let mut changed = save_form();
        changed.optionals[0] = "acc-net".to_owned();
        let save_third = plan_mapping_save(&Some(save_first.clone()), &changed, &ws)
            .expect("changed valid plan");
        assert_ne!(save_third.key, save_first.key);
    }
}
