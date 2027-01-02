use dioxus::prelude::*;

use crate::aurora::{Aurora, EmptyState, LoadingState, RetryState};

use super::agent::{
    AgentPanel, CataloguePanel, InsightsPanel, RecordDetailsIndexPanel, TasksIndexPanel,
    live_agent_port, live_agent_workspace_port,
};
use super::apps::{
    AppsEntry, AppsLink, AppsPanel, AppsWorkspaceChoiceView, apps_entry, apps_raw_route,
    live_apps_port,
};
use super::areas::{
    admin_active, agent_active, apps_active, area_term, area_tiles, assets_active, booking_active,
    catalog_active, commercial_active, crm_active, customer_active, finance_active,
    insights_active, it_active, learn_active, legal_active, legal_portal_active,
    manufacturing_active, people_active, pms_active, portal_active, pos_active, projects_active,
    quality_active, recruit_active, sales_active, service_active, supply_active, support_active,
};
use super::assets::{AssetsEntry, AssetsPanel, assets_entry, assets_raw_route, live_assets_port};
use super::booking::{BookingPanel, live_booking_port};
use super::client_config::{reflect_url, url_search};
use super::company_selector::{company_snapshot, context_live, now_millis, selector_stamp};
use super::crm::{
    CrmWindow, candidate_cost_allowed, crm_destination, live_crm_port, live_engagement_port,
    live_marketing_asset_port,
};
use super::customer::{CustomerPanel, live_customer_port};
use super::errors::{
    company_less, company_switch_needed, is_denial_message, is_expiry_message, is_origin_error,
    ordered_sections, picked_conflict,
    preserved_error, visible_load_retry,
};
use super::finance::{FinancePanel, live_finance_port};
use super::focus::{
    FocusMounts, cancel_link, close_drawer, drawer_targets, drawer_targets_for, focus_deferred,
    focus_id, focus_target, open_drawer, register_focus_mount, retry_id, row_id, rove,
    shut_mounts, step, trap_next,
};
use super::inbox::{Filter, inbox_view, wire_rows};
use super::it::{ItPanel, live_it_port};
use super::legal::{LegalPanel, fallback_href, legal_window_href, live_legal_port};
use super::manufacturing::{ManufacturingPanel, live_manufacturing_port};
use super::people::{PeoplePanel, live_people_port};
use super::pms::{PmsPanel, live_pms_port};
use super::portal::{
    LegalPortalPanel, PortalPanel, live_legal_portal_port, marketing_asset_from_route,
    marketing_raw_route,
};
use super::pos::{PosPanel, PosProviderPaymentsView, live_pos_port, pos_record};
use super::projects::{ProjectsPanel, live_projects_port, projects_entry, projects_raw_route, projects_seed};
use super::query::{
    Link, LinkStamp, UrlQuery, commit_composed, commit_input, finish_on_blur, identity_stamp,
    link_exhausted, link_stale, needs_recovery, parse_query, people_context_stale,
    people_held_context, people_key, ports_stale, rows_visible, stamp_of, task_param, url_area,
    visible, visible_rows, work_stamp, workspace_label_from,
};
use super::role_choice::{live_choice_port, live_role_port, role_choice_route_open};
use super::sales::{SalesPanel, live_sales_port, sales_context_user, sales_order_target, sales_raw_route};
use super::support::{SupportPanel, live_support_port};
use super::{
    AccountEntry, AccountPanel, AdminPanel, CSS, CommercialPanel, DRAWER_CANCEL_ID,
    DRAWER_CLOSE_ID, DRAWER_DONE_ID, DRAWER_RETRY_ID, InboxEntry, InboxState, InsightsEntry,
    LINK_DEEP_TEXT, LearnPanel, QualityPanel, REVIEW_ID, RecordDetailsEntry,
    RecruitPanel, SIGN_IN_TEXT, ServicePanel, StripeEntry, SupplyPanel, TASKS_ID, TASK_GONE_TEXT,
    TasksEntry, account_entry, admin_operations_route, apply_company_selector, apps_seed,
    complete_task, defer_after_paints, denied_area, denied_line, denied_link,
    denied_rows_closed, denied_selection, draft_sync, finance_record, held_for_snapshot,
    inbox_entry, inbox_notice, inbox_raw_route, inbox_seed, insights_entry, insights_seed,
    landing, live_account_port, live_admin_port, live_commercial_port, live_learn_port,
    live_portal_port, live_quality_port, live_recruit_port, live_service_port,
    live_session_port, live_supply_port, manufacturing_record, nav_items, record_details_entry,
    recruit_record, refresh_context_task,
    refresh_inbox_task, refresh_task, sales_record_scoped, save_choice, service_record,
    sign_out_task, snapshot, stripe_allowed, stripe_entry, support_record, tasks_entry,
    visible_area,
    visible_draft,
};

#[component]
pub(super) fn FoundationBody(state: Signal<InboxState>) -> Element {
    screen(state)
}

#[component]
pub(super) fn InboxLoading() -> Element {
    rsx! {
        div { class: "fx-root",
            style { "{CSS}" }
            header { class: "fx-hero",
                Aurora {}
                div { class: "fx-hero-inner",
                    div { class: "fx-top",
                        strong { class: "fx-brand", i { aria_hidden: "true" } "ERPX" }
                    }
                    p { class: "fx-eyebrow", "Shell workspace" }
                    h1 { class: "fx-title", "My inbox" }
                }
            }
            section { class: "fx-tiles", aria_label: "Task summary", aria_busy: "true",
                div { class: "fx-tile fx-skel-tile", aria_hidden: "true",
                    span { class: "fx-skel fx-skel-label" }
                    span { class: "fx-skel fx-skel-value" }
                    span { class: "fx-skel fx-skel-caption" }
                }
                div { class: "fx-tile fx-skel-tile", aria_hidden: "true",
                    span { class: "fx-skel fx-skel-label" }
                    span { class: "fx-skel fx-skel-value" }
                    span { class: "fx-skel fx-skel-caption" }
                }
                div { class: "fx-tile fx-skel-tile", aria_hidden: "true",
                    span { class: "fx-skel fx-skel-label" }
                    span { class: "fx-skel fx-skel-value" }
                    span { class: "fx-skel fx-skel-caption" }
                }
            }
            main { class: "fx-main",
                section { class: "fx-card", aria_label: "Inbox", aria_busy: "true",
                    div { class: "fx-inbox-head",
                        h2 { class: "fx-h2", "Tasks" }
                    }
                    LoadingState {
                        label: "Loading tasks…".to_owned(),
                        detail: Some("Fetching your inbox from the server.".to_owned()),
                    }
                    ul { class: "fx-list", aria_hidden: "true",
                        li { class: "fx-skel-row" }
                        li { class: "fx-skel-row" }
                        li { class: "fx-skel-row" }
                    }
                }
                section { class: "fx-card", aria_label: "Selected task", aria_busy: "true",
                    div { aria_hidden: "true",
                        span { class: "fx-skel fx-skel-label" }
                        span { class: "fx-skel fx-skel-title" }
                        span { class: "fx-skel fx-skel-caption" }
                    }
                }
            }
        }
    }
}

fn screen<P: erpx_client::InboxPort + 'static>(
    state: Signal<(
        erpx_client::Inbox<P>,
        Option<String>,
        String,
        Option<erpx_client::Context>,
    )>,
) -> Element {
    screen_with(state, url_search())
}

type PendingSwitch = Signal<Option<(String, Box<dyn FnMut()>)>>;

fn guarded_switch(
    dirty: Signal<usize>,
    mut pending: PendingSwitch,
    scope: String,
    mut switch: impl FnMut() + Clone + 'static,
) -> impl FnMut(MouseEvent) {
    move |_| {
        if *dirty.peek() == 0 {
            switch();
        } else {
            pending.set(Some((scope.clone(), Box::new(switch.clone()))));
            focus_id("fx-keep-editing");
        }
    }
}

pub(super) fn screen_with<P: erpx_client::InboxPort + 'static>(
    state: Signal<(
        erpx_client::Inbox<P>,
        Option<String>,
        String,
        Option<erpx_client::Context>,
    )>,
    search: String,
) -> Element {
    let UrlQuery {
        filter: initial_filter,
        q: initial_q,
        task: initial_task,
        area: initial_area,
        tiles: tiles_on,
    } = parse_query(&search);
    let initial_area = initial_area.or_else(|| {
        let slug = state.read().2.clone();
        match assets_entry(&slug, assets_raw_route(&slug)) {
            AssetsEntry::Link(_) | AssetsEntry::Tab(_) => Some("assets".to_owned()),
            _ => sales_raw_route()
                .and_then(|raw| sales_order_target(&slug, &raw))
                .map(|_| "sales".to_owned()),
        }
    });
    let mut selected = use_signal(|| None::<u64>);
    let want = use_signal(|| initial_task.clone());
    let mut gone = use_signal(|| None::<String>);
    let mut link_pages = use_signal(|| 0usize);
    let mut link_stamp = use_signal(|| None::<LinkStamp>);
    let mut context_stamp = use_signal(|| stamp_of(state.read().0.work_context()));
    let mut rows_stamp = use_signal(|| stamp_of(state.read().0.work_context()));
    let mut filter = use_signal(|| initial_filter);
    let live_init = initial_q.clone();
    let mut query = use_signal(|| initial_q);
    let mut live = use_signal(|| live_init);
    let mut composing = use_signal(|| false);
    let mut pending = use_signal(|| None::<String>);
    let mut drawer_open = use_signal(|| false);
    let mut drawer_focus = use_signal(|| 0usize);
    let mut ctx_focus = use_signal(|| 0usize);
    let mut sum_focus = use_signal(|| 0usize);
    let mut area_focus = use_signal(|| 0usize);
    let mut sec_focus = use_signal(|| 0usize);
    let mut focus_mounts = use_signal(|| FocusMounts::default());
    let mut error = use_signal(|| None::<String>);
    let mut notice = use_signal(|| None::<String>);
    let land = landing(state.read().0.work_context(), state.read().0.preference());
    let land_rev = state
        .read()
        .0
        .preference()
        .map(|saved| saved.revision())
        .unwrap_or(0);
    let inbox_now = use_signal(|| {
        let slug_now = state.read().2.clone();
        inbox_entry(&slug_now, inbox_raw_route(&slug_now))
    });
    let inbox_entry_now = *inbox_now.read();
    let stripe_now = use_signal(|| {
        let slug_now = state.read().2.clone();
        stripe_entry(&slug_now, inbox_raw_route(&slug_now))
    });
    let stripe_entry_now = *stripe_now.read();
    let insights_now = use_signal(|| {
        let slug_now = state.read().2.clone();
        insights_entry(&slug_now, inbox_raw_route(&slug_now))
    });
    let insights_entry_now = *insights_now.read();
    let projects_now = use_signal(|| {
        let slug_now = state.read().2.clone();
        projects_entry(&slug_now, projects_raw_route(&slug_now))
    });
    let projects_entry_now = projects_now.read().clone();
    let tasks_now = use_signal(|| {
        let slug_now = state.read().2.clone();
        tasks_entry(&slug_now, inbox_raw_route(&slug_now))
    });
    let tasks_entry_now = *tasks_now.read();
    let record_details_now = use_signal(|| {
        let slug_now = state.read().2.clone();
        record_details_entry(&slug_now, inbox_raw_route(&slug_now))
    });
    let record_details_entry_now = *record_details_now.read();
    let account_now = use_signal(|| {
        let slug_now = state.read().2.clone();
        account_entry(inbox_raw_route(&slug_now))
    });
    let account_entry_now = account_now.read().clone();
    let apps_now = use_signal(|| {
        let slug_now = state.read().2.clone();
        apps_entry(&slug_now, apps_raw_route(&slug_now))
    });
    let apps_entry_now = apps_now.read().clone();
    let mut inbox_denied = use_signal(|| inbox_entry_now == InboxEntry::Unavailable);
    let mut insights_denied = use_signal(|| insights_entry_now == InsightsEntry::Unavailable);
    let mut tasks_denied = use_signal(|| tasks_entry_now == TasksEntry::Unavailable);
    let mut record_details_denied =
        use_signal(|| record_details_entry_now == RecordDetailsEntry::Unavailable);
    let mut area = use_signal(|| {
        insights_seed(
            insights_entry_now,
            inbox_seed(
                inbox_entry_now,
                apps_seed(
                    apps_entry_now,
                    projects_seed(projects_entry_now, initial_area.clone()),
                ),
                land.clone(),
            ),
        )
    });
    let dirty = use_signal(|| 0usize);
    use_context_provider(move || erpx_apps_product_ui::compose::DraftCount(dirty));
    let mut pending_switch: PendingSwitch = use_signal(|| None);
    let mut discard_version = use_signal(|| 0usize);
    let version = *discard_version.read();


    let mut draft = use_signal(|| land.clone());
    let mut draft_origin = use_signal(|| land.clone());
    let mut draft_base = use_signal(|| land_rev);
    use_effect(move || {
        let saved = state.read().0.preference().cloned();
        let draft_now = draft.read().clone();
        let origin_now = draft_origin.read().clone();
        let base_now = *draft_base.read();
        if let Some((choice, revision)) = draft_sync(
            draft_now.as_deref(),
            origin_now.as_deref(),
            base_now,
            saved.as_ref(),
        ) {
            draft_origin.set(choice.clone());
            draft.set(choice);
            draft_base.set(revision);
        }
    });
    let choice_message = use_signal(|| None::<String>);
    let session_port = use_signal(live_session_port);
    let signed_out = use_signal(|| false);
    let mut finance_port = use_signal(|| live_finance_port(state.read().3.clone()));
    let mut sales_port = use_signal(|| {
        let initial = state.read();
        let actor = sales_context_user(
            initial.3.as_ref(),
            initial.0.work_context(),
            initial.0.session_expired() || initial.1.is_some() || initial.0.work_error().is_some(),
            now_millis(),
        );
        live_sales_port(initial.3.clone(), actor)
    });
    let mut assets_port = use_signal(|| {
        live_assets_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut pos_port = use_signal(|| {
        live_pos_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut projects_port = use_signal(|| {
        live_projects_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut support_port = use_signal(|| {
        live_support_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut manufacturing_port = use_signal(|| live_manufacturing_port(state.read().3.clone()));
    let mut pms_port = use_signal(|| live_pms_port(state.read().3.clone()));
    let mut crm_port = use_signal(|| live_crm_port(state.read().3.clone()));
    let mut engagement_port = use_signal(|| live_engagement_port(state.read().3.clone()));
    let mut marketing_asset_port = use_signal(|| {
        live_marketing_asset_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .filter(|work| context_live(work))
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut customer_port = use_signal(|| {
        live_customer_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut legal_port = use_signal(|| {
        live_legal_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .filter(|work| context_live(work))
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut portal_port = use_signal(|| live_portal_port(state.read().3.clone()));
    let mut legal_portal_port = use_signal(|| {
        live_legal_portal_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .filter(|work| context_live(work))
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut quality_port = use_signal(|| {
        live_quality_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut admin_port = use_signal(|| {
        live_admin_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .filter(|work| context_live(work))
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut account_port = use_signal(|| {
        let slug_now = state.read().2.clone();
        live_account_port(&slug_now)
    });
    let mut it_port = use_signal(|| live_it_port(state.read().3.clone()));
    let mut people_port = use_signal(|| {
        live_people_port(people_held_context(
            state.read().0.context().cloned(),
            state.read().3.clone(),
        ))
    });
    let mut people_bound = use_signal(|| {
        people_held_context(state.read().0.context().cloned(), state.read().3.clone())
    });
    let mut projects_bound = use_signal(|| {
        people_held_context(state.read().0.context().cloned(), state.read().3.clone())
    });
    let mut crm_bound = use_signal(|| {
        people_held_context(state.read().0.context().cloned(), state.read().3.clone())
    });
    let mut supply_port = use_signal(|| live_supply_port(state.read().3.clone()));
    let mut learn_bound = use_signal(|| state.read().3.clone());
    let mut learn_port = use_signal(|| live_learn_port(state.read().3.clone()));
    let mut recruit_port = use_signal(|| live_recruit_port(state.read().3.clone()));
    let mut service_port = use_signal(|| {
        live_service_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut apps_port = use_signal(|| live_apps_port(state.read().3.clone()));
    let mut role_port = use_signal(|| live_role_port(state.read().3.clone()));
    let mut choice_port = use_signal(|| live_choice_port(state.read().3.clone()));
    let choice_epoch = use_signal(|| 0u64);
    let mut booking_port = use_signal(|| live_booking_port(state.read().3.clone()));
    let mut agent_port = use_signal(|| {
        live_agent_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut agent_workspace_port = use_signal(|| {
        live_agent_workspace_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut commercial_port = use_signal(|| {
        live_commercial_port(
            state.read().3.clone(),
            state
                .read()
                .0
                .work_context()
                .and_then(|work| work.user_id().map(str::to_owned)),
        )
    });
    let mut ports_bound = use_signal(|| None::<String>);
    let mut user_bound = use_signal(|| {
        state
            .read()
            .0
            .work_context()
            .and_then(|work| work.user_id().map(str::to_owned))
    });
    use_effect(move || {
        let current_filter = *filter.read();
        let current_query = query.read().clone();
        let current_selected = *selected.read();
        let current_want = want.read().clone();
        let raw_area = area.read().clone();
        let (task, land_now) = {
            let guard = state.read();
            let pending_now = guard.0.pending_completions();
            let bound = rows_stamp.read().clone();
            let now_stamp = stamp_of(guard.0.work_context());
            let rows_now = visible_rows(
                wire_rows(&guard.0, &pending_now),
                bound.as_ref(),
                now_stamp.as_ref(),
            );
            let area_now = visible_area(
                raw_area.as_deref(),
                guard.0.work_context(),
                guard.0.preference(),
            );
            let denied_now = denied_area(
                raw_area.as_deref(),
                guard.0.work_context(),
                guard.0.preference(),
            );
            let task_now = if denied_now.is_some() {
                let (_, active_now) = denied_selection(
                    &rows_now,
                    area_now.as_deref(),
                    denied_now.as_deref(),
                    current_selected,
                );
                active_now.map(|row| row.wire).or_else(|| {
                    (!denied_rows_closed(denied_now.as_deref(), area_now.as_deref()))
                        .then(|| current_want.clone())
                        .flatten()
                })
            } else {
                task_param(&rows_now, current_selected, current_want.as_deref())
            };
            (
                task_now,
                landing(guard.0.work_context(), guard.0.preference()),
            )
        };
        reflect_url(
            current_filter,
            &current_query,
            task.as_deref(),
            url_area(raw_area.as_deref(), land_now.as_deref()).as_deref(),
            tiles_on,
        );
    });
    use_effect(move || {
        let wanted = want.read().clone();
        let Some(wanted) = wanted else {
            return;
        };
        let (verdict, stamp_now, denied_now) = {
            let guard = state.read();
            let load_failed = guard.1.is_some();
            let expired_now = guard.0.session_expired()
                || guard.1.as_deref().is_some_and(is_expiry_message)
                || guard.0.work_error().is_some_and(is_expiry_message)
                || error
                    .read()
                    .clone()
                    .as_deref()
                    .is_some_and(is_expiry_message);
            let failed_now = load_failed
                || error
                    .read()
                    .clone()
                    .as_deref()
                    .is_some_and(|message| !is_expiry_message(message));
            let more_now = guard.0.has_more();
            let pending_now = guard.0.pending_completions();
            let rows_now = wire_rows(&guard.0, &pending_now);
            let area_now = visible_area(
                area.read().as_deref(),
                guard.0.work_context(),
                guard.0.preference(),
            );
            let denied_now = denied_area(
                area.read().as_deref(),
                guard.0.work_context(),
                guard.0.preference(),
            );
            (
                denied_link(
                    &rows_now,
                    Some(&wanted),
                    expired_now,
                    failed_now,
                    more_now,
                    denied_now.as_deref(),
                    area_now.as_deref(),
                ),
                stamp_of(guard.0.work_context()),
                denied_now,
            )
        };
        let rows_bound = rows_stamp.read().clone();
        if !rows_visible(rows_bound.as_ref(), stamp_now.as_ref()) {
            return;
        }
        let bound = link_stamp.read().clone();
        if link_stale(bound.as_ref(), stamp_now.as_ref()) {
            cancel_link(want, link_pages, link_stamp);
            return;
        }
        if bound.is_none() {
            if let Some(stamp) = stamp_now.clone() {
                link_stamp.set(Some(stamp));
            }
        }
        if bound.is_some() && stamp_now.is_none() {
            return;
        }
        match verdict {
            Link::Pick(id) => {
                selected.set(Some(id));
                filter.set(Filter::All);
                query.set(String::new());
                pending.set(None);
                live.set(String::new());
                composing.set(false);
                area.set(None);
                gone.set(None);
                cancel_link(want, link_pages, link_stamp);
            }
            Link::Gone(task) => {
                filter.set(Filter::All);
                query.set(String::new());
                pending.set(None);
                live.set(String::new());
                composing.set(false);
                area.set(None);
                if denied_now.is_some() {
                    selected.set(None);
                }
                gone.set(Some(task));
                cancel_link(want, link_pages, link_stamp);
            }
            Link::Continue => {
                let mut state = state;
                let mut pages = *link_pages.read();
                loop {
                    if link_exhausted(pages) {
                        notice.set(Some(LINK_DEEP_TEXT.to_owned()));
                        cancel_link(want, link_pages, link_stamp);
                        break;
                    }
                    if let Err(message) = state.write().0.load_more() {
                        error.set(Some(message));
                        break;
                    }
                    pages += 1;
                    link_pages.set(pages);
                    let (next, stamp_next, denied_next) = {
                        let guard = state.read();
                        let load_failed = guard.1.is_some();
                        let expired_now = guard.0.session_expired()
                            || guard.1.as_deref().is_some_and(is_expiry_message)
                            || guard.0.work_error().is_some_and(is_expiry_message)
                            || error
                                .read()
                                .clone()
                                .as_deref()
                                .is_some_and(is_expiry_message);
                        let failed_now = load_failed
                            || error
                                .read()
                                .clone()
                                .as_deref()
                                .is_some_and(|message| !is_expiry_message(message));
                        let more_now = guard.0.has_more();
                        let pending_now = guard.0.pending_completions();
                        let rows_now = wire_rows(&guard.0, &pending_now);
                        let area_now = visible_area(
                            area.read().as_deref(),
                            guard.0.work_context(),
                            guard.0.preference(),
                        );
                        let denied_next = denied_area(
                            area.read().as_deref(),
                            guard.0.work_context(),
                            guard.0.preference(),
                        );
                        (
                            denied_link(
                                &rows_now,
                                Some(&wanted),
                                expired_now,
                                failed_now,
                                more_now,
                                denied_next.as_deref(),
                                area_now.as_deref(),
                            ),
                            stamp_of(guard.0.work_context()),
                            denied_next,
                        )
                    };
                    let effective = bound.as_ref().or(stamp_now.as_ref());
                    let loop_bound = rows_stamp.read().clone();
                    if link_stale(effective, stamp_next.as_ref())
                        || !rows_visible(loop_bound.as_ref(), stamp_next.as_ref())
                    {
                        cancel_link(want, link_pages, link_stamp);
                        break;
                    }
                    if effective.is_some() && stamp_next.is_none() {
                        break;
                    }
                    match next {
                        Link::Pick(id) => {
                            selected.set(Some(id));
                            filter.set(Filter::All);
                            query.set(String::new());
                            pending.set(None);
                            live.set(String::new());
                            composing.set(false);
                            area.set(None);
                            gone.set(None);
                            cancel_link(want, link_pages, link_stamp);
                            break;
                        }
                        Link::Gone(task) => {
                            filter.set(Filter::All);
                            query.set(String::new());
                            pending.set(None);
                            live.set(String::new());
                            composing.set(false);
                            area.set(None);
                            if denied_next.is_some() {
                                selected.set(None);
                            }
                            gone.set(Some(task));
                            cancel_link(want, link_pages, link_stamp);
                            break;
                        }
                        Link::Continue => {}
                        Link::Wait => break,
                    }
                }
            }
            Link::Wait => {}
        }
    });

    let load_error = state.read().1.clone();
    let rows_bound = rows_stamp.read().clone();
    let view = inbox_view(
        &state.read().0,
        rows_bound.as_ref(),
        *filter.read(),
        &query.read(),
    );
    let rows_ok = view.rows_ok;
    let checked_line = view.checked_line.clone();
    let probe_text = view.probe_text.clone();
    let expired = state.read().0.session_expired()
        || *signed_out.read()
        || load_error.as_deref().is_some_and(is_expiry_message)
        || state.read().0.work_error().is_some_and(is_expiry_message)
        || error
            .read()
            .clone()
            .as_deref()
            .is_some_and(is_expiry_message);
    let error_now = error.read().clone();
    let work_error_now = state.read().0.work_error().map(str::to_owned);
    let less_now = company_less(state.read().0.work_context());
    let conflict_message = picked_conflict(
        error_now.as_deref(),
        load_error.as_deref(),
        work_error_now.as_deref(),
        choice_message.read().clone().as_deref(),
        less_now,
    );
    let conflict = conflict_message.is_some();
    use_effect(move || {
        let (work_now, expired_now, denied_now, held_now) = {
            let guard = state.read();
            (
                guard.0.work_context().cloned(),
                guard.0.session_expired()
                    || guard.1.as_deref().is_some_and(is_expiry_message)
                    || guard.0.work_error().is_some_and(is_expiry_message)
                    || error
                        .read()
                        .clone()
                        .as_deref()
                        .is_some_and(is_expiry_message),
                guard.1.as_deref().is_some_and(is_denial_message)
                    || guard.0.work_error().is_some_and(is_denial_message)
                    || error
                        .read()
                        .clone()
                        .as_deref()
                        .is_some_and(is_denial_message),
                guard.3.clone(),
            )
        };
        apply_company_selector(work_now.as_ref(), expired_now, denied_now);
        let stamp_now = stamp_of(work_now.as_ref());
        let bound_stamp = context_stamp.read().clone();
        if stamp_now != bound_stamp {
            context_stamp.set(stamp_now);
            if bound_stamp.is_some() {
                selected.set(None);
                gone.set(None);
                notice.set(None);
                drawer_open.set(false);
                {
                    let mut guard = focus_mounts.write();
                    shut_mounts(&mut guard);
                }
                cancel_link(want, link_pages, link_stamp);
                let (land_now, land_rev_now) = {
                    let guard = state.read();
                    (
                        landing(guard.0.work_context(), guard.0.preference()),
                        guard
                            .0
                            .preference()
                            .map(|saved| saved.revision())
                            .unwrap_or(0),
                    )
                };
                draft.set(land_now.clone());
                draft_origin.set(land_now);
                draft_base.set(land_rev_now);
            }
        }
        let snapshot_now = company_snapshot();
        let held_now = held_for_snapshot(held_now, snapshot_now.as_ref());
        let learn_now = held_now.clone();
        let people_now = held_for_snapshot(
            state.read().0.context().cloned(),
            snapshot_now.as_ref(),
        );
        let user_now = work_now
            .as_ref()
            .and_then(|work| work.user_id().map(str::to_owned));
        let legal_user_now = if expired_now || denied_now {
            None
        } else {
            work_now
                .as_ref()
                .filter(|work| context_live(work))
                .and_then(|work| work.user_id().map(str::to_owned))
        };
        let agent_user_now = user_now.clone();
        let quality_user_now = user_now.clone();
        let commercial_user_now = user_now.clone();
        let admin_user_now = legal_user_now.clone();
        let marketing_user_now = legal_user_now.clone();
        let sales_user_now = sales_context_user(
            held_now.as_ref(),
            work_now.as_ref(),
            expired_now || denied_now || *signed_out.read(),
            now_millis(),
        );
        let assets_user_now = user_now.clone();
        let support_user_now = user_now.clone();
        let service_user_now = user_now.clone();
        let pos_user_now = user_now.clone();
        let customer_user_now = user_now.clone();
        let projects_user_now = user_now.clone();
        let ports_key = format!(
            "{}|{}|{}|{}|{}|{}",
            state.read().2,
            people_key(&held_now),
            selector_stamp(snapshot_now.as_ref()),
            user_now.as_deref().unwrap_or_default(),
            legal_user_now.as_deref().unwrap_or_default(),
            sales_user_now.as_deref().unwrap_or_default()
        );
        let bound_now = ports_bound.read().clone();
        if ports_stale(bound_now.as_deref(), Some(&ports_key)) {
            ports_bound.set(Some(ports_key));
            finance_port.set(live_finance_port(held_now.clone()));
            sales_port.set(live_sales_port(held_now.clone(), sales_user_now));
            assets_port.set(live_assets_port(held_now.clone(), assets_user_now));
            pos_port.set(live_pos_port(held_now.clone(), pos_user_now));
            projects_port.set(live_projects_port(held_now.clone(), projects_user_now));
            support_port.set(live_support_port(held_now.clone(), support_user_now));
            manufacturing_port.set(live_manufacturing_port(held_now.clone()));
            pms_port.set(live_pms_port(held_now.clone()));
            crm_port.set(live_crm_port(held_now.clone()));
            engagement_port.set(live_engagement_port(held_now.clone()));
            marketing_asset_port.set(live_marketing_asset_port(
                held_now.clone(),
                marketing_user_now.clone(),
            ));
            customer_port.set(live_customer_port(held_now.clone(), customer_user_now));
            legal_port.set(live_legal_port(held_now.clone(), legal_user_now.clone()));
            portal_port.set(live_portal_port(held_now.clone()));
            legal_portal_port.set(live_legal_portal_port(held_now.clone(), legal_user_now));
            quality_port.set(live_quality_port(held_now.clone(), quality_user_now));
            admin_port.set(live_admin_port(held_now.clone(), admin_user_now));
            account_port.set(live_account_port(&state.read().2.clone()));
            it_port.set(live_it_port(held_now.clone()));
            supply_port.set(live_supply_port(held_now.clone()));
            recruit_port.set(live_recruit_port(held_now.clone()));
            service_port.set(live_service_port(held_now.clone(), service_user_now));
            apps_port.set(live_apps_port(held_now.clone()));
            role_port.set(live_role_port(held_now.clone()));
            choice_port.set(live_choice_port(held_now.clone()));
            booking_port.set(live_booking_port(held_now.clone()));
            agent_workspace_port.set(live_agent_workspace_port(
                held_now.clone(),
                agent_user_now.clone(),
            ));
            commercial_port.set(live_commercial_port(held_now.clone(), commercial_user_now));
            agent_port.set(live_agent_port(held_now, agent_user_now));
        }
        let user_stale = user_bound.read().as_ref() != user_now.as_ref();
        if user_stale {
            user_bound.set(user_now.clone());
        }
        let bound_people = people_bound.read().clone();
        if people_context_stale(bound_people.as_ref(), people_now.as_ref()) || user_stale {
            people_bound.set(people_now.clone());
            people_port.set(live_people_port(people_now.clone()));
        }
        let bound_crm = crm_bound.read().clone();
        if people_context_stale(bound_crm.as_ref(), people_now.as_ref()) || user_stale {
            crm_bound.set(people_now.clone());
            crm_port.set(live_crm_port(people_now.clone()));
            engagement_port.set(live_engagement_port(people_now.clone()));
            marketing_asset_port.set(live_marketing_asset_port(
                people_now.clone(),
                marketing_user_now.clone(),
            ));
        }
        let bound_projects = projects_bound.read().clone();
        if people_context_stale(bound_projects.as_ref(), people_now.as_ref()) || user_stale {
            projects_bound.set(people_now.clone());
            projects_port.set(live_projects_port(people_now, user_now.clone()));
        }
        let bound_learn = learn_bound.read().clone();
        if people_context_stale(bound_learn.as_ref(), learn_now.as_ref()) || user_stale {
            learn_bound.set(learn_now.clone());
            learn_port.set(live_learn_port(learn_now));
        }
    });
    let (work, panel_slug) = {
        let guard = state.read();
        (guard.0.work_context().cloned(), guard.2.clone())
    };
    let tiles = area_tiles(work.as_ref());
    let held_preference = state.read().0.preference().cloned();
    let sections = ordered_sections(work.as_ref(), held_preference.as_ref());
    let area_now = visible_area(
        area.read().as_deref(),
        work.as_ref(),
        held_preference.as_ref(),
    );
    let secs: Vec<(String, String, String)> = sections
        .iter()
        .map(|section| {
            (
                section.id().to_owned(),
                section.label().to_owned(),
                section.permission().unwrap_or("Start page").to_owned(),
            )
        })
        .collect();
    let areas: Vec<(String, String, String, String)> = tiles
        .iter()
        .map(|tile| {
            (
                area_term(tile),
                tile.label.clone(),
                tile.permissions.len().to_string(),
                tile.caption(),
            )
        })
        .collect();
    let snap_now = company_snapshot();
    let held_now = held_for_snapshot(state.read().3.clone(), snap_now.as_ref());
    let user_now = work
        .as_ref()
        .and_then(|work| work.user_id().map(str::to_owned));
    let (expired_now, denied_now) = {
        let guard = state.read();
        (
            guard.0.session_expired()
                || guard.1.as_deref().is_some_and(is_expiry_message)
                || guard.0.work_error().is_some_and(is_expiry_message)
                || error
                    .read()
                    .clone()
                    .as_deref()
                    .is_some_and(is_expiry_message),
            guard.1.as_deref().is_some_and(is_denial_message)
                || guard.0.work_error().is_some_and(is_denial_message)
                || error
                    .read()
                    .clone()
                    .as_deref()
                    .is_some_and(is_denial_message),
        )
    };
    let legal_user_now = if expired_now || denied_now {
        None
    } else {
        work.as_ref()
            .filter(|work| context_live(work))
            .and_then(|work| work.user_id().map(str::to_owned))
    };
    let sales_user_now = sales_context_user(
        held_now.as_ref(),
        work.as_ref(),
        expired_now || denied_now || *signed_out.read(),
        now_millis(),
    );
    let ports_now = format!(
        "{}|{}|{}|{}|{}|{}",
        panel_slug,
        people_key(&held_now),
        selector_stamp(snap_now.as_ref()),
        user_now.as_deref().unwrap_or_default(),
        legal_user_now.as_deref().unwrap_or_default(),
        sales_user_now.as_deref().unwrap_or_default()
    );
    let ports_fresh = !ports_stale(ports_bound.read().as_deref(), Some(&ports_now));
    let mount_stamp = work_stamp(work.as_ref());
    let fin_on = finance_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let finance = finance_port.read().clone();
    let sales_on = sales_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let sales = sales_port.read().clone();
    let assets_on = assets_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let assets = assets_port.read().clone();
    let pos_on = pos_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let pos = pos_port.read().clone();
    let stripe_allowed_now = stripe_allowed(work.as_ref());
    let stripe_on =
        stripe_entry_now == StripeEntry::Stripe && stripe_allowed_now && ports_fresh;
    let stripe_denied = stripe_entry_now == StripeEntry::Unavailable
        || (stripe_entry_now == StripeEntry::Stripe && !stripe_allowed_now);
    let projects_on = projects_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let projects = projects_port.read().clone();
    let support_on = support_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let support = support_port.read().clone();
    let mfg_on = manufacturing_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let manufacturing = manufacturing_port.read().clone();
    let pms_on = pms_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let pms = pms_port.read().clone();
    let pms_frontdesk = work
        .as_ref()
        .filter(|work| context_live(work))
        .is_some_and(|work| erpx_pms_product_ui::can_frontdesk(work.permissions()));
    let pms_cashier = work
        .as_ref()
        .filter(|work| context_live(work))
        .is_some_and(|work| erpx_pms_product_ui::can_cashier(work.permissions()));
    let pms_audit = work
        .as_ref()
        .filter(|work| context_live(work))
        .is_some_and(|work| erpx_pms_product_ui::can_audit(work.permissions()));
    let pms_rooms = work.as_ref().filter(|work| context_live(work)).is_some_and(|work| {
        erpx_pms_product_ui::can_housekeeping(work.permissions())
            || erpx_pms_product_ui::can_maintenance(work.permissions())
    });
    let pms_housekeeping = work.as_ref().filter(|work| context_live(work)).is_some_and(|work| {
        erpx_pms_product_ui::can_housekeeping(work.permissions())
            || erpx_pms_product_ui::can_inspect(work.permissions())
    });
    let pms_reservations = work
        .as_ref()
        .filter(|work| context_live(work))
        .is_some_and(|work| erpx_pms_product_ui::can_reservations(work.permissions()));
    let pms_front_session = work
        .as_ref()
        .filter(|work| context_live(work))
        .and_then(|work| {
            erpx_pms_product_ui::port::session_front_choice(Some(work), &panel_slug)
        });
    let pms_choices = pms_front_session
        .as_ref()
        .map(|session| vec![session.choice.clone()])
        .unwrap_or_default();
    let pms_locations = pms_front_session
        .map(|session| vec![session.location])
        .unwrap_or_default();
    let crm_on = crm_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let crm = crm_port.read().clone();
    let engagement = engagement_port.read().clone();
    let marketing_asset = marketing_asset_port.read().clone();
    let candidate_read = work
        .as_ref()
        .filter(|work| context_live(work))
        .is_some_and(|work| work.permissions().iter().any(|permission| permission.as_str() == "records.read"));
    let candidate_write = work
        .as_ref()
        .filter(|work| context_live(work))
        .is_some_and(|work| work.permissions().iter().any(|permission| permission.as_str() == "records.write"));
    let candidate_cost = candidate_cost_allowed(
        candidate_write,
        held_now.as_ref().map(|held| held.company()),
        work.as_ref(),
    );
    let marketing_selected: Option<String> = if candidate_read {
        match marketing_asset_from_route(&panel_slug, &marketing_raw_route()) {
            Some(Some(id)) => Some(id),
            Some(None) => Some(String::new()),
            None => None,
        }
    } else {
        None
    };
    let actor_id = legal_user_now
        .clone()
        .filter(|actor| !actor.trim().is_empty());
    let can_handoff = actor_id.is_some()
        && candidate_write
        && work
            .as_ref()
            .filter(|work| context_live(work))
            .is_some_and(|work| work.permissions().iter().any(|permission| permission.as_str() == "commerce.read"))
        && work
            .as_ref()
            .filter(|work| context_live(work))
            .is_some_and(|work| work.permissions().iter().any(|permission| permission.as_str() == "commerce.sales"));
    let customer_on = customer_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let customer = customer_port.read().clone();
    let legal_on = legal_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let legal = legal_port.read().clone();
    let portal_on = portal_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let portal = portal_port.read().clone();
    let legal_portal_on = legal_portal_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let legal_portal = legal_portal_port.read().clone();
    let quality_on = quality_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let quality = quality_port.read().clone();
    let admin_on = admin_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let admin = admin_port.read().clone();
    let account_route = match &account_entry_now {
        AccountEntry::Account(route) => Some(route.clone()),
        AccountEntry::Unavailable => Some(erpx_account_product_ui::AccountRoute::NotFound),
        AccountEntry::Nav => None,
    };
    let account_on = account_route.is_some() && ports_fresh && !expired_now && !denied_now && !*signed_out.read();
    let account = account_port.read().clone();
    let it_on = it_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let it = it_port.read().clone();
    let people_on = people_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let people = people_port.read().clone();
    let people_stamp = format!("{}|{}", identity_stamp(&people_bound.read().clone(), user_bound.read().as_deref()), mount_stamp);
    let supply_on = supply_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let supply = supply_port.read().clone();
    let learn_on = learn_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let learn = learn_port.read().clone();
    let learn_stamp = format!("{}|{}", identity_stamp(&learn_bound.read().clone(), user_bound.read().as_deref()), mount_stamp);
    let recruit_on = recruit_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let recruit = recruit_port.read().clone();
    let service_on = service_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let service = service_port.read().clone();
    let apps_on = (apps_active(area_now.as_deref(), &sections, &tiles) && ports_fresh)
        || role_choice_route_open();
    let switch_scope = format!("{ports_now}|{mount_stamp}");
    let confirming = apps_on && !expired && *dirty.read() != 0
        && pending_switch.read().as_ref().is_some_and(|(scope, _)| scope == &switch_scope);
    if !confirming && pending_switch.peek().is_some() {
        pending_switch.set(None);
    }

    let apps = apps_port.read().clone();
    let role = role_port.read().clone();
    let choice = choice_port.read().clone();
    let booking_on = booking_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let booking = booking_port.read().clone();
    let agent_on = agent_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let agent = agent_port.read().clone();
    let agent_workspace = agent_workspace_port.read().clone();
    let commercial_on = commercial_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let commercial = commercial_port.read().clone();
    let catalog_on = catalog_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let insights_on = insights_active(area_now.as_deref(), &sections, &tiles) && ports_fresh;
    let tasks_index_on = tasks_entry_now == TasksEntry::Index && ports_fresh;
    let record_details_index_on =
        record_details_entry_now == RecordDetailsEntry::Index && ports_fresh;
    let draft_choice = if rows_ok {
        visible_draft(
            draft.read().as_deref(),
            work.as_ref(),
            held_preference.as_ref(),
        )
    } else {
        None
    };
    let recovery = needs_recovery(work.as_ref());
    let ctx_nav = nav_items(work.as_ref(), held_preference.as_ref());
    let denied = denied_area(area.read().as_deref(), work.as_ref(), held_preference.as_ref());
    let denied_line = if *inbox_denied.read() && area.read().is_none() {
        "This inbox link isn't available for your holding. Your permitted areas are offered above instead.".to_owned()
    } else if *insights_denied.read() && area.read().is_none() {
        "This insights link isn't available for your holding. Your permitted areas are offered above instead.".to_owned()
    } else if *tasks_denied.read() && area.read().is_none() {
        "This tasks link isn't available for your holding. Your permitted areas are offered above instead.".to_owned()
    } else if *record_details_denied.read() && area.read().is_none() {
        "This record details link isn't available for your holding. Your permitted areas are offered above instead.".to_owned()
    } else {
        denied_line(denied.as_deref())
    };
    let start_term = landing(work.as_ref(), held_preference.as_ref());
    let start_label = start_term
        .as_ref()
        .and_then(|term| ctx_nav.iter().find(|item| &item.term == term))
        .map(|item| item.label.clone());
    let origin_error = state
        .read()
        .0
        .work_error()
        .filter(|message| is_origin_error(message))
        .map(str::to_owned);
    let company_switch = company_switch_needed(
        recovery,
        expired,
        origin_error.is_some(),
        company_less(work.as_ref()),
        conflict_message.as_deref(),
    );
    let area_denied = denied.clone();
    let inbox_forced = *inbox_denied.read()
        && area.read().is_none()
        && !recovery
        && !expired
        && !conflict
        && origin_error.is_none();
    let denied = if recovery || expired || conflict || origin_error.is_some() {
        None
    } else {
        denied
    };
    let denied = if inbox_forced && denied.is_none() {
        Some("inbox".to_owned())
    } else {
        denied
    };
    let area_denied = if inbox_forced { denied.clone() } else { area_denied };
    let insights_forced = *insights_denied.read()
        && area.read().is_none()
        && !recovery
        && !expired
        && !conflict
        && origin_error.is_none();
    let denied = if insights_forced && denied.is_none() {
        Some("insights".to_owned())
    } else {
        denied
    };
    let area_denied = if insights_forced { denied.clone() } else { area_denied };
    let tasks_forced = *tasks_denied.read()
        && area.read().is_none()
        && !recovery
        && !expired
        && !conflict
        && origin_error.is_none();
    let denied = if tasks_forced && denied.is_none() {
        Some("tasks".to_owned())
    } else {
        denied
    };
    let area_denied = if tasks_forced { denied.clone() } else { area_denied };
    let record_details_forced = *record_details_denied.read()
        && area.read().is_none()
        && !recovery
        && !expired
        && !conflict
        && origin_error.is_none();
    let denied = if record_details_forced && denied.is_none() {
        Some("record-details".to_owned())
    } else {
        denied
    };
    let area_denied = if record_details_forced {
        denied.clone()
    } else {
        area_denied
    };
    let slug = panel_slug.clone();
    let user = if slug.is_empty() {
        "ERPX Shell".to_owned()
    } else {
        slug
    };
    let workspace = workspace_label_from(work.as_ref(), company_snapshot().as_ref());
    let total = view.total;
    let done_count = view.done;
    let open_count = view.open;
    let pct = view.pct;
    let partial = view.partial;
    let meta = view.meta.clone();
    let all_caption = view.all_caption.clone();
    let progress = view.progress.clone();
    let (shown, active) = denied_selection(
        &view.filtered,
        area_now.as_deref(),
        area_denied.as_deref(),
        *selected.read(),
    );
    let active = if gone.read().is_some() { None } else { active };
    let active_crm = active.as_ref().and_then(|row| crm_destination(row, &panel_slug));
    let active_id = active.as_ref().map(|row| row.id);
    let active_title = active.as_ref().map(|row| row.title.clone()).unwrap_or_default();
    let active_context = active.as_ref().map(|row| row.context.clone()).unwrap_or_default();
    let legal_scope = people_key(&held_now);
    let legal_allowed = legal_active(Some("legal"), &sections, &tiles) && ports_fresh;
    let active_legal = active.as_ref().filter(|_| legal_allowed)
        .and_then(|row| legal_window_href(row, &panel_slug, &legal_scope));
    let active_href = active.as_ref().and_then(|row| fallback_href(row));
    let active_record = active
        .as_ref()
        .and_then(|row| finance_record(row, &panel_slug));
    let active_support_record = active.as_ref().and_then(support_record);
    let active_recruit_record = active
        .as_ref()
        .and_then(|row| recruit_record(row, &panel_slug));
    let active_pos_record = active.as_ref().and_then(|row| pos_record(row, &panel_slug));
    let active_sales_record =
        active.as_ref().and_then(|row| sales_record_scoped(row, &panel_slug));
    let active_service_record = active
        .as_ref()
        .and_then(|row| service_record(row, &panel_slug));
    let active_manufacturing_record = active
        .as_ref()
        .and_then(|row| manufacturing_record(row, &panel_slug));
    let active_admin_operations = active
        .as_ref()
        .is_some_and(|row| admin_operations_route(row, &panel_slug));
    let active_done = active.as_ref().is_none_or(|row| row.done);
    let active_pending = active.as_ref().is_some_and(|row| row.pending);
    let retry_target = if active_pending && !active_done {
        active_id
    } else {
        None
    };
    let empty_title = if expired {
        "Sign-in required"
    } else if total == 0 {
        "Your inbox is clear"
    } else {
        "No tasks match this view"
    };
    let empty_text = if expired {
        SIGN_IN_TEXT
    } else if total == 0 {
        "New work will appear here as soon as it arrives."
    } else {
        "Try another filter or a different search."
    };
    let shown_ids: Vec<u64> = shown.iter().map(|row| row.id).collect();
    let ctx_ids: Vec<String> = (0..=ctx_nav.len())
        .map(|i| format!("fx-tile-ctx-{i}"))
        .collect();
    let sum_ids = ["fx-tile-sum-0", "fx-tile-sum-1", "fx-tile-sum-2"];
    let area_ids: Vec<String> = (0..areas.len())
        .map(|i| format!("fx-tile-area-{i}"))
        .collect();
    let sec_ids: Vec<String> = (0..secs.len()).map(|i| format!("fx-tile-sec-{i}")).collect();
    let query_text = live.read().clone();
    let detail_error = preserved_error(error.read().clone().as_deref());
    let load_retry = visible_load_retry(
        company_switch,
        load_error.as_deref(),
        conflict_message.as_deref(),
    );
    let notice_now = if rows_ok {
        notice.read().clone()
    } else {
        None
    };
    let inbox_notice_now = if apps_on
        && apps_entry(&panel_slug, apps_raw_route(&panel_slug))
            == AppsEntry::Link(AppsLink::Notifications)
    {
        None
    } else {
        inbox_notice(inbox_entry_now)
    };
    let retry: Option<EventHandler<MouseEvent>> = Some(EventHandler::new(move |_| {
        refresh_inbox_task(state, selected, error, notice, rows_stamp)
    }));
    let context_retry: Option<EventHandler<MouseEvent>> = Some(EventHandler::new(move |_| {
        refresh_context_task(state, selected, error, notice, gone, rows_stamp)
    }));
    let view_label: Option<String> = (total > 0).then(|| "View all tasks".to_owned());
    let view_all: Option<EventHandler<MouseEvent>> = (total > 0).then(move || {
        EventHandler::new(move |_| {
            cancel_link(want, link_pages, link_stamp);
            filter.set(Filter::All);
            query.set(String::new());
            pending.set(None);
            live.set(String::new());
            composing.set(false);
            area.set(None);
            gone.set(None);
        })
    });

    rsx! {
        div {
            class: "fx-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) {
                    if pending_switch.peek().is_some() {
                        pending_switch.set(None);
                    } else {
                        close_drawer(drawer_open, focus_mounts);
                    }
                }
            },
            style { "{CSS}" }
            if confirming {
                div { class: "fx-signin", role: "alertdialog", aria_label: "Discard changes?",
                    style: "position:fixed;inset:0;margin:auto;z-index:9999;width:min(92vw,26rem);height:fit-content;padding:1.5rem;background:Canvas;color:CanvasText;box-shadow:0 0 0 100vmax #0007",
                    p { class: "fx-h2", "Discard changes?" }
                    p { "Switching products will clear all unsaved Apps drafts in this window." }
                    div { class: "fx-actions",
                        button { id: "fx-keep-editing", class: "fx-btn", autofocus: true,
                            onclick: move |_| pending_switch.set(None), "Keep editing"
                        }
                        button { class: "fx-btn fx-btn-ghost",
                            onclick: move |_| {
                                let action = pending_switch.write().take();
                                if let Some((_, mut switch)) = action {
                                    discard_version += 1;
                                    switch();
                                }
                            }, "Discard draft"
                        }
                    }
                }
            }
            header { class: "fx-hero",
                Aurora {}
                div { class: "fx-hero-inner",
                    div { class: "fx-top",
                        strong { class: "fx-brand", i { aria_hidden: "true" } "ERPX" }
                        span { class: "fx-user", "{user}" }
                        if let Some(workspace) = &workspace {
                            span { class: "fx-user", "{workspace}" }
                        }
                        if !expired && !*signed_out.read() {
                            button {
                                id: "fx-sign-out",
                                class: "fx-btn fx-btn-ghost",
                                onclick: move |_| sign_out_task(session_port, signed_out, error),
                                "Sign out"
                            }
                        }
                    }
                    p { class: "fx-eyebrow", "Shell workspace" }
                    h1 { class: "fx-title", "My inbox" }
                }
            }
            if !ctx_nav.is_empty() {
                nav { class: "fx-tiles", aria_label: "Work context",
                    onkeydown: move |evt| {
                        let key = evt.key();
                        let current = *ctx_focus.read();
                        if let Some(i) = rove(current, ctx_ids.len(), &key) {
                            evt.prevent_default();
                            ctx_focus.set(i);
                            focus_target(focus_mounts, &ctx_ids[i]);
                        }
                    },
                    button {
                        id: "fx-tile-ctx-0",
                        class: if area_now.is_none() { "fx-tile fx-tile-active" } else { "fx-tile" },
                        aria_pressed: if area_now.is_none() { "true" } else { "false" },
                        aria_label: "Open area: All tasks",
                        onmounted: move |evt| register_focus_mount(focus_mounts, "fx-tile-ctx-0", evt),
                        onfocus: move |_| ctx_focus.set(0),
                        onclick: guarded_switch(dirty, pending_switch, switch_scope.clone(), move || {
                            cancel_link(want, link_pages, link_stamp);
                            area.set(None);
                            focus_target(focus_mounts, TASKS_ID);
                        }),
                        span { class: "fx-tile-label", "All tasks" }
                        if let Some(label) = &workspace {
                            span { class: "fx-tile-caption", "{label}" }
                        }
                        span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                    }
                    for (i, item) in ctx_nav.clone().into_iter().enumerate() {
                        button {
                            key: "{item.term}",
                            id: format!("fx-tile-ctx-{}", i + 1),
                            class: if area_now.as_deref() == Some(item.term.as_str()) { "fx-tile fx-tile-active" } else { "fx-tile" },
                            aria_pressed: if area_now.as_deref() == Some(item.term.as_str()) { "true" } else { "false" },
                            aria_label: "Open area: {item.label}",
                            onmounted: move |evt| register_focus_mount(focus_mounts, &format!("fx-tile-ctx-{}", i + 1), evt),
                            onfocus: move |_| ctx_focus.set(i + 1),
                            onclick: guarded_switch(dirty, pending_switch, switch_scope.clone(), move || {
                                cancel_link(want, link_pages, link_stamp);
                                refresh_context_task(state, selected, error, notice, gone, rows_stamp);
                                projects_port.set(live_projects_port(
                                    state.read().3.clone(),
                                    state
                                        .read()
                                        .0
                                        .work_context()
                                        .and_then(|work| work.user_id().map(str::to_owned)),
                                ));
                                projects_bound.set(state.read().0.context().cloned());
                                people_port.set(live_people_port(state.read().3.clone()));
                                people_bound.set(state.read().0.context().cloned());
                                crm_port.set(live_crm_port(state.read().3.clone()));
                                engagement_port.set(live_engagement_port(state.read().3.clone()));
                                marketing_asset_port.set(live_marketing_asset_port(
                                    state.read().3.clone(),
                                    state
                                        .read()
                                        .0
                                        .work_context()
                                        .filter(|work| context_live(work))
                                        .and_then(|work| work.user_id().map(str::to_owned)),
                                ));
                                crm_bound.set(state.read().0.context().cloned());
                                area.set(Some(item.term.clone()));
                                focus_target(focus_mounts, TASKS_ID);
                            }),
                            span { class: "fx-tile-label", "{item.label}" }
                            span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                        }
                    }
                }
            }
            section { class: "fx-tiles", aria_label: "Task summary",
                onkeydown: move |evt| {
                    let key = evt.key();
                    let current = *sum_focus.read();
                    if let Some(i) = rove(current, sum_ids.len(), &key) {
                        evt.prevent_default();
                        sum_focus.set(i);
                        focus_target(focus_mounts, sum_ids[i]);
                    }
                },
                button {
                    id: sum_ids[0],
                    class: if *filter.read() == Filter::Open { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if *filter.read() == Filter::Open { "true" } else { "false" },
                    onmounted: move |evt| register_focus_mount(focus_mounts, sum_ids[0], evt),
                    onfocus: move |_| sum_focus.set(0),
                    onclick: move |_| {
                        cancel_link(want, link_pages, link_stamp);
                        filter.set(Filter::Open);
                    },
                    span { class: "fx-tile-label", "Open tasks" }
                    span { class: "fx-tile-value", "{open_count}" }
                    span { class: "fx-tile-caption", "Waiting for you" }
                    span { class: "fx-tile-bar", span { class: "fx-tile-fill fx-fill-open", style: format!("width: {}%;", 100 - pct) } }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    id: sum_ids[1],
                    class: if *filter.read() == Filter::Done { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if *filter.read() == Filter::Done { "true" } else { "false" },
                    onmounted: move |evt| register_focus_mount(focus_mounts, sum_ids[1], evt),
                    onfocus: move |_| sum_focus.set(1),
                    onclick: move |_| {
                        cancel_link(want, link_pages, link_stamp);
                        filter.set(Filter::Done);
                    },
                    span { class: "fx-tile-label", "Read" }
                    span { class: "fx-tile-value", "{done_count}" }
                    span { class: "fx-tile-caption", "Read so far" }
                    span { class: "fx-tile-bar", span { class: "fx-tile-fill fx-fill-done", style: format!("width: {}%;", pct) } }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    id: sum_ids[2],
                    class: if *filter.read() == Filter::All { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if *filter.read() == Filter::All { "true" } else { "false" },
                    onmounted: move |evt| register_focus_mount(focus_mounts, sum_ids[2], evt),
                    onfocus: move |_| sum_focus.set(2),
                    onclick: guarded_switch(dirty, pending_switch, switch_scope.clone(), move || {
                        cancel_link(want, link_pages, link_stamp);
                        filter.set(Filter::All);
                        area.set(None);
                    }),
                    span { class: "fx-tile-label", "All tasks" }
                    span { class: "fx-tile-value", "{total}" }
                    span { class: "fx-tile-caption", "{all_caption}" }
                    span { class: "fx-tile-bar", span { class: "fx-tile-fill fx-fill-all", style: "width: 100%;" } }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            if recovery {
                div { class: "fx-signin", role: "alert",
                    p { class: "fx-signin-title", "Choose a workspace" }
                    p { class: "fx-muted", "Your saved workspace is no longer valid. Choose a workspace to continue." }
                    button {
                        class: "fx-btn fx-btn-ghost",
                        onclick: move |_| refresh_task(state, selected, error, notice, gone, rows_stamp),
                        "Try again"
                    }
                }
            }
            if let Some(text) = inbox_notice_now.clone() {
                div { class: "fx-signin", role: "alert",
                    p { class: "fx-signin-title", "Not available here yet" }
                    p { class: "fx-muted", "{text}" }
                }
            }
            if stripe_denied && !recovery && !expired && origin_error.is_none() {
                div { class: "fx-signin", role: "alert",
                    p { class: "fx-signin-title", "Provider payments unavailable" }
                    p { class: "fx-muted", "This link is unavailable. It may belong to another workspace, or your role cannot configure provider payments." }
                }
            }
            if denied.is_some() {
                div { class: "fx-signin", role: "alert",
                    p { class: "fx-signin-title", "Area not available" }
                    p { class: "fx-muted", "{denied_line}" }
                    div { class: "fx-actions",
                        button {
                            class: "fx-btn fx-btn-ghost",
                            onclick: guarded_switch(dirty, pending_switch, switch_scope.clone(), move || {
                                inbox_denied.set(false);
                                insights_denied.set(false);
                                tasks_denied.set(false);
                                record_details_denied.set(false);
                                area.set(None);
                                gone.set(None);
                                focus_target(focus_mounts, TASKS_ID);
                            }),
                            "View all tasks"
                        }
                        if let Some(start) = start_term.clone() {
                            if let Some(label) = start_label.clone() {
                                button {
                                    class: "fx-btn fx-btn-ghost",
                                    aria_label: "Open start page: {label}",
                                    onclick: guarded_switch(dirty, pending_switch, switch_scope.clone(), move || {
                                        area.set(Some(start.clone()));
                                        gone.set(None);
                                        focus_target(focus_mounts, TASKS_ID);
                                    }),
                                    "Go to {label}"
                                }
                            }
                        }
                    }
                }
            }
            if !areas.is_empty() {
                section { class: "fx-tiles", aria_label: "Work areas",
                    onkeydown: move |evt| {
                        let key = evt.key();
                        let current = *area_focus.read();
                        if let Some(i) = rove(current, area_ids.len(), &key) {
                            evt.prevent_default();
                            area_focus.set(i);
                            focus_target(focus_mounts, &area_ids[i]);
                        }
                    },
                    for (i, (term, label, count, caption)) in areas.clone().into_iter().enumerate() {
                        button {
                            key: "{label}",
                            id: format!("fx-tile-area-{i}"),
                            class: if area_now.as_deref() == Some(term.as_str()) { "fx-tile fx-tile-active" } else { "fx-tile" },
                            aria_pressed: if area_now.as_deref() == Some(term.as_str()) { "true" } else { "false" },
                            aria_label: "Open area: {label}",
                            onmounted: move |evt| register_focus_mount(focus_mounts, &format!("fx-tile-area-{i}"), evt),
                            onfocus: move |_| area_focus.set(i),
                            onclick: guarded_switch(dirty, pending_switch, switch_scope.clone(), move || {
                                cancel_link(want, link_pages, link_stamp);
                                refresh_context_task(state, selected, error, notice, gone, rows_stamp);
                                projects_port.set(live_projects_port(
                                    state.read().3.clone(),
                                    state
                                        .read()
                                        .0
                                        .work_context()
                                        .and_then(|work| work.user_id().map(str::to_owned)),
                                ));
                                projects_bound.set(state.read().0.context().cloned());
                                people_port.set(live_people_port(state.read().3.clone()));
                                people_bound.set(state.read().0.context().cloned());
                                crm_port.set(live_crm_port(state.read().3.clone()));
                                engagement_port.set(live_engagement_port(state.read().3.clone()));
                                marketing_asset_port.set(live_marketing_asset_port(
                                    state.read().3.clone(),
                                    state
                                        .read()
                                        .0
                                        .work_context()
                                        .filter(|work| context_live(work))
                                        .and_then(|work| work.user_id().map(str::to_owned)),
                                ));
                                crm_bound.set(state.read().0.context().cloned());
                                area.set(Some(term.clone()));
                                focus_target(focus_mounts, TASKS_ID);
                            }),
                            span { class: "fx-tile-label", "{label}" }
                            span { class: "fx-tile-value", "{count}" }
                            span { class: "fx-tile-caption", "{caption}" }
                            span { class: "fx-tile-bar", span { class: "fx-tile-fill fx-fill-open", style: "width: 100%;" } }
                            span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                        }
                    }
                }
            }
            if !secs.is_empty() {
                section { class: "fx-tiles", aria_label: "Start page sections",
                    onkeydown: move |evt| {
                        let key = evt.key();
                        let current = *sec_focus.read();
                        if let Some(i) = rove(current, sec_ids.len(), &key) {
                            evt.prevent_default();
                            sec_focus.set(i);
                            focus_target(focus_mounts, &sec_ids[i]);
                        }
                    },
                    for (i, (term, label, caption)) in secs.clone().into_iter().enumerate() {
                        button {
                            key: "{term}",
                            id: format!("fx-tile-sec-{i}"),
                            class: if area_now.as_deref() == Some(term.as_str()) { "fx-tile fx-tile-active" } else { "fx-tile" },
                            aria_pressed: if area_now.as_deref() == Some(term.as_str()) { "true" } else { "false" },
                            aria_label: "Open area: {label}",
                            onmounted: move |evt| register_focus_mount(focus_mounts, &format!("fx-tile-sec-{i}"), evt),
                            onfocus: move |_| sec_focus.set(i),
                            onclick: guarded_switch(dirty, pending_switch, switch_scope.clone(), move || {
                                cancel_link(want, link_pages, link_stamp);
                                refresh_context_task(state, selected, error, notice, gone, rows_stamp);
                                projects_port.set(live_projects_port(
                                    state.read().3.clone(),
                                    state
                                        .read()
                                        .0
                                        .work_context()
                                        .and_then(|work| work.user_id().map(str::to_owned)),
                                ));
                                projects_bound.set(state.read().0.context().cloned());
                                people_port.set(live_people_port(state.read().3.clone()));
                                people_bound.set(state.read().0.context().cloned());
                                crm_port.set(live_crm_port(state.read().3.clone()));
                                engagement_port.set(live_engagement_port(state.read().3.clone()));
                                marketing_asset_port.set(live_marketing_asset_port(
                                    state.read().3.clone(),
                                    state
                                        .read()
                                        .0
                                        .work_context()
                                        .filter(|work| context_live(work))
                                        .and_then(|work| work.user_id().map(str::to_owned)),
                                ));
                                crm_bound.set(state.read().0.context().cloned());
                                area.set(Some(term.clone()));
                                focus_target(focus_mounts, TASKS_ID);
                            }),
                            span { class: "fx-tile-label", "{label}" }
                            span { class: "fx-tile-caption", "{caption}" }
                            span { class: "fx-tile-bar", span { class: "fx-tile-fill fx-fill-open", style: "width: 100%;" } }
                            span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                        }
                    }
                }
                fieldset { class: "fx-choice",
                    legend { "Start page" }
                    label {
                        input {
                            r#type: "radio",
                            name: "fx-start-section",
                            value: "",
                            checked: draft_choice.is_none(),
                            onchange: move |evt| {
                                let value = evt.value();
                                draft.set(if value.is_empty() { None } else { Some(value) });
                            },
                        }
                        " None"
                    }
                    for section in sections.clone() {
                        label { key: "{section.id()}",
                            input {
                                r#type: "radio",
                                name: "fx-start-section",
                                value: "{section.id()}",
                                checked: draft_choice.as_deref() == Some(section.id()),
                                onchange: move |evt| {
                                    let value = evt.value();
                                    draft.set(if value.is_empty() { None } else { Some(value) });
                                },
                            }
                            " {section.label()}"
                        }
                    }
                    button {
                        class: "fx-btn",
                        onclick: move |_| save_choice(state, draft, draft_origin, draft_base, choice_message, rows_stamp),
                        "Save start page"
                    }
                    if let Some(text) = choice_message.read().clone() {
                        p { class: "fx-notice", role: "status", aria_live: "polite", "{text}" }
                    }
                }
            }
            if let Some(message) = origin_error.clone() {
                RetryState {
                    title: "Couldn't load tasks".to_owned(),
                    message: message,
                    retry_label: "Try again".to_owned(),
                    on_retry: context_retry.clone(),
                    busy: false,
                }
            }
            if let Some(message) = notice_now.clone() {
                p { class: "fx-notice", role: "status", aria_live: "polite", "{message}" }
            }
            main { class: "fx-main",
                if stripe_on {
                    div { key: "stripe-{mount_stamp}",
                        PosProviderPaymentsView { port: pos.clone(), slug: panel_slug.clone() }
                    }
                }
                if fin_on {
                    div { key: "finance-{mount_stamp}",
                        FinancePanel { key: "{panel_slug}:{active_id:?}", port: finance.clone(), slug: panel_slug.clone(), record: active_record.clone() }
                    }
                }
                if sales_on {
                    div { key: "sales-{mount_stamp}",
                        SalesPanel { port: sales.clone(), crm: crm.clone(), engagement: engagement.clone(), candidate_read, candidate_cost, slug: panel_slug.clone(), record: active_sales_record.clone() }
                    }
                }
                if assets_on {
                    div { key: "assets-{mount_stamp}",
                        AssetsPanel { port: assets.clone(), slug: panel_slug.clone() }
                    }
                }
                if pos_on && !stripe_on {
                    div { key: "pos-{mount_stamp}",
                        PosPanel { port: pos.clone(), slug: panel_slug.clone(), record: active_pos_record.clone() }
                    }
                }
                if projects_on {
                    div { key: "projects-{mount_stamp}",
                        ProjectsPanel { port: projects.clone(), slug: panel_slug.clone() }
                    }
                }
                if support_on {
                    div { key: "support-{mount_stamp}",
                        SupportPanel { port: support.clone(), slug: panel_slug.clone(), record: active_support_record.clone() }
                    }
                }
                if mfg_on {
                    div { key: "manufacturing-{mount_stamp}",
                        ManufacturingPanel { port: manufacturing.clone(), slug: panel_slug.clone(), record: active_manufacturing_record.clone() }
                    }
                }
                if pms_on {
                    div { key: "pms-{mount_stamp}",
                        PmsPanel { port: pms.clone(), slug: panel_slug.clone(), frontdesk: pms_frontdesk, cashier: pms_cashier, rooms: pms_rooms, housekeeping: pms_housekeeping, audit: pms_audit, reservations: pms_reservations, choices: pms_choices.clone(), locations: pms_locations.clone() }
                    }
                }
                if crm_on {
                    div { key: "crm-{mount_stamp}",
                        CrmWindow { port: crm.clone(), engagement: engagement.clone(), slug: panel_slug.clone(), destination: active_crm, candidate_read, candidate_write, candidate_cost, can_handoff, actor_id: actor_id.clone() }
                    }
                }
                if crm_on && candidate_read {
                    div { key: "marketing-assets-{mount_stamp}",
                        erpx_marketing_product_ui::MarketingAssetsPanel { port: marketing_asset.clone(), can_write: candidate_write, selected_asset: marketing_selected }
                    }
                }
                if customer_on {
                    div { key: "customer-{mount_stamp}",
                        CustomerPanel { port: customer.clone(), slug: panel_slug.clone() }
                    }
                }
                if legal_on {
                    div { key: "legal-{mount_stamp}",
                        LegalPanel { port: legal.clone(), slug: panel_slug.clone(), scope: people_key(&held_now) }
                    }
                }
                if portal_on {
                    div { key: "portal-{mount_stamp}",
                        PortalPanel { port: portal.clone(), slug: panel_slug.clone() }
                    }
                }
                if legal_portal_on {
                    div { key: "legal-portal-{mount_stamp}",
                        LegalPortalPanel { port: legal_portal.clone(), slug: panel_slug.clone() }
                    }
                }
                if quality_on {
                    div { key: "quality-{mount_stamp}",
                        QualityPanel { port: quality.clone() }
                    }
                }
                if admin_on {
                    div { key: "admin-{mount_stamp}",
                        AdminPanel { port: admin.clone(), slug: panel_slug.clone(), operations: active_admin_operations }
                    }
                }
                if account_on {
                    div { key: "account-{mount_stamp}",
                        if let Some(route) = account_route.clone() {
                            AccountPanel { port: account.clone(), route: route }
                        }
                    }
                }
                if it_on {
                    div { key: "it-{mount_stamp}",
                        ItPanel { port: it.clone(), slug: panel_slug.clone() }
                    }
                }
                if people_on {
                    div { key: "people-{people_stamp}",
                        PeoplePanel { port: people.clone(), slug: panel_slug.clone() }
                    }
                }
                if supply_on {
                    div { key: "supply-{mount_stamp}",
                        SupplyPanel { port: supply.clone(), slug: panel_slug.clone() }
                    }
                }
                if learn_on {
                    div { key: "learn-{learn_stamp}",
                        LearnPanel { port: learn.clone(), slug: panel_slug.clone() }
                    }
                }
                if recruit_on {
                    div { key: "recruit-{mount_stamp}",
                        RecruitPanel { port: recruit.clone(), slug: panel_slug.clone(), record: active_recruit_record.clone() }
                    }
                }
                if service_on {
                    div { key: "service-{mount_stamp}",
                        ServicePanel { port: service.clone(), slug: panel_slug.clone(), record: active_service_record.clone() }
                    }
                }
                if apps_on {
                    div { key: "apps-{mount_stamp}-{version}",
                        AppsPanel { port: apps.clone(), slug: panel_slug.clone(), role: role.clone(), choice: choice.clone() }
                    }
                }
                if booking_on {
                    div { key: "booking-{mount_stamp}",
                        BookingPanel { port: booking.clone(), slug: panel_slug.clone() }
                    }
                }
                if agent_on {
                    div { key: "agent-{mount_stamp}",
                        AgentPanel { port: agent.clone(), workspace_port: agent_workspace.clone(), slug: panel_slug.clone(), work: work.clone() }
                    }
                }
                if commercial_on {
                    div { key: "commercial-{mount_stamp}-{ports_now}",
                        CommercialPanel { port: commercial.clone() }
                    }
                }
                if catalog_on {
                    div { key: "catalogue-{mount_stamp}",
                        CataloguePanel { work: work.clone(), preference: held_preference.clone() }
                    }
                }
                if insights_on {
                    div { key: "insights-{mount_stamp}",
                        InsightsPanel { port: apps.clone(), slug: panel_slug.clone() }
                    }
                }
                if tasks_index_on {
                    div { key: "tasks-index-{mount_stamp}",
                        TasksIndexPanel { work: work.clone() }
                    }
                }
                if record_details_index_on {
                    div { key: "record-details-index-{mount_stamp}",
                        RecordDetailsIndexPanel { work: work.clone() }
                    }
                }
                if !fin_on && !sales_on && !assets_on && !pos_on && !stripe_on && !projects_on && !support_on && !mfg_on && !pms_on && !crm_on && !customer_on && !legal_on && !legal_portal_on && !quality_on && !admin_on && !portal_on && !it_on && !people_on && !supply_on && !learn_on && !recruit_on && !service_on && !apps_on && !booking_on && !agent_on && !commercial_on && !catalog_on && !insights_on && !tasks_index_on && !record_details_index_on && !account_on {
                section { class: "fx-card fx-inbox", aria_label: "Inbox",
                    div { class: "fx-inbox-head",
                        h2 { id: TASKS_ID, tabindex: "-1", class: "fx-h2", onmounted: move |evt| register_focus_mount(focus_mounts, TASKS_ID, evt), "Tasks" }
                        p { class: "fx-muted fx-inbox-meta", "{meta}" }
                        if let Some(line) = checked_line.clone() {
                            p { class: "fx-muted fx-last-checked", "{line}" }
                        }
                        if let Some(line) = probe_text.clone() {
                            p { class: "fx-muted fx-last-checked", "{line}" }
                        }
                        if let Some(term) = area_now.clone() {
                            p { class: "fx-muted", "Area: {term}" }
                        }
                    }
                    if expired {
                        div { class: "fx-signin", role: "alert",
                            p { class: "fx-signin-title", "Sign-in required" }
                            p { class: "fx-muted", "{SIGN_IN_TEXT}" }
                            button {
                                class: "fx-btn fx-btn-ghost",
                                onclick: move |_| refresh_task(state, selected, error, notice, gone, rows_stamp),
                                "Try again"
                            }
                        }
                    }
                    if company_switch {
                        AppsWorkspaceChoiceView { port: choice.clone(), role: role.clone(), on_activate: Callback::new(move |_| refresh_context_task(state, selected, error, notice, gone, rows_stamp)), epoch: choice_epoch, open: true }
                    }
                    if conflict && !company_switch {
                        if let Some(message) = conflict_message.clone() {
                            RetryState {
                                title: "Couldn't load tasks".to_owned(),
                                message: message,
                                retry_label: "Try again".to_owned(),
                                on_retry: context_retry.clone(),
                                busy: false,
                            }
                        }
                    }
                    if let Some(message) = load_retry.clone() {
                        RetryState {
                            title: "Couldn't load tasks".to_owned(),
                            message: message,
                            retry_label: "Try again".to_owned(),
                            on_retry: retry.clone(),
                            busy: false,
                        }
                    }
                    if rows_ok && gone.read().is_some() {
                        div { class: "fx-signin", role: "alert",
                            p { class: "fx-signin-title", "Task not found" }
                            p { class: "fx-muted", "{TASK_GONE_TEXT}" }
                            button {
                                class: "fx-btn fx-btn-ghost",
                                onclick: guarded_switch(dirty, pending_switch, switch_scope.clone(), move || {
                                    filter.set(Filter::All);
                                    query.set(String::new());
                                    pending.set(None);
                                    live.set(String::new());
                                    composing.set(false);
                                    area.set(None);
                                    gone.set(None);
                                }),
                                "View all tasks"
                            }
                        }
                    }
                    div { class: "fx-search",
                        label { r#for: "fx-query", "Search tasks" }
                        input {
                            id: "fx-query",
                            class: "fx-input",
                            r#type: "search",
                            aria_label: "Search tasks",
                            placeholder: "Title, team or reference",
                            value: "{query_text}",
                            oninput: move |evt| {
                                cancel_link(want, link_pages, link_stamp);
                                let value = evt.value();
                                live.set(value.clone());
                                pending.set(Some(value.clone()));
                                let current = query.read().clone();
                                query.set(commit_input(&current, *composing.read(), &value));
                            },
                            oncompositionstart: move |_| composing.set(true),
                            oncompositionend: move |_| {
                                composing.set(false);
                                let current = query.read().clone();
                                let saved = pending.read().clone();
                                pending.set(None);
                                let committed = commit_composed(&current, saved.as_deref());
                                live.set(committed.clone());
                                query.set(committed);
                            },
                            onblur: move |_| {
                                let current = query.read().clone();
                                let saved = pending.read().clone();
                                let is_composing = *composing.read();
                                if let Some(committed) =
                                    finish_on_blur(&current, is_composing, saved.as_deref())
                                {
                                    composing.set(false);
                                    pending.set(None);
                                    live.set(committed.clone());
                                    query.set(committed);
                                }
                            },
                        }
                    }
                    if shown.is_empty() {
                        EmptyState {
                            title: empty_title.to_owned(),
                            detail: Some(empty_text.to_owned()),
                            action_label: view_label.clone(),
                            on_action: view_all.clone(),
                        }
                    }
                    ul {
                        class: "fx-list",
                        onkeydown: move |evt| {
                            match evt.key() {
                                Key::Named(NamedKey::ArrowDown) => {
                                    evt.prevent_default();
                                    let bound = rows_stamp.read().clone();
                                    let now_stamp = stamp_of(state.read().0.work_context());
                                    let rows_now = visible_rows(
                                        snapshot(state.read().0.items()),
                                        bound.as_ref(),
                                        now_stamp.as_ref(),
                                    );
                                    let vis_now = visible(&rows_now, *filter.read(), &query.read());
                                    let step_rows = {
                                        let guard = state.read();
                                        denied_selection(
                                            &vis_now,
                                            visible_area(
                                                area.read().as_deref(),
                                                guard.0.work_context(),
                                                guard.0.preference(),
                                            )
                                            .as_deref(),
                                            denied_area(
                                                area.read().as_deref(),
                                                guard.0.work_context(),
                                                guard.0.preference(),
                                            )
                                            .as_deref(),
                                            active_id,
                                        )
                                        .0
                                    };
                                    let next = step(&step_rows, active_id, true);
                                    selected.set(next);
                                    gone.set(None);
                                    cancel_link(want, link_pages, link_stamp);
                                    if let Some(id) = next {
                                        focus_target(focus_mounts, &row_id(id));
                                    }
                                }
                                Key::Named(NamedKey::ArrowUp) => {
                                    evt.prevent_default();
                                    let bound = rows_stamp.read().clone();
                                    let now_stamp = stamp_of(state.read().0.work_context());
                                    let rows_now = visible_rows(
                                        snapshot(state.read().0.items()),
                                        bound.as_ref(),
                                        now_stamp.as_ref(),
                                    );
                                    let vis_now = visible(&rows_now, *filter.read(), &query.read());
                                    let step_rows = {
                                        let guard = state.read();
                                        denied_selection(
                                            &vis_now,
                                            visible_area(
                                                area.read().as_deref(),
                                                guard.0.work_context(),
                                                guard.0.preference(),
                                            )
                                            .as_deref(),
                                            denied_area(
                                                area.read().as_deref(),
                                                guard.0.work_context(),
                                                guard.0.preference(),
                                            )
                                            .as_deref(),
                                            active_id,
                                        )
                                        .0
                                    };
                                    let next = step(&step_rows, active_id, false);
                                    selected.set(next);
                                    gone.set(None);
                                    cancel_link(want, link_pages, link_stamp);
                                    if let Some(id) = next {
                                        focus_target(focus_mounts, &row_id(id));
                                    }
                                }
                                Key::Named(NamedKey::Home) => {
                                    evt.prevent_default();
                                    if let Some(row) = shown_ids.first() {
                                        let id = *row;
                                        selected.set(Some(id));
                                        gone.set(None);
                                        cancel_link(want, link_pages, link_stamp);
                                        focus_target(focus_mounts, &row_id(id));
                                    }
                                }
                                Key::Named(NamedKey::End) => {
                                    evt.prevent_default();
                                    if let Some(row) = shown_ids.last() {
                                        let id = *row;
                                        selected.set(Some(id));
                                        gone.set(None);
                                        cancel_link(want, link_pages, link_stamp);
                                        focus_target(focus_mounts, &row_id(id));
                                    }
                                }
                                _ => {}
                            }
                        },
                        for row in shown.clone() {
                            li { key: "{row.id}",
                                button {
                                    id: row_id(row.id),
                                    onmounted: move |evt| { let rid = row_id(row.id); register_focus_mount(focus_mounts, &rid, evt) },
                                    class: if Some(row.id) == active_id { "fx-row fx-row-selected" } else { "fx-row" },
                                    aria_current: if Some(row.id) == active_id { "true" } else { "false" },
                                    aria_label: format!("{}, {}, {}", row.title, row.context, if row.done { "Read" } else if row.pending { "Pending" } else { "Open" }),
                                    onclick: move |_| {
                                        cancel_link(want, link_pages, link_stamp);
                                        selected.set(Some(row.id));
                                        gone.set(None);
                                    },
                                    span {
                                        class: if row.done { "fx-check fx-check-done" } else { "fx-check" },
                                        aria_hidden: "true",
                                        if row.done { "OK" } else { "" }
                                    }
                                    span { class: "fx-row-text",
                                        span { class: if row.done { "fx-row-title fx-done-text" } else { "fx-row-title" }, "{row.title}" }
                                        span { class: "fx-row-context", "{row.context}" }
                                    }
                                    span {
                                        class: if row.done { "fx-chip fx-chip-done" } else { "fx-chip fx-chip-open" },
                                        if row.done { "Read" } else if row.pending { "Pending" } else { "Open" }
                                    }
                                }
                                if let Some(link) = legal_window_href(&row, &panel_slug, &legal_scope).filter(|_| legal_allowed) {
                                    a {
                                        class: "fx-btn fx-btn-ghost",
                                        href: "{link}",
                                        target: "_blank",
                                        rel: "noopener noreferrer",
                                        aria_label: "Open legal record in new window: {row.title}",
                                        "Open legal record"
                                    }
                                } else if let Some(url) = fallback_href(&row) {
                                    a {
                                        class: "fx-btn fx-btn-ghost",
                                        href: "{url}",
                                        aria_label: "Open task: {row.title}",
                                        "Open task"
                                    }
                                }
                            }
                        }
                    }
                    if partial {
                        button {
                            class: "fx-btn fx-btn-ghost",
                            onclick: move |_| {
                                let bound = rows_stamp.read().clone();
                                let now_stamp = stamp_of(state.read().0.work_context());
                                if rows_visible(bound.as_ref(), now_stamp.as_ref()) {
                                    let mut state = state;
                                    match state.write().0.load_more() {
                                        Ok(_) => error.set(None),
                                        Err(message) => error.set(Some(message)),
                                    }
                                }
                            },
                            "Load more"
                        }
                    }
                }
                }
                if !fin_on && !sales_on && !assets_on && !pos_on && !stripe_on && !projects_on && !support_on && !mfg_on && !pms_on && !crm_on && !customer_on && !legal_on && !legal_portal_on && !quality_on && !admin_on && !portal_on && !it_on && !people_on && !supply_on && !learn_on && !recruit_on && !service_on && !apps_on && !booking_on && !agent_on && !commercial_on && !catalog_on && !tasks_index_on && !record_details_index_on && !account_on {
                aside { class: "fx-card fx-detail", aria_label: "Selected task",
                    p { class: "fx-eyebrow fx-eyebrow-dark", "Selected task" }
                    if active.is_none() {
                        p { class: "fx-muted", "Select a task from the inbox to see its details here." }
                    }
                    if active.is_some() {
                        h3 { class: "fx-detail-title", "{active_title}" }
                        p { class: "fx-detail-context", "{active_context}" }
                        p {
                            class: if active_done { "fx-chip fx-chip-done" } else { "fx-chip fx-chip-open" },
                            if active_done { "Read" } else if active_pending { "Pending" } else { "Open" }
                        }
                        div { class: "fx-progress", aria_hidden: "true",
                            span { class: "fx-progress-fill", style: format!("width: {}%;", pct) }
                        }
                        p { class: "fx-muted", "{progress}" }
                        if expired {
                            p { class: "fx-signin-required", role: "alert", "{SIGN_IN_TEXT}" }
                        }
                        if let Some(message) = detail_error.clone() {
                            p { class: "fx-error", role: "alert", "{message}" }
                        }
                        div { class: "fx-actions",
                            if let Some(link) = active_legal.clone() {
                                a {
                                    class: "fx-btn fx-btn-primary",
                                    href: "{link}",
                                    target: "_blank",
                                    rel: "noopener noreferrer",
                                    aria_label: "Open legal record in new window: {active_title}",
                                    "Open legal record"
                                }
                            } else if let Some(url) = active_href.clone() {
                                a {
                                    class: "fx-btn fx-btn-primary",
                                    href: "{url}",
                                    aria_label: "Open task: {active_title}",
                                    "Open task"
                                }
                            }
                            button {
                                class: "fx-btn fx-btn-primary",
                                disabled: active_done || active_pending,
                                onclick: move |_| {
                                    if let Some(id) = active_id {
                                        complete_task(state, id, false, selected, drawer_open, error, notice, focus_mounts);
                                    }
                                },
                                if active_done { "Read" } else { "Mark read" }
                            }
                            if let Some(id) = retry_target {
                                button {
                                    id: retry_id(id),
                                    class: "fx-btn fx-btn-ghost",
                                    aria_label: "Retry mark read: {active_title}",
                                    onclick: move |_| {
                                        complete_task(state, id, true, selected, drawer_open, error, notice, focus_mounts);
                                    },
                                    "Retry"
                                }
                            }
                            button {
                                id: REVIEW_ID,
                                class: "fx-btn fx-btn-ghost",
                                disabled: active_id.is_none(),
                                onmounted: move |evt| register_focus_mount(focus_mounts, REVIEW_ID, evt),
                                onclick: move |_| {
                                    error.set(None);
                                    drawer_open.set(true);
                                    let stamp = open_drawer(focus_mounts);
                                    defer_after_paints(move || focus_deferred(focus_mounts, stamp, DRAWER_CLOSE_ID));
                                    drawer_focus.set(0);
                                },
                                "Review task"
                            }
                        }
                    }
                }
                }
            }
            if rows_ok && *drawer_open.read() && !fin_on && !sales_on && !assets_on && !pos_on && !stripe_on && !projects_on && !support_on && !mfg_on && !pms_on && !crm_on && !customer_on && !legal_on && !legal_portal_on && !quality_on && !admin_on && !portal_on && !it_on && !people_on && !supply_on && !learn_on && !recruit_on && !service_on && !apps_on && !booking_on && !agent_on && !commercial_on && !tasks_index_on && !record_details_index_on && !account_on {
                div {
                    class: "fx-backdrop",
                    aria_hidden: "true",
                    onclick: move |_| close_drawer(drawer_open, focus_mounts),
                }
                aside {
                    class: "fx-drawer",
                    role: "dialog",
                    aria_modal: "true",
                    aria_label: "Review task",
                    onkeydown: move |evt| {
                        if evt.key() == Key::Named(NamedKey::Escape) {
                            close_drawer(drawer_open, focus_mounts);
                        }
                        if evt.key() == Key::Named(NamedKey::Tab) {
                            evt.prevent_default();
                            let targets = if active_pending {
                                drawer_targets_for(active_done, active_pending)
                            } else {
                                drawer_targets(active_done)
                            };
                            let next = trap_next(
                                *drawer_focus.read(),
                                targets.len(),
                                evt.modifiers().contains(Modifiers::SHIFT),
                            );
                            drawer_focus.set(next);
                            if let Some(id) = targets.get(next) {
                                focus_target(focus_mounts, id);
                            }
                        }
                    },
                    div { class: "fx-drawer-head",
                        div {
                            p { class: "fx-eyebrow fx-eyebrow-dark", "Review task" }
                            h2 { class: "fx-h2", "{active_title}" }
                        }
                        button {
                            class: "fx-close",
                            id: DRAWER_CLOSE_ID,
                            aria_label: "Close review",
                            autofocus: true,
                            onmounted: move |evt| register_focus_mount(focus_mounts, DRAWER_CLOSE_ID, evt),
                            onfocus: move |_| drawer_focus.set(0),
                            onclick: move |_| close_drawer(drawer_open, focus_mounts),
                            "×"
                        }
                    }
                    div { class: "fx-drawer-body",
                        p {
                            class: if active_done { "fx-chip fx-chip-done" } else { "fx-chip fx-chip-open" },
                            if active_done { "Read" } else if active_pending { "Pending" } else { "Open" }
                        }
                        div { class: "fx-field",
                            span { class: "fx-label", "Context" }
                            p { class: "fx-detail-context", "{active_context}" }
                        }
                        if expired {
                            p { class: "fx-signin-required", role: "alert", "{SIGN_IN_TEXT}" }
                        }
                        if let Some(message) = detail_error.clone() {
                            p { class: "fx-error", role: "alert", "{message}" }
                        }
                    }
                    div { class: "fx-drawer-foot",
                        button {
                            class: "fx-btn fx-btn-ghost",
                            id: DRAWER_CANCEL_ID,
                            onmounted: move |evt| register_focus_mount(focus_mounts, DRAWER_CANCEL_ID, evt),
                            onfocus: move |_| drawer_focus.set(1),
                            onclick: move |_| close_drawer(drawer_open, focus_mounts),
                            "Cancel"
                        }
                        if let Some(id) = retry_target {
                            button {
                                class: "fx-btn fx-btn-ghost",
                                id: DRAWER_RETRY_ID,
                                aria_label: "Retry mark read: {active_title}",
                                onmounted: move |evt| register_focus_mount(focus_mounts, DRAWER_RETRY_ID, evt),
                                onfocus: move |_| drawer_focus.set(2),
                                onclick: move |_| {
                                    complete_task(state, id, true, selected, drawer_open, error, notice, focus_mounts);
                                },
                                "Retry"
                            }
                        }
                        button {
                            class: "fx-btn fx-btn-primary",
                            id: DRAWER_DONE_ID,
                            disabled: active_done || active_pending,
                            onmounted: move |evt| register_focus_mount(focus_mounts, DRAWER_DONE_ID, evt),
                            onfocus: move |_| drawer_focus.set(if active_pending { 3 } else { 2 }),
                            onclick: move |_| {
                                if let Some(id) = active_id {
                                    complete_task(state, id, false, selected, drawer_open, error, notice, focus_mounts);
                                }
                            },
                            if active_done { "Read" } else { "Mark read" }
                        }
                    }
                }
            }
        }
    }
}
