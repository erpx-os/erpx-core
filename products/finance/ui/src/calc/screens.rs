use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, CalcDetail, CalcLabel, CalcRun, CalculationCreateInput, CreatedCalc, DecidedCalc,
    EngineWorkspace, FinanceError, FinancePort, calc_action, calc_create_key, calc_decision_key,
    validate_calc_create, validate_calc_decision,
};

use super::{
    AccrualCreateView, AccrualDecisionView, AccrualPostView, AccrualPrepareView, AppPort, CSS,
    Row, View, accrual_different_user, accrual_rows, accrual_run_detail, accrual_runs_for,
    accrual_same_user, accrual_schedule_detail, accrual_summary, accrual_version, ctx_scope,
    error_line, fail_block, head, join_bits, not_found, record_section, view,
};

pub fn calc_kind_label(labels: &[CalcLabel], kind: &str) -> String {
    labels
        .iter()
        .find(|item| item.kind == kind)
        .map(|item| item.label.clone())
        .unwrap_or_else(|| kind.to_owned())
}

pub fn calc_row(run: &CalcRun, labels: &[CalcLabel]) -> Row {
    Row {
        id: run.id.clone(),
        title: calc_kind_label(labels, &run.kind),
        sub: join_bits(&[&run.status, &run.currency]),
        amount: format!("v{}", run.version),
    }
}

pub fn calc_rows(workspace: &EngineWorkspace) -> Vec<Row> {
    workspace
        .runs
        .iter()
        .map(|run| calc_row(run, &workspace.labels))
        .collect()
}

pub fn calc_summary(workspace: &EngineWorkspace) -> String {
    join_bits(&[
        &format!("{} calculation runs", workspace.runs.len()),
        &format!(
            "{} prepared",
            workspace.runs.iter().filter(|run| run.status == "prepared").count()
        ),
        &format!(
            "{} reviewed",
            workspace.runs.iter().filter(|run| run.status == "reviewed").count()
        ),
        &format!(
            "{} approved",
            workspace.runs.iter().filter(|run| run.status == "approved").count()
        ),
    ])
}

pub fn calc_count_line(workspace: &EngineWorkspace) -> String {
    if workspace.counts.is_empty() {
        return "No calculation runs recorded.".to_owned();
    }
    let parts = workspace
        .counts
        .iter()
        .map(|item| {
            format!(
                "{} {}: {}",
                calc_kind_label(&workspace.labels, &item.kind),
                item.status,
                item.count
            )
        })
        .collect::<Vec<String>>();
    parts.join(" · ")
}

pub fn calc_source_block(detail: &CalcDetail) -> Option<String> {
    match detail.engine.as_deref() {
        Some("source-vat-register-v1") => Some(
            "Review this source-derived calculation through its VAT filing package. The server refuses a direct calculation decision."
                .to_owned(),
        ),
        Some("source-acquisition-v1") => Some(
            "Review this source-derived calculation through its acquisition evidence. The server refuses a direct calculation decision."
                .to_owned(),
        ),
        _ => None,
    }
}

pub fn calc_decide_basis(detail: &CalcDetail, action: &str) -> Option<i64> {
    let action = calc_action(action)?;
    if calc_source_block(detail).is_some() {
        return None;
    }
    let current = detail.current_user_id.as_deref();
    if !accrual_different_user(current, &detail.run.prepared_by) {
        return None;
    }
    let status_ok = match action {
        "review" => detail.run.status == "prepared" && detail.access.write,
        "approve" => detail.run.status == "reviewed" && detail.access.approve,
        _ => {
            matches!(detail.run.status.as_str(), "prepared" | "reviewed")
                && detail.access.approve
        }
    };
    if !status_ok {
        return None;
    }
    accrual_version(detail.run.version)
}

pub fn can_decide_calc(detail: &CalcDetail, action: &str) -> bool {
    calc_decide_basis(detail, action).is_some()
}

pub fn calc_decide_note(detail: &CalcDetail, action: &str) -> Option<String> {
    let action = calc_action(action)?;
    if can_decide_calc(detail, action) {
        return None;
    }
    if let Some(block) = calc_source_block(detail) {
        return Some(block);
    }
    let current = detail.current_user_id.as_deref();
    if accrual_same_user(current, &detail.run.prepared_by) {
        return Some(
            "A different person than the preparer must review or decide this calculation. The server refuses self-review."
                .to_owned(),
        );
    }
    match action {
        "review" => {
            if detail.run.status != "prepared" {
                return Some("Only a prepared calculation run can be reviewed.".to_owned());
            }
            if !detail.access.write {
                return Some(
                    "Your role can view this calculation run but cannot review it. Reviewing needs the finance.write permission."
                        .to_owned(),
                );
            }
        }
        "approve" => {
            if detail.run.status != "reviewed" {
                return Some(
                    "Only a reviewed calculation run can be approved. Review it first."
                        .to_owned(),
                );
            }
            if !detail.access.approve {
                return Some(
                    "Your role can view this calculation run but cannot approve it. Approving needs the finance.approve permission."
                        .to_owned(),
                );
            }
        }
        _ => {
            if !matches!(detail.run.status.as_str(), "prepared" | "reviewed") {
                return Some("Only a prepared or reviewed calculation run can be rejected.".to_owned());
            }
            if !detail.access.approve {
                return Some(
                    "Your role can view this calculation run but cannot reject it. Rejecting needs the finance.approve permission."
                        .to_owned(),
                );
            }
        }
    }
    Some(
        "Refresh the calculation run, then decide it again.".to_owned(),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcDecisionDraft {
    pub run_id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub kind: String,
    pub status: String,
}

pub fn build_calc_decision(
    detail: &CalcDetail,
    action: &str,
    reason: &str,
) -> Result<CalcDecisionDraft, String> {
    let action = calc_action(action)
        .ok_or_else(|| "Refresh the calculation run, then decide it again.".to_owned())?;
    let version = calc_decide_basis(detail, action)
        .ok_or_else(|| calc_decide_note(detail, action).unwrap_or_else(|| "Refresh the calculation run, then decide it again.".to_owned()))?;
    validate_calc_decision(version, reason)?;
    Ok(CalcDecisionDraft {
        run_id: detail.run.id.clone(),
        action: action.to_owned(),
        expected_version: version,
        reason: reason.trim().to_owned(),
        kind: detail.run.kind.clone(),
        status: detail.run.status.clone(),
    })
}

pub fn calc_decision_notice(decided: &DecidedCalc, draft: &CalcDecisionDraft, labels: &[CalcLabel]) -> String {
    let verb = match draft.action.as_str() {
        "review" => "reviewed",
        "approve" => "approved",
        _ => "rejected",
    };
    format!(
        "{} calculation ({}) {} — server confirms state {} (version {}).",
        calc_kind_label(labels, &draft.kind),
        draft.run_id,
        verb,
        decided.status,
        decided.version
    )
}

pub fn confirm_calc_decision(
    decided: &DecidedCalc,
    draft: &CalcDecisionDraft,
    found: &CalcDetail,
) -> Result<(), String> {
    let wanted_status = match draft.action.as_str() {
        "review" => "reviewed",
        "approve" => "approved",
        "reject" => "rejected",
        _ => return Err("Confirmation mismatch: unknown calculation action.".into()),
    };
    if decided.id != draft.run_id
        || found.run.id != draft.run_id
        || decided.status != wanted_status
        || found.run.status != decided.status
        || found.run.version != decided.version
        || found.run.kind != draft.kind
    {
        return Err("Confirmation mismatch: the calculation run differs.".into());
    }
    Ok(())
}

pub const CALC_CREATE_KINDS: [(&str, &str); 6] = [
    ("allocation", "Allocation"),
    ("cash_flow", "Cash flow"),
    ("consolidation", "Group reporting / NCI / Goodwill"),
    ("thai_statutory", "Thai statutory"),
    ("manufacturing_cost", "Manufacturing cost"),
    ("reconciliation", "Reconciliation"),
];

pub const CALC_CREATE_SCALES: [i64; 3] = [0, 2, 3];

pub fn calc_create_fields(kind: &str) -> Option<Vec<(&'static str, &'static str, &'static str)>> {
    let fields = match kind {
        "allocation" => vec![
            ("total", "Total amount", "100.00"),
            ("weightA", "Weight A", "1"),
            ("weightB", "Weight B", "1"),
        ],
        "cash_flow" => vec![
            ("openingCash", "Opening cash", "0"),
            ("closingCash", "Closing cash", "0"),
            ("profit", "Net profit", "0"),
            ("nonCashAdjustments", "Non-cash adjustments", "0"),
            ("workingCapitalChange", "Working-capital change", "0"),
            ("investing", "Investing cash flow", "0"),
            ("financing", "Financing cash flow", "0"),
            ("fxEffect", "Foreign-exchange effect", "0"),
        ],
        "consolidation" => vec![
            ("consideration", "Transferred consideration", "0"),
            ("fairValueNetAssets", "Fair-value net assets", "0"),
            ("nciFairValue", "NCI fair value at acquisition", "0"),
            ("parentBps", "Parent ownership (bps)", "8000"),
            ("openingNci", "Opening NCI", "0"),
            ("subsidiaryProfit", "Subsidiary profit", "0"),
            ("subsidiaryOci", "Subsidiary OCI", "0"),
            ("subsidiaryDividends", "Subsidiary dividends", "0"),
            ("associateOpening", "Opening associate investment", "0"),
            ("associateBps", "Associate ownership (bps)", "3000"),
            ("associateProfit", "Associate profit", "0"),
        ],
        "thai_statutory" => vec![
            ("outputVat", "Output VAT", "0"),
            ("inputVat", "Input VAT", "0"),
            ("disallowedInputVat", "Disallowed input VAT", "0"),
            ("priorCredit", "Prior credit", "0"),
            ("pnd3Withholding", "P.N.D.3 withholding", "0"),
            ("pnd53Withholding", "P.N.D.53 withholding", "0"),
            ("pp36Vat", "P.P.36 VAT", "0"),
            ("pnd54Withholding", "P.N.D.54 withholding", "0"),
        ],
        "manufacturing_cost" => vec![
            ("openingQuantityMilli", "Opening material quantity (milli-units)", "1000"),
            ("openingValue", "Opening material value", "0"),
            ("receiptQuantityMilli", "Receipt quantity (milli-units)", "0"),
            ("receiptValue", "Receipt value", "0"),
            ("issueQuantityMilli", "Issue quantity (milli-units)", "0"),
            ("labor", "Labor", "0"),
            ("overhead", "Allocated overhead", "0"),
            ("abnormalScrapCost", "Abnormal scrap", "0"),
            ("outputQuantityMilli", "Output quantity (milli-units)", "1000"),
        ],
        "reconciliation" => vec![
            ("bankAmount", "Bank amount", "0"),
            ("allocationA", "Allocation A", "0"),
            ("allocationB", "Allocation B", "0"),
        ],
        _ => return None,
    };
    Some(fields)
}

pub fn can_create_calc(access: &Access) -> bool {
    access.can_write()
}

pub fn calc_create_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view calculation runs but cannot prepare one. Preparing needs the finance.write permission."
                .to_owned(),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcCreateDraft {
    pub input: CalculationCreateInput,
}

pub fn build_calc_create(
    access: &Access,
    kind: &str,
    currency: &str,
    currency_scale: i64,
    period_id: &str,
    values: &std::collections::BTreeMap<String, String>,
) -> Result<CalcCreateDraft, String> {
    if let Some(note) = calc_create_write_note(access) {
        return Err(note);
    }
    let kind = kind.trim();
    let fields = calc_create_fields(kind)
        .ok_or_else(|| "Review the calculation run details.".to_owned())?;
    let value = |key: &str, default: &str| -> String {
        values
            .get(key)
            .map(|item| item.trim().to_owned())
            .unwrap_or_else(|| default.to_owned())
    };
    let payload = match kind {
        "allocation" => serde_json::json!({
            "total": value("total", "100.00"),
            "weights": [
                {"key": "A", "weight": value("weightA", "1")},
                {"key": "B", "weight": value("weightB", "1")},
            ],
        }),
        "reconciliation" => serde_json::json!({
            "bankAmount": value("bankAmount", "0"),
            "allocations": [
                {"reference": "A", "amount": value("allocationA", "0")},
                {"reference": "B", "amount": value("allocationB", "0")},
            ],
        }),
        "manufacturing_cost" => {
            let receipt_quantity = value("receiptQuantityMilli", "0");
            let issue_quantity = value("issueQuantityMilli", "0");
            serde_json::json!({
                "openingQuantityMilli": value("openingQuantityMilli", "1000"),
                "openingValue": value("openingValue", "0"),
                "receipts": if receipt_quantity == "0" {
                    serde_json::json!([])
                } else {
                    serde_json::json!([{
                        "quantityMilli": receipt_quantity,
                        "value": value("receiptValue", "0"),
                    }])
                },
                "issues": if issue_quantity == "0" {
                    serde_json::json!([])
                } else {
                    serde_json::json!([{"quantityMilli": issue_quantity}])
                },
                "labor": value("labor", "0"),
                "overhead": value("overhead", "0"),
                "abnormalScrapCost": value("abnormalScrapCost", "0"),
                "outputQuantityMilli": value("outputQuantityMilli", "1000"),
            })
        }
        "consolidation" => {
            let mut object = serde_json::Map::new();
            for (key, _, default) in &fields {
                if key.ends_with("Bps") {
                    let parsed: i64 = value(key, default).parse().map_err(|_| {
                        "Review the calculation run details.".to_owned()
                    })?;
                    object.insert((*key).to_owned(), serde_json::json!(parsed));
                } else {
                    object.insert((*key).to_owned(), serde_json::json!(value(key, default)));
                }
            }
            object.insert("previousInterest".to_owned(), serde_json::json!("0"));
            object.insert("nciOwnershipChange".to_owned(), serde_json::json!("0"));
            object.insert("associateOci".to_owned(), serde_json::json!("0"));
            object.insert("associateDividends".to_owned(), serde_json::json!("0"));
            object.insert("associateImpairment".to_owned(), serde_json::json!("0"));
            serde_json::Value::Object(object)
        }
        _ => {
            let mut object = serde_json::Map::new();
            for (key, _, default) in &fields {
                object.insert((*key).to_owned(), serde_json::json!(value(key, default)));
            }
            serde_json::Value::Object(object)
        }
    };
    let period = period_id.trim();
    let input = CalculationCreateInput {
        kind: kind.to_owned(),
        currency: currency.trim().to_owned(),
        currency_scale,
        period_id: if period.is_empty() {
            None
        } else {
            Some(period.to_owned())
        },
        policy_version: 1,
        input_json: payload.to_string(),
    };
    validate_calc_create(&input)?;
    Ok(CalcCreateDraft { input })
}

pub fn calc_create_notice(created: &CreatedCalc, _draft: &CalcCreateDraft, labels: &[CalcLabel]) -> String {
    format!(
        "{} calculation ({}) prepared — server confirms state {} (version {}).",
        calc_kind_label(labels, &created.kind),
        created.id,
        created.status,
        created.version
    )
}

pub fn confirm_calc_create(
    created: &CreatedCalc,
    draft: &CalcCreateDraft,
    found: &CalcDetail,
) -> Result<(), String> {
    let run = &found.run;
    let period_ok = match (&draft.input.period_id, &run.period_id) {
        (None, None) => true,
        (Some(want), Some(got)) => want.trim() == got.trim(),
        _ => false,
    };
    if created.id != run.id
        || created.kind != draft.input.kind.trim()
        || run.kind != created.kind
        || created.status != "prepared"
        || run.status != created.status
        || created.version != run.version
        || created.version != 1
        || created.source_hash != run.source_hash
        || !run.currency.eq_ignore_ascii_case(draft.input.currency.trim())
        || run.currency_scale != draft.input.currency_scale
        || !period_ok
    {
        return Err("Confirmation mismatch: the calculation run differs.".into());
    }
    Ok(())
}

fn calc_detail(detail: &CalcDetail, labels: &[CalcLabel]) -> Element {
    let run = &detail.run;
    let period = run.period_id.as_deref().unwrap_or("—");
    let policy = match &run.policy_id {
        Some(id) => format!("{id} (version {})", run.policy_version),
        None => format!("version {}", run.policy_version),
    };
    let reviewed_by = run.reviewed_by.as_deref().unwrap_or("Not recorded");
    let approved_by = run.approved_by.as_deref().unwrap_or("Not recorded");
    let journal = run.journal_id.as_deref().unwrap_or("Not recorded");
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Kind" } dd { "{calc_kind_label(labels, &run.kind)}" } }
            div { class: "fin-field", dt { "Status" } dd { "{run.status}" } }
            div { class: "fin-field", dt { "Version" } dd { "{run.version}" } }
            div { class: "fin-field", dt { "Currency" } dd { "{run.currency} (scale {run.currency_scale})" } }
            div { class: "fin-field", dt { "Period" } dd { "{period}" } }
            div { class: "fin-field", dt { "Policy" } dd { "{policy}" } }
            div { class: "fin-field", dt { "Prepared by" } dd { "{run.prepared_by}" } }
            div { class: "fin-field", dt { "Reviewed by" } dd { "{reviewed_by}" } }
            div { class: "fin-field", dt { "Approved by" } dd { "{approved_by}" } }
            div { class: "fin-field", dt { "Journal" } dd { "{journal}" } }
            div { class: "fin-field", dt { "Source hash" } dd { "{run.source_hash}" } }
        }
        p { class: "fin-muted", "Input: {detail.input}" }
        p { class: "fin-muted", "Result: {detail.result}" }
        p { class: "fin-muted", "Explanation: {detail.explanation}" }
        if detail.events.is_empty() {
            p { class: "fin-muted", "No events recorded for this run." }
        } else {
            div { class: "fin-rows",
                for event in detail.events.clone() {
                    div { key: "{event.id}", class: "fin-row",
                        span {
                            span { class: "fin-row-title", "{event.action} (version {event.version})" }
                            span { class: "fin-row-sub", "{event.actor_id} — {event.reason}" }
                        }
                        span { class: "fin-row-amount", "{event.result_hash}" }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn Engines(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            EnginesBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn EnginesBodyView(port: AppPort, holding_slug: String) -> Element {
    EnginesBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn EnginesBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let list_port = port.clone();
    let list_res = use_resource(move || {
        let p = list_port.clone();
        async move { p.get_engine_workspace().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let picked_sig = picked;
    let main_port = port.clone();
    let detail_res = use_resource(move || {
        let p = main_port.clone();
        async move {
            let id = picked_sig.read().clone();
            match id {
                Some(id) if !id.trim().is_empty() => Some(p.get_calc_detail(id.trim()).await),
                _ => None,
            }
        }
    });
    let list_got = list_res.read();
    let (rows, workspace, list_error) = match view((*list_got).as_ref()) {
        View::Ready(found) => (calc_rows(found), Some(found.clone()), None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let list_waiting = (*list_got).is_none();
    let got = detail_res.read();
    let (detail, detail_error) = match (*got).as_ref() {
        Some(Some(Ok(found))) => (found.clone(), None),
        Some(Some(Err(err))) => (None, Some(err.clone())),
        _ => (None, None),
    };
    let detail_waiting = picked.read().is_some() && (*got).is_none();
    let want = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut list = list_res;
        list.restart();
        let mut work = detail_res;
        work.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut list = list_res;
        list.restart();
        let mut work = detail_res;
        work.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Calculations", &holding_slug)}
            if let Some(found) = &workspace {
                section { class: "fin-card", aria_label: "Prepare a calculation run",
                    h2 { class: "fin-h2", "Prepare a calculation run" }
                    CalcCreateSectionView { port: AppPort(port.clone()), workspace: found.clone(), done }
                }
            }
            {EnginesAccrualsView(port.clone())}
            section { class: "fin-card", aria_label: "Calculation runs",
                h2 { class: "fin-h2", "Calculation runs" }
                if list_waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &list_error {
                    {fail_block(err, retry)}
                }
                if let Some(found) = &workspace {
                    p { class: "fin-muted", "{calc_summary(found)}" }
                    p { class: "fin-muted", "{calc_count_line(found)}" }
                    if !found.periods.is_empty() {
                        p { class: "fin-muted",
                            "Recent periods: "
                            for period in found.periods.clone() {
                                span { key: "{period.id}", "{period.name} ({period.start_date} to {period.end_date}, {period.state}) · " }
                            }
                        }
                    }
                }
                if !list_waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No calculation runs yet" }
                        p { class: "fin-muted", "Runs prepared by the calculation engines will appear here for review." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if want.is_some() {
                section { class: "fin-card", aria_label: "Calculation run",
                    if detail_waiting {
                        p { class: "fin-muted", "Loading…" }
                    }
                    if let Some(err) = &detail_error {
                        {fail_block(err, retry)}
                    }
                    if let Some(found) = &detail {
                        h2 { class: "fin-h2", "Calculation {found.run.id}" }
                        div { {calc_detail(found, workspace.as_ref().map(|item| item.labels.as_slice()).unwrap_or(&[]))} }
                        {CalcDecideView(port.clone(), found.clone(), workspace.as_ref().map(|item| item.labels.clone()).unwrap_or_default(), done)}
                    }
                    if !detail_waiting && detail_error.is_none() && detail.is_none() {
                        {not_found("Calculation run not found")}
                    }
                }
            }
        }
    }
}

fn EnginesAccrualsView(port: Arc<dyn FinancePort>) -> Element {
    let first = port.clone();
    let workspace_res = use_resource(move || {
        let p = first.clone();
        async move { p.get_accrual_workspace().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = workspace_res.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(page) => (accrual_rows(page), Some(page.clone()), None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    rsx! {
        section { class: "fin-card", aria_label: "Accrual schedules",
            h2 { class: "fin-h2", "Recurring accrual schedules" }
            p { class: "fin-muted", "Prepare recurring expense recognition once, require independent approval, then post each due period into the open ledger period. Every run keeps its source schedule and amount evidence." }
            if waiting {
                p { class: "fin-muted", "Loading…" }
            }
            if let Some(err) = &error {
                {fail_block(err, retry)}
            }
            if let Some(page) = &data {
                p { class: "fin-muted", "{accrual_summary(page)}" }
            }
            if !waiting && error.is_none() && rows.is_empty() {
                div { class: "fin-empty",
                    p { class: "fin-empty-title", "No recurring accrual schedules." }
                    p { class: "fin-muted", "Recurring accruals will appear here as soon as a schedule is prepared." }
                }
            }
            div { class: "fin-rows",
                for row in rows.clone() {
                    button {
                        key: "{row.id}",
                        class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                        aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| picked.set(Some(row.id.clone())),
                        span {
                            span { class: "fin-row-title", "{row.title}" }
                            span { class: "fin-row-sub", "{row.sub}" }
                        }
                        span { class: "fin-row-amount", "{row.amount}" }
                    }
                }
            }
            if let Some(id) = &want {
                match &data {
                    Some(page) => {
                        let found = page.schedules.iter().find(|item| &item.id == id);
                        rsx! {
                            match found {
                                Some(item) => {
                                    let runs = accrual_runs_for(page, &item.id);
                                    rsx! {
                                        h2 { class: "fin-h2", "{item.description}" }
                                        div { {accrual_schedule_detail(item, page)} }
                                        {AccrualDecisionView(port.clone(), item.clone(), page.clone(), done)}
                                        {AccrualPrepareView(port.clone(), item.clone(), page.clone(), done)}
                                        if runs.is_empty() {
                                            p { class: "fin-muted", "No runs yet for this schedule." }
                                        }
                                        for run in runs {
                                            div { key: "{run.id}", class: "fin-void",
                                                p { class: "fin-void-title", "Accrual run {run.period_start} to {run.period_end}" }
                                                div { {accrual_run_detail(run)} }
                                                {AccrualPostView(port.clone(), run.clone(), page.clone(), done)}
                                            }
                                        }
                                    }
                                },
                                None => not_found("Accrual schedule not found"),
                            }
                        }
                    }
                    None => rsx! {
                        if error.is_none() && !waiting {
                            {not_found("Accrual schedule not found")}
                        }
                    },
                }
            }
            if let Some(page) = &data {
                h2 { class: "fin-h2", "New accrual schedule" }
                {AccrualCreateView(port.clone(), page.clone(), done)}
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedCalcCreate {
    input: CalcCreateDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CalcCreateAttempt {
    key: String,
    input: CalcCreateDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CalcCreateReceipt {
    created: CreatedCalc,
    input: CalcCreateDraft,
}

fn held_calc_create_uncertain(
    held: Option<&PreparedCalcCreate>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_calc_create_line(held: &PreparedCalcCreate) -> String {
    format!(
        "Result unknown: this calculation run ({}) may already have been prepared. Try again resends exactly this run under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the calculation runs, or reload, to see whether it landed before changing anything.",
        held.input.input.kind
    )
}

#[component]
fn CalcCreateSectionView(port: AppPort, workspace: EngineWorkspace, done: Callback<()>) -> Element {
    CalcCreateView(port.0, workspace, done)
}

fn CalcCreateView(
    port: Arc<dyn FinancePort>,
    workspace: EngineWorkspace,
    done: Callback<()>,
) -> Element {
    if can_create_calc(&workspace.access) {
        CalcCreateForm(port, workspace, done)
    } else {
        match calc_create_write_note(&workspace.access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn CalcCreateForm(
    port: Arc<dyn FinancePort>,
    workspace: EngineWorkspace,
    done: Callback<()>,
) -> Element {
    let periods = workspace.periods.clone();
    let labels = workspace.labels.clone();
    let access = workspace.access.clone();
    let mut kind_in = use_signal(|| "cash_flow".to_owned());
    let mut currency_in = use_signal(|| "THB".to_owned());
    let mut scale_in = use_signal(|| "2".to_owned());
    let mut period_in = use_signal(String::new);
    let mut values_in = use_signal(std::collections::BTreeMap::<String, String>::new);
    let mut prepared = use_signal(|| None::<PreparedCalcCreate>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<CalcCreateAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<CalcCreateReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_calc_run(&a.input.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*create_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(created) => {
                latched_uncertain.set(false);
                receipt.set(Some(CalcCreateReceipt {
                    created,
                    input: current.input.clone(),
                }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(done_receipt) => Some(p.get_calc_detail(&done_receipt.created.id).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_calc_create_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_calc_create_line(held_item)));
            }
            return;
        }
        let scale_now: i64 = scale_in.read().trim().parse().unwrap_or(-1);
        match build_calc_create(
            &access_prepare,
            &kind_in.read().clone(),
            &currency_in.read().clone(),
            scale_now,
            &period_in.read().clone(),
            &values_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| calc_create_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedCalcCreate { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(CalcCreateAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let kind_now = kind_in.read().clone();
    let currency_now = currency_in.read().clone();
    let scale_now = scale_in.read().clone();
    let period_now = period_in.read().clone();
    let values_now = values_in.read().clone();
    let fields_now = calc_create_fields(&kind_now).unwrap_or_default();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_calc_create_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-muted", "The deterministic engine stores a source hash before another person reviews the result. Preparing needs finance.write — the server re-checks the inputs. A different person reviews and approves it afterwards." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This calculation run was prepared below. Reopen it in the list to review its result." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-calc-kind", "Type" }
                select { id: "fin-calc-kind", class: "fin-select", value: "{kind_now}", disabled: busy || locked,
                    onchange: move |event| {
                        kind_in.set(event.value());
                        values_in.set(std::collections::BTreeMap::new());
                        reset_prepared.call(());
                    },
                    for (value, label) in CALC_CREATE_KINDS {
                        option { key: "{value}", value: "{value}", "{label}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-calc-period", "Period" }
                select { id: "fin-calc-period", class: "fin-select", value: "{period_now}", disabled: busy || locked,
                    onchange: move |event| { period_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "", "No period" }
                    for period in periods.clone() {
                        option { key: "{period.id}", value: "{period.id}", "{period.name}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-calc-currency", "Currency" }
                input { id: "fin-calc-currency", class: "fin-input", value: "{currency_now}", maxlength: "3", disabled: busy || locked,
                    oninput: move |event| { currency_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-calc-scale", "Decimals" }
                select { id: "fin-calc-scale", class: "fin-select", value: "{scale_now}", disabled: busy || locked,
                    onchange: move |event| { scale_in.set(event.value()); reset_prepared.call(()); },
                    for scale in CALC_CREATE_SCALES {
                        option { key: "{scale}", value: "{scale}", "{scale}" }
                    }
                }
                for (key, label, default) in fields_now.clone() {
                    label { class: "fin-label", r#for: "fin-calc-{key}", "{label}" }
                    input { id: "fin-calc-{key}", class: "fin-input",
                        value: "{values_now.get(key).cloned().unwrap_or_else(|| default.to_owned())}",
                        disabled: busy || locked,
                        oninput: move |event| {
                            let mut next = values_in.read().clone();
                            next.insert(key.to_owned(), event.value());
                            values_in.set(next);
                            reset_prepared.call(());
                        } }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare calculation" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending calculation run…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared calculation run" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Type" } dd { "{calc_kind_label(&labels, &current.input.input.kind)}" } }
                            div { class: "fin-field", dt { "Currency" } dd { "{current.input.input.currency}" } }
                            div { class: "fin-field", dt { "Decimals" } dd { "{current.input.input.currency_scale}" } }
                            div { class: "fin-field", dt { "Period" } dd { "{current.input.input.period_id.clone().unwrap_or_else(|| \"No period\".to_owned())}" } }
                            div { class: "fin-field", dt { "Policy version" } dd { "{current.input.input.policy_version}" } }
                            div { class: "fin-field", dt { "Input" } dd { "{current.input.input.input_json}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this run. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Calculating…" } else { "Calculate and save draft" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh calculations" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_calc_create_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this run, so none was prepared. Try again resends exactly this run under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh calculations" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Calculation run prepared" }
                    p { class: "fin-balance-ok", role: "status", "{calc_create_notice(&current_receipt.created, &current_receipt.input, &labels)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.created.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.created.version}" } }
                        div { class: "fin-field", dt { "Source hash" } dd { "{current_receipt.created.source_hash}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the calculation run…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The run was confirmed, but it could not be re-read ({error_line(error)}). Reopen the calculations list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(None))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The run was confirmed, but it could not be found on re-read. Reopen the calculations list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(Some(found)))) => match confirm_calc_create(&current_receipt.created, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the prepared run carries these terms." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the calculations list before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

fn held_calc_decision_uncertain(
    held: Option<&PreparedCalcDecision>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_calc_decision_line(held: &PreparedCalcDecision) -> String {
    format!(
        "Result unknown: this calculation decision ({}) may already have applied. Try again resends exactly this decision under the same reference, so it cannot decide twice. Terms are locked until this resolves — check the calculation run, or reload, to see whether it landed before changing anything.",
        held.input.action
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedCalcDecision {
    input: CalcDecisionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CalcDecisionAttempt {
    key: String,
    input: CalcDecisionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CalcDecisionReceipt {
    decided: DecidedCalc,
    input: CalcDecisionDraft,
}

#[allow(non_snake_case)]
fn CalcDecideView(
    port: Arc<dyn FinancePort>,
    detail: CalcDetail,
    labels: Vec<CalcLabel>,
    done: Callback<()>,
) -> Element {
    if can_decide_calc(&detail, "review")
        || can_decide_calc(&detail, "approve")
        || can_decide_calc(&detail, "reject")
    {
        CalcDecideForm(port, detail, labels, done)
    } else {
        let note = calc_decide_note(&detail, "review")
            .or_else(|| calc_decide_note(&detail, "approve"))
            .or_else(|| calc_decide_note(&detail, "reject"));
        match note {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn CalcDecideForm(
    port: Arc<dyn FinancePort>,
    detail: CalcDetail,
    labels: Vec<CalcLabel>,
    done: Callback<()>,
) -> Element {
    let run_id = detail.run.id.clone();
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedCalcDecision>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<CalcDecisionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<CalcDecisionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_calc(
                        &a.input.run_id,
                        &a.input.action,
                        a.input.expected_version,
                        &a.input.reason,
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*decide_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(decided) => {
                latched_uncertain.set(false);
                receipt.set(Some(CalcDecisionReceipt {
                    decided,
                    input: current.input.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_run = run_id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let run = receipt_run.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_calc_detail(&run).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let detail_prepare = detail.clone();
    let prepare_cb = Callback::new(move |action: String| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_calc_decision_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_calc_decision_line(held_item)));
            }
            return;
        }
        match build_calc_decision(&detail_prepare, &action, &reason_in.read().clone()) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| calc_decision_key(&input.action, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedCalcDecision { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(CalcDecisionAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_calc_decision_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let review_ok = can_decide_calc(&detail, "review");
    let approve_ok = can_decide_calc(&detail, "approve");
    let reject_ok = can_decide_calc(&detail, "reject");
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Decide this calculation run" }
            p { class: "fin-muted", "Reviewing needs finance.write, and approving or rejecting needs finance.approve, in both cases by a different person than the preparer. The server re-checks this and refuses a run that changed since it was loaded. Source-derived runs must be decided through their own workflow." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This calculation was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-calc-decision-reason", "Reason" }
                input { id: "fin-calc-decision-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked,
                    oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        if review_ok {
                            button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call("review".to_owned()), "Prepare review" }
                        }
                        if approve_ok {
                            button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call("approve".to_owned()), "Prepare approval" }
                        }
                        if reject_ok {
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call("reject".to_owned()), "Prepare rejection" }
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending decision request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Calculation" } dd { "{calc_kind_label(&labels, &current.input.kind)} ({current.input.run_id})" } }
                            div { class: "fin-field", dt { "Action" } dd { "{current.input.action}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Deciding…" } else { "Decide calculation" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh calculation" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_calc_decision_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the run is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh calculation" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Decision confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{calc_decision_notice(&current_receipt.decided, &current_receipt.input, &labels)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "State" } dd { "{current_receipt.decided.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.decided.version}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the calculation run…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the run could not be re-read ({error_line(error)}). Reopen the run before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(None))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the run could not be found on re-read. Reopen the run before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(Some(found)))) => match confirm_calc_decision(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the calculation record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the run before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

pub fn calculation_run_denied_note(access: &Access) -> Option<String> {
    if access.read {
        None
    } else {
        Some("Your role cannot view this calculation run.".to_owned())
    }
}

pub fn calculation_run_is(detail: &CalcDetail, id: &str) -> bool {
    let id = id.trim();
    !id.is_empty() && detail.run.id == id
}

#[allow(non_snake_case)]
pub fn CalculationRunRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            CalculationRunRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn CalculationRunRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    CalculationRunRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn CalculationRunRecordBody(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let want = id.trim().to_owned();
    let first = port.clone();
    let want_detail = want.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want_detail.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_calc_detail(&want).await
            }
        }
    });
    let second = port.clone();
    let workspace_res = use_resource(move || {
        let p = second.clone();
        async move { p.get_engine_workspace().await }
    });
    let got = record.read();
    let labels = {
        let workspace_got = workspace_res.read();
        match (*workspace_got).as_ref() {
            Some(Ok(workspace)) => workspace.labels.clone(),
            _ => Vec::new(),
        }
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut w = workspace_res;
        w.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut w = workspace_res;
        w.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Calculation run", &holding_slug)}
            section { class: "fin-card", aria_label: "Calculation run record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(found) => match found {
                        Some(detail) if calculation_run_is(detail, &want) => rsx! {
                            div { key: "{detail.run.id}",
                                h2 { class: "fin-h2", "Calculation {detail.run.id}" }
                                match calculation_run_denied_note(&detail.access) {
                                    Some(note) => rsx! { p { class: "fin-error", role: "alert", "{note}" } },
                                    None => rsx! {
                                        div { {calc_detail(detail, &labels)} }
                                        {CalcDecideView(port.clone(), detail.clone(), labels.clone(), refreshed)}
                                    },
                                }
                            }
                        },
                        _ => not_found("Calculation run not found"),
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CalculationRunRecordSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Calculation run", &holding_slug)}
                section { class: "fin-card", aria_label: "Calculation run record",
                    {not_found("Calculation run not found")}
                }
            }
        }
    } else {
        CalculationRunRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn CalculationRunRecordPane(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    CalculationRunRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn CalculationRunRecordPaneSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Calculation run", &holding_slug)}
                section { class: "fin-card", aria_label: "Calculation run record",
                    {not_found("Calculation run not found")}
                }
            }
        }
    } else {
        CalculationRunRecordPane(port, holding_slug, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::PeriodRef;
    use crate::screens::{FinanceTab, finance_tab, record_section};

    fn full_access() -> Access {
        Access {
            read: true,
            write: true,
            approve: true,
            pay: true,
            role: Some("accountant".to_owned()),
        }
    }

    fn viewer_access() -> Access {
        Access {
            read: true,
            write: false,
            approve: false,
            pay: false,
            role: Some("viewer".to_owned()),
        }
    }

    fn calc_labels() -> Vec<CalcLabel> {
        [
            ("allocation", "Allocation"),
            ("cash_flow", "Cash flow"),
            ("consolidation", "NCI / Equity / Goodwill"),
            ("manufacturing_cost", "Manufacturing cost"),
            ("reconciliation", "Reconciliation"),
            ("thai_statutory", "Thai statutory"),
        ]
        .into_iter()
        .map(|(kind, label)| CalcLabel {
            kind: kind.to_owned(),
            label: label.to_owned(),
        })
        .collect()
    }

    fn calc_run(status: &str, version: i64) -> CalcRun {
        CalcRun {
            id: "run-1".to_owned(),
            kind: "allocation".to_owned(),
            status: status.to_owned(),
            version,
            currency: "THB".to_owned(),
            currency_scale: 2,
            policy_id: None,
            policy_version: 1,
            period_id: Some("period-1".to_owned()),
            source_hash: "hash-1".to_owned(),
            prepared_by: "preparer-1".to_owned(),
            reviewed_by: None,
            approved_by: None,
            journal_id: None,
        }
    }

    fn calc_detail(
        status: &str,
        access: Access,
        current: Option<&str>,
        engine: Option<&str>,
    ) -> CalcDetail {
        CalcDetail {
            run: calc_run(status, 2),
            input: "{\"total\":\"100.00\"}".to_owned(),
            result: "{\"allocated\":{}}".to_owned(),
            explanation: "{\"engine\":\"allocation-v1\"}".to_owned(),
            engine: engine.map(str::to_owned),
            events: Vec::new(),
            access,
            current_user_id: current.map(str::to_owned),
        }
    }

    fn calc_workspace() -> EngineWorkspace {
        EngineWorkspace {
            runs: vec![calc_run("prepared", 1)],
            counts: vec![crate::port::CalcCount {
                kind: "allocation".to_owned(),
                status: "prepared".to_owned(),
                count: 1,
            }],
            periods: vec![PeriodRef {
                id: "period-1".to_owned(),
                name: "April 2026".to_owned(),
                start_date: "2026-04-01".to_owned(),
                end_date: "2026-04-30".to_owned(),
                state: "open".to_owned(),
            }],
            labels: calc_labels(),
            access: full_access(),
            current_user_id: Some("reviewer-1".to_owned()),
        }
    }

    #[test]
    fn calc_helpers_rows_summary_counts_and_labels() {
        let workspace = calc_workspace();
        let rows = calc_rows(&workspace);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Allocation");
        assert!(rows[0].sub.contains("prepared"));
        assert!(rows[0].sub.contains("THB"));
        assert_eq!(rows[0].amount, "v1");
        assert!(calc_summary(&workspace).contains("1 prepared"));
        assert!(calc_count_line(&workspace).contains("Allocation prepared: 1"));
        assert_eq!(calc_kind_label(&workspace.labels, "cash_flow"), "Cash flow");
        assert_eq!(calc_kind_label(&workspace.labels, "bogus"), "bogus");
        let empty = EngineWorkspace { runs: Vec::new(), counts: Vec::new(), ..calc_workspace() };
        assert!(calc_count_line(&empty).contains("No calculation runs"));
    }

    #[test]
    fn calc_decision_gating_matches_server_rules() {
        let prepared = calc_detail("prepared", full_access(), Some("reviewer-1"), None);
        assert_eq!(calc_decide_basis(&prepared, "review"), Some(2));
        assert!(can_decide_calc(&prepared, "reject"));
        assert!(!can_decide_calc(&prepared, "approve"));
        assert!(calc_decide_note(&prepared, "approve").expect("note").contains("reviewed"));
        let reviewed = calc_detail("reviewed", full_access(), Some("reviewer-1"), None);
        assert!(can_decide_calc(&reviewed, "approve"));
        assert!(can_decide_calc(&reviewed, "reject"));
        assert!(!can_decide_calc(&reviewed, "review"));
        let viewer = calc_detail("reviewed", viewer_access(), Some("reviewer-1"), None);
        assert!(!can_decide_calc(&viewer, "approve"));
        assert!(calc_decide_note(&viewer, "approve").expect("note").contains("finance.approve"));
        let viewer_prepared = calc_detail("prepared", viewer_access(), Some("reviewer-1"), None);
        assert!(calc_decide_note(&viewer_prepared, "review").expect("note").contains("finance.write"));
        let self_prepared = calc_detail("prepared", full_access(), Some("preparer-1"), None);
        assert!(!can_decide_calc(&self_prepared, "review"));
        assert!(!can_decide_calc(&self_prepared, "reject"));
        assert!(calc_decide_note(&self_prepared, "review").expect("note").contains("different person"));
        let source = calc_detail("prepared", full_access(), Some("reviewer-1"), Some("source-vat-register-v1"));
        assert!(!can_decide_calc(&source, "review"));
        assert!(calc_decide_note(&source, "review").expect("note").contains("VAT filing package"));
        let source_acq = calc_detail("reviewed", full_access(), Some("reviewer-1"), Some("source-acquisition-v1"));
        assert!(calc_decide_note(&source_acq, "approve").expect("note").contains("acquisition evidence"));
        let approved = calc_detail("approved", full_access(), Some("reviewer-1"), None);
        assert!(!can_decide_calc(&approved, "reject"));
        assert!(!can_decide_calc(&approved, "bogus"));
        assert_eq!(calc_decide_note(&approved, "bogus"), None);
    }

    #[test]
    fn calc_decision_build_notice_and_confirm() {
        let labels = calc_labels();
        let prepared = calc_detail("prepared", full_access(), Some("reviewer-1"), None);
        let draft = build_calc_decision(&prepared, "review", "  Reviewed the allocation now  ").expect("draft");
        assert_eq!(draft.action, "review");
        assert_eq!(draft.expected_version, 2);
        assert_eq!(draft.reason, "Reviewed the allocation now");
        assert!(build_calc_decision(&prepared, "review", "ab").is_err());
        assert!(build_calc_decision(&prepared, "approve", "Reviewed the allocation now").is_err());
        assert!(build_calc_decision(&prepared, "post", "Reviewed the allocation now").is_err());
        let decided = DecidedCalc { id: "run-1".to_owned(), status: "reviewed".to_owned(), version: 3 };
        assert!(calc_decision_notice(&decided, &draft, &labels).contains("reviewed"));
        assert!(calc_decision_notice(&decided, &draft, &labels).contains("Allocation"));
        let mut found = prepared.clone();
        found.run.status = "reviewed".to_owned();
        found.run.version = 3;
        assert!(confirm_calc_decision(&decided, &draft, &found).is_ok());
        let mut stale = found.clone();
        stale.run.version = 2;
        assert!(confirm_calc_decision(&decided, &draft, &stale).is_err());
        let mut wrong = found;
        wrong.run.kind = "cash_flow".to_owned();
        assert!(confirm_calc_decision(&decided, &draft, &wrong).is_err());
    }

    #[test]
    fn calc_create_build_payloads_match_ts() {
        use std::collections::BTreeMap;
        let write = full_access();
        let empty = BTreeMap::new();
        let draft = build_calc_create(&write, "cash_flow", " THB ", 2, "", &empty).expect("draft");
        assert_eq!(draft.input.kind, "cash_flow");
        assert_eq!(draft.input.currency, "THB");
        assert_eq!(draft.input.period_id, None);
        assert_eq!(draft.input.policy_version, 1);
        let payload: serde_json::Value =
            serde_json::from_str(&draft.input.input_json).expect("payload");
        assert_eq!(payload["openingCash"], "0");
        assert_eq!(payload["fxEffect"], "0");
        let mut values = BTreeMap::new();
        values.insert("weightA".to_owned(), "3".to_owned());
        let draft = build_calc_create(&write, " allocation ", "THB", 0, " period-1 ", &values)
            .expect("draft");
        assert_eq!(draft.input.period_id.as_deref(), Some("period-1"));
        assert_eq!(draft.input.currency_scale, 0);
        let payload: serde_json::Value =
            serde_json::from_str(&draft.input.input_json).expect("payload");
        assert_eq!(payload["total"], "100.00");
        assert_eq!(payload["weights"][0]["key"], "A");
        assert_eq!(payload["weights"][0]["weight"], "3");
        assert_eq!(payload["weights"][1]["weight"], "1");
        let draft = build_calc_create(&write, "consolidation", "THB", 2, "", &empty).expect("draft");
        let payload: serde_json::Value =
            serde_json::from_str(&draft.input.input_json).expect("payload");
        assert_eq!(payload["parentBps"], 8000);
        assert_eq!(payload["associateBps"], 3000);
        assert_eq!(payload["previousInterest"], "0");
        assert_eq!(payload["associateImpairment"], "0");
        let draft =
            build_calc_create(&write, "manufacturing_cost", "THB", 2, "", &empty).expect("draft");
        let payload: serde_json::Value =
            serde_json::from_str(&draft.input.input_json).expect("payload");
        assert!(payload["receipts"].as_array().expect("receipts").is_empty());
        assert!(payload["issues"].as_array().expect("issues").is_empty());
        assert_eq!(payload["openingQuantityMilli"], "1000");
        let mut values = BTreeMap::new();
        values.insert("receiptQuantityMilli".to_owned(), "250".to_owned());
        values.insert("receiptValue".to_owned(), "12.50".to_owned());
        values.insert("issueQuantityMilli".to_owned(), "100".to_owned());
        let draft =
            build_calc_create(&write, "manufacturing_cost", "THB", 2, "", &values).expect("draft");
        let payload: serde_json::Value =
            serde_json::from_str(&draft.input.input_json).expect("payload");
        assert_eq!(payload["receipts"][0]["quantityMilli"], "250");
        assert_eq!(payload["receipts"][0]["value"], "12.50");
        assert_eq!(payload["issues"][0]["quantityMilli"], "100");
        let draft =
            build_calc_create(&write, "reconciliation", "THB", 3, "", &empty).expect("draft");
        let payload: serde_json::Value =
            serde_json::from_str(&draft.input.input_json).expect("payload");
        assert_eq!(payload["allocations"][0]["reference"], "A");
        assert_eq!(payload["allocations"][1]["amount"], "0");
        let fields = calc_create_fields("cash_flow").expect("fields");
        assert_eq!(fields.len(), 8);
        assert_eq!(fields[0], ("openingCash", "Opening cash", "0"));
        assert_eq!(calc_create_fields("bogus"), None);
        assert_eq!(CALC_CREATE_KINDS.len(), 6);
        assert_eq!(CALC_CREATE_SCALES, [0, 2, 3]);
    }

    #[test]
    fn calc_create_gating_validation_notice_and_confirm() {
        use std::collections::BTreeMap;
        let viewer = viewer_access();
        assert!(!can_create_calc(&viewer));
        assert!(can_create_calc(&full_access()));
        let note = calc_create_write_note(&viewer).expect("note");
        assert!(note.contains("finance.write"), "{note}");
        assert_eq!(calc_create_write_note(&full_access()), None);
        let empty = BTreeMap::new();
        assert!(build_calc_create(&viewer, "cash_flow", "THB", 2, "", &empty).is_err());
        assert!(build_calc_create(&full_access(), "cash_flow", "TH", 2, "", &empty).is_err());
        assert!(build_calc_create(&full_access(), "cash_flow", "THB", 9, "", &empty).is_ok());
        let mut bad = BTreeMap::new();
        bad.insert("openingCash".to_owned(), "x".to_owned());
        assert!(build_calc_create(&full_access(), "cash_flow", "THB", 2, "", &bad).is_err());
        let draft =
            build_calc_create(&full_access(), "cash_flow", "THB", 2, "period-1", &empty).expect("draft");
        let created = CreatedCalc {
            id: "run-9".to_owned(),
            kind: "cash_flow".to_owned(),
            status: "prepared".to_owned(),
            version: 1,
            source_hash: "hash-9".to_owned(),
            result_json: "{}".to_owned(),
        };
        let labels = calc_labels();
        let notice = calc_create_notice(&created, &draft, &labels);
        assert!(notice.contains("Cash flow"), "{notice}");
        assert!(notice.contains("run-9"), "{notice}");
        let mut found = calc_detail("prepared", full_access(), Some("preparer-1"), None);
        found.run.id = "run-9".to_owned();
        found.run.kind = "cash_flow".to_owned();
        found.run.version = 1;
        found.run.source_hash = "hash-9".to_owned();
        found.run.currency = "THB".to_owned();
        found.run.currency_scale = 2;
        found.run.period_id = Some("period-1".to_owned());
        assert!(confirm_calc_create(&created, &draft, &found).is_ok());
        found.run.source_hash = "other".to_owned();
        assert!(confirm_calc_create(&created, &draft, &found).is_err());
        found.run.source_hash = "hash-9".to_owned();
        found.run.period_id = None;
        assert!(confirm_calc_create(&created, &draft, &found).is_err());
    }

    #[test]
    fn calc_tab_round_trips() {
        assert_eq!(FinanceTab::Engines.id(), "engines");
        assert_eq!(FinanceTab::Engines.label(), "Calculations");
        assert_eq!(finance_tab("engines"), Some(FinanceTab::Engines));
        assert!(FinanceTab::ALL.contains(&FinanceTab::Engines));
        assert_eq!(FinanceTab::ALL.len(), 27);
    }

    #[test]
    fn calculation_run_record_denial_strict_id_and_section_guard() {
        let mut denied = Access::none();
        denied.read = false;
        assert_eq!(
            calculation_run_denied_note(&denied).as_deref(),
            Some("Your role cannot view this calculation run.")
        );
        denied.read = true;
        assert_eq!(calculation_run_denied_note(&denied), None);
        let detail = CalcDetail {
            run: CalcRun {
                id: "run-1".to_owned(),
                kind: "allocation".to_owned(),
                status: "prepared".to_owned(),
                version: 2,
                currency: "THB".to_owned(),
                currency_scale: 2,
                policy_id: None,
                policy_version: 1,
                period_id: Some("period-1".to_owned()),
                source_hash: "hash-1".to_owned(),
                prepared_by: "preparer-1".to_owned(),
                reviewed_by: None,
                approved_by: None,
                journal_id: None,
            },
            input: "{\"total\":\"100.00\"}".to_owned(),
            result: "{\"allocated\":{}}".to_owned(),
            explanation: "{\"engine\":\"allocation-v1\"}".to_owned(),
            engine: None,
            events: Vec::new(),
            access: Access {
                read: true,
                write: true,
                approve: true,
                pay: true,
                role: Some("accountant".to_owned()),
            },
            current_user_id: Some("reviewer-1".to_owned()),
        };
        assert!(calculation_run_is(&detail, "run-1"));
        assert!(calculation_run_is(&detail, "  run-1  "));
        assert!(!calculation_run_is(&detail, "run-2"));
        assert!(!calculation_run_is(&detail, ""));
        assert!(!calculation_run_is(&detail, "   "));
        assert_eq!(record_section(None), Some("overview"));
        assert_eq!(record_section(Some("overview")), Some("overview"));
        assert_eq!(record_section(Some("history")), None);
        let mut viewer = detail.clone();
        viewer.run.status = "reviewed".to_owned();
        viewer.access = Access {
            read: true,
            write: false,
            approve: false,
            pay: false,
            role: Some("viewer".to_owned()),
        };
        assert!(!can_decide_calc(&viewer, "approve"));
    }
}
