use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{ApplicationDetail, ApplicationDocumentContext, Candidate, ERASED_CANDIDATE_LABEL, HireConsume, HireHandoff, HireHandoffDetail, HireHandoffQueueRow, HirePayGroupCreate, HirePayGroupOption, HirePersonMatch, HireWorkspace, Offer, RecruitError, RecruitPort};
use crate::offers::{offer_status_label};
use crate::shared::{CSS, RecPort, Row, View, amount_label, conflict_blocked, error_line, fail_block, flight_stamp, head, held_locked, held_uncertain, held_without_error, hide_pending, join_bits, mint_proposal_key, not_found, scope_key, stamp_guard, view};

pub fn hire_handoff_view<'a>(
    pending: bool,
    value: Option<&'a Result<Option<HireHandoffDetail>, RecruitError>>,
    want: Option<&str>,
) -> View<'a, Option<HireHandoffDetail>> {
    if pending {
        return View::Wait;
    }
    match view(value) {
        View::Ready(option) => {
            let stale = option
                .as_ref()
                .is_some_and(|detail| want != Some(detail.id.as_str()));
            if stale {
                View::Wait
            } else {
                View::Ready(option)
            }
        }
        other => other,
    }
}

pub fn hire_workspace_view<'a>(
    pending: bool,
    value: Option<&'a Result<Option<HireWorkspace>, RecruitError>>,
    want: Option<&str>,
) -> View<'a, Option<HireWorkspace>> {
    if pending {
        return View::Wait;
    }
    match view(value) {
        View::Ready(option) => {
            let stale = option
                .as_ref()
                .is_some_and(|workspace| want != Some(workspace.handoff.id.as_str()));
            if stale {
                View::Wait
            } else {
                View::Ready(option)
            }
        }
        other => other,
    }
}

pub fn embedded_handoff_denied(error: Option<&RecruitError>) -> bool {
    matches!(error, Some(RecruitError::Forbidden))
}

pub fn hire_handoff_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

pub fn handoff_status_label(status: &str) -> String {
    match status {
        "open" => "Open".to_owned(),
        other => other.to_owned(),
    }
}

pub fn handoff_line(handoff: &HireHandoff) -> String {
    format!(
        "Accepted offer version {} · {}",
        handoff.source_offer_version,
        handoff_status_label(&handoff.status)
    )
}

pub fn hire_handoff_consumed_label(consumed: bool) -> &'static str {
    if consumed {
        "Consumed by People"
    } else {
        "Waiting for People"
    }
}

pub fn hire_handoff_row(row: &HireHandoffQueueRow) -> Row {
    Row {
        id: row.id.clone(),
        title: if row.candidate_status == "erased" {
            ERASED_CANDIDATE_LABEL.to_owned()
        } else {
            row.legal_name.clone()
        },
        sub: join_bits(&[
            &row.job_title,
            &hire_handoff_consumed_label(row.consumed).to_owned(),
        ]),
        amount: amount_label(row.base_amount_minor, &row.currency),
    }
}

pub fn hire_handoff_rows(rows: &[HireHandoffQueueRow]) -> Vec<Row> {
    rows.iter().map(hire_handoff_row).collect()
}

pub const HIRE_DELIVERY_NOTICE: &str = "Offer files remain read only until the original HR hire delivery is confirmed. Existing documents remain available. ไฟล์ข้อเสนอยังคงอ่านได้อย่างเดียวจนกว่าจะยืนยันการรับมอบผู้เข้าทำงานเดิมโดย HR เอกสารเดิมยังคงเปิดอ่านได้";

pub fn hire_delivery_notice(
    ctx: &ApplicationDocumentContext,
    detail: &ApplicationDetail,
) -> Option<&'static str> {
    let accepted = detail
        .offer
        .as_ref()
        .is_some_and(|offer| offer.status == "accepted");
    (accepted
        && ctx.can_manage_documents == Some(true)
        && ctx.offer_documents_editable == Some(false))
    .then_some(HIRE_DELIVERY_NOTICE)
}

pub fn hire_purchase_allows(purchase: Option<&crate::port::HirePurchase>, new_work: bool) -> bool {
    match purchase {
        None => true,
        Some(found) => {
            if new_work {
                found.new_work
            } else {
                found.settle_existing
            }
        }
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
        if !crate::port::HIRE_PAY_GROUP_FREQUENCIES.contains(&self.frequency.trim()) {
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
        if !method.is_empty() && !crate::port::HIRE_PRORATION_METHODS.contains(&method) {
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

pub fn hire_pay_group_key() -> Option<String> {
    mint_proposal_key("rec-hire-pay-group-")
}

pub fn hire_consume_key() -> Option<String> {
    mint_proposal_key("rec-hire-consume-")
}

fn hire_key_ok(key: &str, prefix: &str) -> bool {
    key.starts_with(prefix) && (8..=180).contains(&key.len())
}

pub fn plan_hire_pay_group_create(
    current: &Option<HirePayGroupDraft>,
    workspace: &HireWorkspace,
    form: &HirePayGroupForm,
) -> Option<HirePayGroupDraft> {
    let req = form.request(workspace)?;
    if let Some(held) = current {
        if held.req == req && hire_key_ok(&held.key, "rec-hire-pay-group-") {
            return Some(held.clone());
        }
    }
    let key = hire_pay_group_key()?;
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
        if held.req == req && hire_key_ok(&held.key, "rec-hire-consume-") {
            return Some(held.clone());
        }
    }
    let key = hire_consume_key()?;
    Some(HireConsumeDraft { req, key })
}

fn hire_handoff_detail_view(detail: &HireHandoffDetail) -> Element {
    rsx! {
        if detail.candidate_status == "erased" {
            p { class: "rec-blocker", role: "alert",
                "This candidate contact has been erased. Original decisions and audit evidence remain."
            }
        }
        dl { class: "rec-fields",
            if detail.candidate_status != "erased" {
                div { class: "rec-field", dt { "Candidate" } dd { "{detail.legal_name}" } }
                div { class: "rec-field", dt { "Email" } dd { "{detail.email}" } }
                if let Some(phone) = &detail.phone {
                    div { class: "rec-field", dt { "Phone" } dd { "{phone}" } }
                }
            }
            div { class: "rec-field", dt { "Job title" } dd { "{detail.job_title}" } }
            div { class: "rec-field", dt { "Start date" } dd { "{detail.start_date}" } }
            div { class: "rec-field", dt { "Base amount" } dd { "{amount_label(detail.base_amount_minor, &detail.currency)}" } }
            div { class: "rec-field", dt { "Offer" } dd { "{detail.offer_id} · version {detail.offer_version} · {offer_status_label(&detail.offer_status)}" } }
            div { class: "rec-field", dt { "Candidate status" } dd { "{detail.candidate_status}" } }
            div { class: "rec-field", dt { "Candidate version" } dd { "{detail.candidate_version}" } }
            div { class: "rec-field", dt { "Retention until" } dd { "{detail.retention_until}" } }
            div { class: "rec-field", dt { "State" } dd { "{handoff_status_label(&detail.status)}" } }
        }
        p { class: "rec-muted", "Company HR completes onboarding in People. Consume this accepted hire below, or review it in People." }
    }
}

fn hire_workspace_detail(workspace: &HireWorkspace) -> Element {
    let handoff = &workspace.handoff;
    rsx! {
        dl { class: "rec-fields",
            div { class: "rec-field", dt { "Candidate" } dd { "{handoff.legal_name}" } }
            div { class: "rec-field", dt { "Email" } dd { "{handoff.email}" } }
            div { class: "rec-field", dt { "Job title" } dd { "{handoff.job_title}" } }
            div { class: "rec-field", dt { "Base amount" } dd { "{amount_label(handoff.base_amount_minor, &handoff.currency)}" } }
            div { class: "rec-field", dt { "Start date" } dd { "{handoff.start_date}" } }
            div { class: "rec-field", dt { "Offer version" } dd { "{handoff.offer_version}" } }
            div { class: "rec-field", dt { "Candidate version" } dd { "{handoff.candidate_version}" } }
        }
        if !workspace.pay_groups.is_empty() {
            div { class: "rec-rows",
                for group in workspace.pay_groups.clone() {
                    div { key: "{group.id}", class: "rec-row rec-row-static",
                        span {
                            span { class: "rec-row-title", "{group.name}" }
                            span { class: "rec-row-sub", "{group.frequency}" }
                        }
                        span { class: "rec-row-amount", "{group.currency}" }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HireWorkspaceActions(port: Arc<dyn RecruitPort>, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", scope_key("", &port));
    rsx! {
        HireWorkspaceActionsBodyView { key: "{scope}", port: RecPort(port), id: id }
    }
}

#[component]
fn HireWorkspaceActionsBodyView(port: RecPort, id: String) -> Element {
    hire_workspace_actions_body(port.0, id)
}

#[allow(non_snake_case)]
fn hire_workspace_actions_body(port: Arc<dyn RecruitPort>, id: String) -> Element {
    let want = id.clone();
    let ws_port = port.clone();
    let workspace = use_resource(move || {
        let p = ws_port.clone();
        let want = want.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = if want.trim().is_empty() {
                Ok(None)
            } else {
                p.get_hire_workspace(&want).await
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut pg_name = use_signal(String::new);
    let mut pg_country = use_signal(String::new);
    let mut pg_currency = use_signal(String::new);
    let mut pg_frequency = use_signal(|| "monthly".to_owned());
    let mut pg_timezone = use_signal(String::new);
    let mut pg_overtime = use_signal(String::new);
    let mut pg_proration = use_signal(String::new);
    let mut pg_draft = use_signal(|| None::<HirePayGroupDraft>);
    let pg_port = port.clone();
    let pg_create = use_resource(move || {
        let p = pg_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = pg_draft.read().clone();
            let outcome = match current {
                Some(draft) => p.create_hire_pay_group(&draft.req, &draft.key).await.map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut cs_group = use_signal(String::new);
    let mut cs_country = use_signal(String::new);
    let mut cs_person = use_signal(String::new);
    let mut cs_evidence = use_signal(String::new);
    let mut cs_draft = use_signal(|| None::<HireConsumeDraft>);
    let cs_port = port.clone();
    let cs_create = use_resource(move || {
        let p = cs_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = cs_draft.read().clone();
            let outcome = match current {
                Some(draft) => p.consume_hire_handoff(&draft.req, &draft.key).await.map(Some),
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let refresh_workspace = Callback::new(move |_: ()| {
        pg_draft.set(None);
        cs_draft.set(None);
        let mut r = workspace;
        r.restart();
        let mut p = pg_create;
        p.restart();
        let mut c = cs_create;
        c.restart();
    });
    let retry_pay_group = Callback::new(move |_: ()| {
        let mut r = pg_create;
        r.restart();
    });
    let retry_consume = Callback::new(move |_: ()| {
        let mut r = cs_create;
        r.restart();
    });
    let workspace_pending = *workspace.state().read() == UseResourceState::Pending;
    let got = workspace.read();
    let ws_now =
        match hire_workspace_view(workspace_pending, (*got).as_ref(), Some(id.trim())) {
            View::Ready(Some(found)) => Some(found.clone()),
            _ => None,
        };
    let pg_draft_now = pg_draft.read().clone();
    let pg_pending = *pg_create.state().read() == UseResourceState::Pending;
    let got_pg = pg_create.read();
    let pg_saved = hide_pending(
        pg_pending,
        match view((*got_pg).as_ref()) {
            View::Ready(Some(receipt)) => pg_draft_now
                .as_ref()
                .filter(|draft| receipt.handoff_id == draft.req.handoff_id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let pg_error = hide_pending(
        pg_pending,
        match view((*got_pg).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let pg_saving = held_locked(pg_draft_now.is_some(), pg_pending, pg_error.as_ref());
    let cs_draft_now = cs_draft.read().clone();
    let cs_pending = *cs_create.state().read() == UseResourceState::Pending;
    let got_cs = cs_create.read();
    let cs_saved = hide_pending(
        cs_pending,
        match view((*got_cs).as_ref()) {
            View::Ready(Some(receipt)) => cs_draft_now
                .as_ref()
                .filter(|draft| receipt.handoff_id == draft.req.handoff_id)
                .map(|_| receipt.clone()),
            _ => None,
        },
    );
    let cs_error = hide_pending(
        cs_pending,
        match view((*got_cs).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let cs_saving = held_locked(cs_draft_now.is_some(), cs_pending, cs_error.as_ref());
    let submit_pay_group = {
        let ws_for_submit = ws_now.clone();
        let pg_error_for_submit = pg_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(pg_draft.read().is_some(), pg_error_for_submit.as_ref()) {
                return;
            }
            if conflict_blocked(pg_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(pg_draft.read().is_some(), pg_error_for_submit.as_ref()) {
                return;
            }
            let Some(found) = &ws_for_submit else {
                return;
            };
            let country = pg_country.read().trim().to_owned();
            let currency = pg_currency.read().trim().to_owned();
            let form = HirePayGroupForm {
                name: pg_name.read().trim().to_owned(),
                country_code: if country.is_empty() {
                    "TH".to_owned()
                } else {
                    country
                },
                currency: if currency.is_empty() {
                    found.handoff.currency.clone()
                } else {
                    currency
                },
                frequency: pg_frequency.read().trim().to_owned(),
                timezone: pg_timezone.read().trim().to_owned(),
                overtime_bps: pg_overtime.read().trim().to_owned(),
                proration_method: pg_proration.read().trim().to_owned(),
            };
            let current = pg_draft.read().clone();
            if let Some(planned) = plan_hire_pay_group_create(&current, found, &form) {
                pg_draft.set(Some(planned));
            }
        })
    };
    let submit_consume = {
        let ws_for_submit = ws_now.clone();
        let cs_error_for_submit = cs_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(cs_draft.read().is_some(), cs_error_for_submit.as_ref()) {
                return;
            }
            if conflict_blocked(cs_error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(cs_draft.read().is_some(), cs_error_for_submit.as_ref()) {
                return;
            }
            let Some(found) = &ws_for_submit else {
                return;
            };
            let form = HireConsumeForm {
                pay_group_id: cs_group.read().trim().to_owned(),
                country_code: cs_country.read().trim().to_owned(),
                reconcile_person_id: cs_person.read().trim().to_owned(),
                evidence_ref: cs_evidence.read().trim().to_owned(),
            };
            let current = cs_draft.read().clone();
            if let Some(planned) = plan_hire_consume(&current, found, &form) {
                cs_draft.set(Some(planned));
            }
        })
    };
    let name_now = pg_name.read().clone();
    let country_now = pg_country.read().clone();
    let currency_now = pg_currency.read().clone();
    let frequency_now = pg_frequency.read().clone();
    let timezone_now = pg_timezone.read().clone();
    let overtime_now = pg_overtime.read().clone();
    let proration_now = pg_proration.read().clone();
    let group_now = cs_group.read().clone();
    let cs_country_now = cs_country.read().clone();
    let person_now = cs_person.read().clone();
    let evidence_now = cs_evidence.read().clone();
    rsx! {
        section { class: "rec-actions", aria_label: "HR onboarding",
            h3 { class: "rec-h3", "HR onboarding" }
            match hire_workspace_view(workspace_pending, (*got).as_ref(), Some(id.trim())) {
                View::Wait => rsx! { p { class: "rec-muted", "Loading hire workspace…" } },
                View::Fail(error) => fail_block(error, retry_workspace),
                View::Ready(None) => rsx! {},
                View::Ready(Some(found)) => rsx! {
                    { hire_workspace_detail(found) }
                    if let Some(receipt) = &found.receipt {
                        p { class: "rec-muted", role: "status",
                            "Consumed · receipt {receipt.id} · person {receipt.person_id} · onboarding engagement {receipt.engagement_id} · draft compensation {receipt.compensation_id}"
                        }
                    } else if let Some(receipt) = &cs_saved {
                        div { class: "rec-done", role: "status",
                            p { class: "rec-done-title", "Accepted hire consumed" }
                            p { class: "rec-muted",
                                "Receipt {receipt.id} · person {receipt.person_id} · engagement {receipt.engagement_id} · compensation {receipt.compensation_id}"
                            }
                            button {
                                class: "rec-btn rec-btn-ghost",
                                onclick: move |_| refresh_workspace.call(()),
                                "Refresh handoff"
                            }
                        }
                    } else {
                        if !found.can_consume {
                            p { class: "rec-muted", "Review the accepted offer revision and current candidate consent before HR intake." }
                        }
                        if found.pay_groups.is_empty() {
                            p { class: "rec-muted", "An active same-currency Company pay group is required." }
                        }
                        if !found.people.is_empty() {
                            p { class: "rec-muted", "Explicit reconciliation of the existing Company identity is required. This handoff does not merge identities." }
                        }
                        if can_create_hire_pay_group(found) {
                            div { class: "rec-filters",
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-name", "Pay group name" }
                                    input {
                                        id: "rec-hire-pg-name",
                                        class: "rec-input",
                                        value: "{name_now}",
                                        disabled: pg_saving,
                                        oninput: move |event| pg_name.set(event.value()),
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-country", "Country code" }
                                    input {
                                        id: "rec-hire-pg-country",
                                        class: "rec-input",
                                        value: "{country_now}",
                                        placeholder: "TH",
                                        disabled: pg_saving,
                                        oninput: move |event| pg_country.set(event.value()),
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-currency", "Currency" }
                                    input {
                                        id: "rec-hire-pg-currency",
                                        class: "rec-input",
                                        value: if currency_now.trim().is_empty() { found.handoff.currency.clone() } else { currency_now.clone() },
                                        disabled: pg_saving,
                                        oninput: move |event| pg_currency.set(event.value()),
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-frequency", "Pay frequency" }
                                    select {
                                        id: "rec-hire-pg-frequency",
                                        class: "rec-input",
                                        value: "{frequency_now}",
                                        disabled: pg_saving,
                                        onchange: move |event| pg_frequency.set(event.value()),
                                        for frequency in crate::port::HIRE_PAY_GROUP_FREQUENCIES {
                                            option { key: "{frequency}", value: "{frequency}", "{frequency}" }
                                        }
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-timezone", "Timezone (optional)" }
                                    input {
                                        id: "rec-hire-pg-timezone",
                                        class: "rec-input",
                                        value: "{timezone_now}",
                                        disabled: pg_saving,
                                        oninput: move |event| pg_timezone.set(event.value()),
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-overtime", "Overtime multiplier bps (optional)" }
                                    input {
                                        id: "rec-hire-pg-overtime",
                                        class: "rec-input",
                                        value: "{overtime_now}",
                                        disabled: pg_saving,
                                        oninput: move |event| pg_overtime.set(event.value()),
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-pg-proration", "Proration method (optional)" }
                                    select {
                                        id: "rec-hire-pg-proration",
                                        class: "rec-input",
                                        value: "{proration_now}",
                                        disabled: pg_saving,
                                        onchange: move |event| pg_proration.set(event.value()),
                                        option { value: "", "None" }
                                        for method in crate::port::HIRE_PRORATION_METHODS {
                                            option { key: "{method}", value: "{method}", "{method}" }
                                        }
                                    }
                                }
                            }
                            div { class: "rec-change-actions",
                                button {
                                    class: "rec-btn",
                                    disabled: pg_saving || !HirePayGroupForm { name: name_now.clone(), country_code: if country_now.trim().is_empty() { "TH".to_owned() } else { country_now.clone() }, currency: if currency_now.trim().is_empty() { found.handoff.currency.clone() } else { currency_now.clone() }, frequency: frequency_now.clone(), timezone: timezone_now.clone(), overtime_bps: overtime_now.clone(), proration_method: proration_now.clone() }.ok(found),
                                    onclick: move |_| submit_pay_group.call(()),
                                    if pg_saving { "Creating pay group…" } else { "Create pay group" }
                                }
                                if pg_saved.is_some() {
                                    span { class: "rec-muted", role: "status", "Pay group saved." }
                                    button {
                                        class: "rec-btn rec-btn-ghost",
                                        onclick: move |_| refresh_workspace.call(()),
                                        "Refresh handoff"
                                    }
                                }
                                if held_uncertain(pg_draft_now.is_some(), pg_error.as_ref()) {
                                    button {
                                        class: "rec-btn rec-btn-ghost",
                                        disabled: pg_saving,
                                        onclick: move |_| retry_pay_group.call(()),
                                        "Retry submitted pay group request"
                                    }
                                }
                            }
                            if let Some(error) = &pg_error {
                                if matches!(error, RecruitError::Conflict(_)) {
                                    div { class: "rec-load-error",
                                        p { class: "rec-error", role: "alert", "{error_line(error)}" }
                                        button {
                                            class: "rec-btn rec-btn-ghost",
                                            onclick: move |_| refresh_workspace.call(()),
                                            "Refresh handoff"
                                        }
                                    }
                                } else {
                                    {fail_block(error, retry_pay_group)}
                                }
                            }
                        }
                        if can_consume_hire_handoff(found) {
                            div { class: "rec-filters",
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-cs-group", "Company pay group" }
                                    select {
                                        id: "rec-hire-cs-group",
                                        class: "rec-input",
                                        value: "{group_now}",
                                        disabled: cs_saving,
                                        onchange: move |event| cs_group.set(event.value()),
                                        option { value: "", "Choose pay group" }
                                        for group in found.pay_groups.clone() {
                                            option { key: "{group.id}", value: "{group.id}", "{group.name} · {group.currency} · {group.frequency}" }
                                        }
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-cs-country", "Country code" }
                                    input {
                                        id: "rec-hire-cs-country",
                                        class: "rec-input",
                                        value: "{cs_country_now}",
                                        placeholder: "TH",
                                        disabled: cs_saving,
                                        oninput: move |event| cs_country.set(event.value()),
                                    }
                                }
                                if !found.people.is_empty() {
                                    div { class: "rec-filter",
                                        label { class: "rec-label", r#for: "rec-hire-cs-person", "Existing matching identity" }
                                        select {
                                            id: "rec-hire-cs-person",
                                            class: "rec-input",
                                            value: "{person_now}",
                                            disabled: cs_saving,
                                            onchange: move |event| cs_person.set(event.value()),
                                            option { value: "", "Choose identity" }
                                            for person in found.people.clone() {
                                                if person.status == "active" && person.merged_into_id.is_none() {
                                                    option { key: "{person.id}", value: "{person.id}", "{person.legal_name} · revision {person.version}" }
                                                }
                                            }
                                        }
                                    }
                                }
                                div { class: "rec-filter",
                                    label { class: "rec-label", r#for: "rec-hire-cs-evidence", "HR intake evidence" }
                                    textarea {
                                        id: "rec-hire-cs-evidence",
                                        class: "rec-input",
                                        value: "{evidence_now}",
                                        disabled: cs_saving,
                                        oninput: move |event| cs_evidence.set(event.value()),
                                    }
                                }
                            }
                            div { class: "rec-change-actions",
                                button {
                                    class: "rec-btn",
                                    disabled: cs_saving || !HireConsumeForm { pay_group_id: group_now.clone(), country_code: cs_country_now.clone(), reconcile_person_id: person_now.clone(), evidence_ref: evidence_now.clone() }.ok(found),
                                    onclick: move |_| submit_consume.call(()),
                                    if cs_saving { "Consuming…" } else { "Consume accepted hire" }
                                }
                                if held_uncertain(cs_draft_now.is_some(), cs_error.as_ref()) {
                                    button {
                                        class: "rec-btn rec-btn-ghost",
                                        disabled: cs_saving,
                                        onclick: move |_| retry_consume.call(()),
                                        "Retry submitted hire handoff"
                                    }
                                }
                            }
                            if let Some(error) = &cs_error {
                                if matches!(error, RecruitError::Conflict(_)) {
                                    div { class: "rec-load-error",
                                        p { class: "rec-error", role: "alert", "{error_line(error)}" }
                                        button {
                                            class: "rec-btn rec-btn-ghost",
                                            onclick: move |_| refresh_workspace.call(()),
                                            "Refresh handoff"
                                        }
                                    }
                                } else {
                                    {fail_block(error, retry_consume)}
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HireHandoffQueue(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        HireHandoffQueueBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn HireHandoffQueueBodyView(port: RecPort, holding_slug: String) -> Element {
    hire_handoff_queue_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn hire_handoff_queue_body(port: Arc<dyn RecruitPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = p.list_hire_handoffs().await;
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = picked.read().clone();
            let outcome = match want {
                Some(id) => p.get_hire_handoff(&id).await,
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(items) => (hire_handoff_rows(items), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let record_pending = *record.state().read() == UseResourceState::Pending;
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Hire handoffs", &holding_slug)}
            section { class: "rec-card", aria_label: "Hire handoffs",
                h2 { class: "rec-h2", "Hire handoffs" }
                if waiting {
                    p { class: "rec-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "rec-empty",
                        p { class: "rec-empty-title", "No hire handoffs yet" }
                        p { class: "rec-muted", "Accepted offers appear here once their handoff is recorded." }
                    }
                }
                div { class: "rec-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "rec-row rec-row-active" } else { "rec-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "rec-row-title", "{row.title}" }
                                span { class: "rec-row-sub", "{row.sub}" }
                            }
                            span { class: "rec-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "rec-card", aria_label: "Hire handoff",
                    h2 { class: "rec-h2", "Hire handoff {id}" }
                    match hire_handoff_view(record_pending, (*got_record).as_ref(), want.as_deref()) {
                        View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            { hire_handoff_detail_view(detail) }
                            { HireWorkspaceActions(port.clone(), detail.id.clone()) }
                        },
                        View::Ready(None) => not_found("Hire handoff not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HireHandoffRecord(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        HireHandoffRecordBodyView { key: "{scope}", port: RecPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn HireHandoffRecordBodyView(port: RecPort, holding_slug: String, id: String) -> Element {
    hire_handoff_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn hire_handoff_record_body(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let mut want_pick = use_signal(|| id.clone());
    if want_pick.read().as_str() != id.as_str() {
        want_pick.set(id.clone());
    }
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = flight_stamp(&p);
            let want = want_pick.read().clone();
            let outcome = if want.is_empty() {
                Ok(None)
            } else {
                p.get_hire_handoff(&want).await
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let record_pending = *record.state().read() == UseResourceState::Pending;
    let want = want_pick.read().clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "rec-root",
            style { "{CSS}" }
            {head("Hire handoff", &holding_slug)}
            section { class: "rec-card", aria_label: "Hire handoff",
                match hire_handoff_view(record_pending, (*got).as_ref(), Some(want.as_str())) {
                    View::Wait => rsx! { p { class: "rec-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        { hire_handoff_detail_view(detail) }
                        { HireWorkspaceActions(port.clone(), detail.id.clone()) }
                    },
                    View::Ready(None) => not_found("Hire handoff not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HireHandoffRecordSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if hire_handoff_record_section_ok(&section) {
        rsx! {
            { HireHandoffRecord(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Hire handoff", &holding_slug)}
                section { class: "rec-card", aria_label: "Hire handoff",
                    {not_found("Hire handoff not found")}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HireHandoffRecordPane(port: Arc<dyn RecruitPort>, holding_slug: String, id: String) -> Element {
    rsx! {
        { HireHandoffRecord(port, holding_slug, id) }
    }
}

#[allow(non_snake_case)]
pub fn HireHandoffRecordPaneSection(
    port: Arc<dyn RecruitPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if hire_handoff_record_section_ok(&section) {
        rsx! {
            { HireHandoffRecordPane(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                {head("Hire handoff", &holding_slug)}
                section { class: "rec-card", aria_label: "Hire handoff",
                    {not_found("Hire handoff not found")}
                }
            }
        }
    }
}
