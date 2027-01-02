use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, AssetBook, AssetPolicy, AssetPolicyBookInput, AssetPolicyDetail,
    AssetPolicyDetailOutcome, AssetPolicyPrepareInput, AssetPolicyReversalInput, AssetPolicyRun,
    AssetPolicyRunDetail, AssetPolicyRunDetailOutcome, AssetPolicyRunInput, AssetPolicyWorkspace,
    AssetRef, DecidedAssetPolicy, DecidedAssetPolicyRun, FinanceError, FinancePort,
    PreparedAssetPolicy, PreparedAssetPolicyRun, ReversedAssetPolicyRun, asset_decision_key,
    asset_policy_action, asset_prepare_key, asset_reverse_key, asset_run_action,
    asset_run_decide_key, asset_run_prepare_key, parse_minor, valid_date, validate_asset_decision,
    validate_asset_prepare, validate_asset_reverse, validate_asset_run_prepare,
};

use super::{
    AppPort, CSS, Row, View, accrual_different_user, accrual_same_user, accrual_version, ctx_scope,
    error_line, fail_block, head, join_bits, money, not_found, record_section, view,
};

pub fn asset_label(asset: &AssetRef) -> String {
    let number = asset.asset_number.trim();
    let name = asset.name.trim();
    if !number.is_empty() && !name.is_empty() {
        format!("{number} · {name}")
    } else if !number.is_empty() {
        number.to_owned()
    } else if !name.is_empty() {
        name.to_owned()
    } else {
        asset.id.clone()
    }
}

pub fn asset_book_name(workspace: &AssetPolicyWorkspace, chart_id: &str) -> String {
    workspace
        .books
        .iter()
        .find(|book| book.id == chart_id)
        .map(|book| {
            if book.name.trim().is_empty() {
                book.id.clone()
            } else {
                book.name.clone()
            }
        })
        .unwrap_or_else(|| chart_id.to_owned())
}

pub fn books_for_asset<'a>(
    workspace: &'a AssetPolicyWorkspace,
    asset: &AssetRef,
) -> Vec<&'a AssetBook> {
    workspace
        .books
        .iter()
        .filter(|book| {
            book.id == asset.chart_id
                || book.primary_chart_id.as_deref() == Some(asset.chart_id.as_str())
        })
        .collect()
}

pub fn asset_method_label(method: &str) -> String {
    match method {
        "straight_line" => "Straight line".to_owned(),
        "declining_balance" => "Declining balance".to_owned(),
        "units_of_production" => "Units of production".to_owned(),
        other => other.to_owned(),
    }
}

pub fn asset_policy_row(policy: &AssetPolicy, workspace: &AssetPolicyWorkspace) -> Row {
    let asset = workspace
        .assets
        .iter()
        .find(|item| item.id == policy.asset_id);
    let title = asset.map(asset_label).unwrap_or_else(|| policy.asset_id.clone());
    let methods = policy
        .content
        .books
        .iter()
        .map(|book| {
            format!(
                "{} {}",
                asset_book_name(workspace, &book.chart_id),
                asset_method_label(&book.method)
            )
        })
        .collect::<Vec<String>>()
        .join(" · ");
    Row {
        id: policy.id.clone(),
        title,
        sub: join_bits(&[&policy.status, &methods]),
        amount: format!("v{}", policy.version),
    }
}

pub fn asset_run_row(run: &AssetPolicyRun) -> Row {
    Row {
        id: run.id.clone(),
        title: run.entry_date.clone(),
        sub: join_bits(&[
            &run.status,
            &format!("month {}", run.ordinal),
            &format!("{} book(s)", run.result.books.len()),
        ]),
        amount: format!("v{}", run.version),
    }
}

pub fn asset_summary(workspace: &AssetPolicyWorkspace) -> String {
    join_bits(&[
        &format!("{} assets in service", workspace.assets.len()),
        &format!("{} policies", workspace.policies.len()),
        &format!(
            "{} draft policies",
            workspace.policies.iter().filter(|item| item.status == "draft").count()
        ),
        &format!(
            "{} active policies",
            workspace.policies.iter().filter(|item| item.status == "active").count()
        ),
        &format!(
            "{} depreciation runs",
            workspace.runs.len()
        ),
        &format!(
            "{} draft runs",
            workspace.runs.iter().filter(|item| item.status == "draft").count()
        ),
    ])
}

pub fn asset_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view asset policies but cannot prepare them. Preparing needs the finance.write permission."
                .to_owned(),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetBookForm {
    pub chart_id: String,
    pub chart_name: String,
    pub method: String,
    pub rate_pct: String,
    pub units: String,
}

pub fn asset_book_forms(
    workspace: &AssetPolicyWorkspace,
    asset_id: &str,
    initial: Option<&AssetPolicy>,
) -> Vec<AssetBookForm> {
    let Some(asset) = workspace.assets.iter().find(|item| item.id == asset_id) else {
        return Vec::new();
    };
    books_for_asset(workspace, asset)
        .into_iter()
        .map(|book| {
            let terms = initial.and_then(|policy| {
                policy
                    .content
                    .books
                    .iter()
                    .find(|item| item.chart_id == book.id)
            });
            AssetBookForm {
                chart_id: book.id.clone(),
                chart_name: asset_book_name(workspace, &book.id),
                method: terms
                    .map(|item| item.method.clone())
                    .unwrap_or_else(|| "straight_line".to_owned()),
                rate_pct: terms
                    .and_then(|item| item.annual_rate_bps)
                    .map(|bps| format!("{}.{:02}", bps / 100, bps % 100))
                    .unwrap_or_default(),
                units: terms
                    .and_then(|item| item.total_units)
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
            }
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyPrepareDraft {
    pub input: AssetPolicyPrepareInput,
    pub asset_label: String,
    pub book_lines: Vec<String>,
    pub revising: bool,
}

pub fn parse_asset_dimensions(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!(
                "Dimensions line {}: use one code=value entry per line.",
                index + 1
            ));
        };
        let key = key.trim().to_owned();
        let value = value.trim().to_owned();
        if key.is_empty() || value.is_empty() {
            return Err(format!(
                "Dimensions line {}: use one code=value entry per line.",
                index + 1
            ));
        }
        if out.iter().any(|(seen, _)| seen == &key) {
            return Err(format!("Dimension {key} is repeated."));
        }
        out.push((key, value));
    }
    Ok(out)
}

pub fn build_asset_prepare(
    workspace: &AssetPolicyWorkspace,
    asset_id: &str,
    initial: Option<&AssetPolicy>,
    effective_date: &str,
    adopt_legacy: bool,
    forms: &[AssetBookForm],
    dimensions_text: &str,
    reason: &str,
) -> Result<AssetPolicyPrepareDraft, String> {
    if let Some(note) = asset_write_note(&workspace.access) {
        return Err(note);
    }
    let asset = workspace
        .assets
        .iter()
        .find(|item| item.id == asset_id.trim())
        .ok_or_else(|| "Choose an asset that is in service.".to_owned())?;
    if let Some(parent) = initial {
        if parent.asset_id != asset.id {
            return Err("Refresh the policy, then prepare the revision again.".into());
        }
        if parent.status != "active" {
            return Err("Only an active policy can be revised.".into());
        }
    }
    let enabled = books_for_asset(workspace, asset);
    if enabled.is_empty() {
        return Err(
            "No enabled book is available for this asset. Configure its book mapping first."
                .into(),
        );
    }
    if forms.len() != enabled.len()
        || forms
            .iter()
            .zip(enabled.iter())
            .any(|(form, book)| form.chart_id != book.id)
    {
        return Err("Refresh the asset policies, then prepare the policy again.".into());
    }
    let mut books = Vec::with_capacity(forms.len());
    let mut book_lines = Vec::with_capacity(forms.len());
    for form in forms.iter() {
        let label = format!("{}: ", form.chart_name);
        let book = match form.method.as_str() {
            "straight_line" => AssetPolicyBookInput {
                chart_id: form.chart_id.clone(),
                method: "straight_line".to_owned(),
                annual_rate_bps: None,
                total_units: None,
            },
            "declining_balance" => {
                let bps = parse_minor(&form.rate_pct).ok_or_else(|| {
                    format!("{label}annual rate must be a percentage with at most two decimal places.")
                })?;
                if !(1..=10_000).contains(&bps) {
                    return Err(format!(
                        "{label}annual rate must be above 0% and at most 100%."
                    ));
                }
                AssetPolicyBookInput {
                    chart_id: form.chart_id.clone(),
                    method: "declining_balance".to_owned(),
                    annual_rate_bps: Some(bps),
                    total_units: None,
                }
            }
            "units_of_production" => {
                let units: i64 = form.units.trim().parse().map_err(|_| {
                    format!("{label}lifetime units must be a whole number.")
                })?;
                if !(1..=1_000_000_000).contains(&units) {
                    return Err(format!(
                        "{label}lifetime units must be between 1 and 1,000,000,000."
                    ));
                }
                AssetPolicyBookInput {
                    chart_id: form.chart_id.clone(),
                    method: "units_of_production".to_owned(),
                    annual_rate_bps: None,
                    total_units: Some(units),
                }
            }
            _ => return Err(format!("{label}choose a depreciation method.")),
        };
        let detail = match book.method.as_str() {
            "declining_balance" => format!(
                "{} · Declining balance · {}% a year",
                form.chart_name,
                form.rate_pct.trim()
            ),
            "units_of_production" => format!(
                "{} · Units of production · {} lifetime units",
                form.chart_name,
                book.total_units.unwrap_or_default()
            ),
            _ => format!("{} · Straight line", form.chart_name),
        };
        book_lines.push(detail);
        books.push(book);
    }
    let effective = effective_date.trim();
    let input = AssetPolicyPrepareInput {
        asset_id: asset.id.clone(),
        expected_version: asset.version,
        parent_id: initial.map(|item| item.id.clone()),
        parent_version: initial.map(|item| item.version),
        effective_date: if effective.is_empty() {
            None
        } else {
            Some(effective.to_owned())
        },
        adopt_legacy: if adopt_legacy && initial.is_none() && asset.accumulated_depreciation_minor > 0 {
            Some(true)
        } else {
            None
        },
        books,
        dimensions: parse_asset_dimensions(dimensions_text)?,
        reason: reason.trim().to_owned(),
    };
    validate_asset_prepare(&input)?;
    Ok(AssetPolicyPrepareDraft {
        input,
        asset_label: asset_label(asset),
        book_lines,
        revising: initial.is_some(),
    })
}

pub fn asset_prepare_notice(
    prepared: &PreparedAssetPolicy,
    draft: &AssetPolicyPrepareDraft,
) -> String {
    format!(
        "Depreciation policy for {} prepared — server confirms status {} (version {}). An independent approver must activate it.",
        draft.asset_label, prepared.status, prepared.version
    )
}

pub fn confirm_asset_prepare(
    prepared: &PreparedAssetPolicy,
    draft: &AssetPolicyPrepareDraft,
    workspace: &AssetPolicyWorkspace,
) -> Result<(), String> {
    let found = workspace
        .policies
        .iter()
        .find(|item| item.id == prepared.id)
        .ok_or_else(|| "Confirmation mismatch: the prepared policy was not found.".to_owned())?;
    if found.status != prepared.status
        || found.version != prepared.version
        || found.asset_id != draft.input.asset_id
        || found.content.books.len() != draft.input.books.len()
        || found
            .content
            .books
            .iter()
            .zip(draft.input.books.iter())
            .any(|(left, right)| {
                left.chart_id != right.chart_id
                    || left.method != right.method
                    || left.annual_rate_bps != right.annual_rate_bps
                    || left.total_units != right.total_units
            })
    {
        return Err("Confirmation mismatch: the prepared policy differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetDecisionDraft {
    pub target_id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub label: String,
}

pub fn asset_policy_decide_basis(
    policy: &AssetPolicy,
    workspace: &AssetPolicyWorkspace,
) -> Option<i64> {
    if policy.status != "draft" || !workspace.access.approve {
        return None;
    }
    if !accrual_different_user(
        workspace.current_user_id.as_deref(),
        &policy.prepared_by,
    ) {
        return None;
    }
    accrual_version(policy.version)
}

pub fn can_decide_asset_policy(policy: &AssetPolicy, workspace: &AssetPolicyWorkspace) -> bool {
    asset_policy_decide_basis(policy, workspace).is_some()
}

pub fn asset_policy_decide_note(
    policy: &AssetPolicy,
    workspace: &AssetPolicyWorkspace,
) -> Option<String> {
    if can_decide_asset_policy(policy, workspace) {
        return None;
    }
    if accrual_same_user(workspace.current_user_id.as_deref(), &policy.prepared_by) {
        return Some(
            "Waiting for an independent Finance approver. The preparer cannot approve this policy — the server refuses self-review."
                .to_owned(),
        );
    }
    if policy.status != "draft" {
        return Some(format!(
            "Only a draft depreciation policy can be approved or rejected. This policy is {}",
            policy.status
        ));
    }
    if !workspace.access.approve {
        return Some(
            "Your role can view this policy but cannot decide it. Deciding needs the finance.approve permission."
                .to_owned(),
        );
    }
    Some("Refresh the depreciation policy, then decide it again.".to_owned())
}

pub fn build_asset_policy_decision(
    policy: &AssetPolicy,
    workspace: &AssetPolicyWorkspace,
    action: &str,
    reason: &str,
) -> Result<AssetDecisionDraft, String> {
    let action = asset_policy_action(action)
        .ok_or_else(|| "Refresh the depreciation policy, then decide it again.".to_owned())?;
    let version = asset_policy_decide_basis(policy, workspace).ok_or_else(|| {
        asset_policy_decide_note(policy, workspace)
            .unwrap_or_else(|| "Refresh the depreciation policy, then decide it again.".to_owned())
    })?;
    validate_asset_decision(version, reason)?;
    let label = workspace
        .assets
        .iter()
        .find(|item| item.id == policy.asset_id)
        .map(asset_label)
        .unwrap_or_else(|| policy.asset_id.clone());
    Ok(AssetDecisionDraft {
        target_id: policy.id.clone(),
        action: action.to_owned(),
        expected_version: version,
        reason: reason.trim().to_owned(),
        label,
    })
}

pub fn asset_policy_decision_notice(
    decided: &DecidedAssetPolicy,
    draft: &AssetDecisionDraft,
) -> String {
    let verb = if draft.action == "approve" {
        "approved"
    } else {
        "rejected"
    };
    format!(
        "Depreciation policy for {} {verb} — server confirms state {} (version {}).",
        draft.label, decided.status, decided.version
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetRunPrepareDraft {
    pub input: AssetPolicyRunInput,
    pub policy_id: String,
    pub asset_label: String,
}

pub fn asset_service_month(asset: &AssetRef) -> Option<String> {
    let date = asset.in_service_date.trim();
    if date.len() != 10 || !valid_date(date) {
        return None;
    }
    let year: i64 = date.get(0..4)?.parse().ok()?;
    let month: i64 = date.get(5..7)?.parse().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    let total = year
        .checked_mul(12)?
        .checked_add(month - 1)?
        .checked_add(asset.completed_depreciation_months)?;
    let next_year = total.div_euclid(12);
    let next_month = total.rem_euclid(12) + 1;
    if !(0..=9999).contains(&next_year) {
        return None;
    }
    Some(format!("{next_year:04}-{next_month:02}"))
}

pub fn build_asset_run_prepare(
    workspace: &AssetPolicyWorkspace,
    policy: &AssetPolicy,
    period_id: &str,
    entry_date: &str,
    depreciation_month: &str,
    units_text: &str,
    usage_evidence: &str,
    reason: &str,
) -> Result<AssetRunPrepareDraft, String> {
    if let Some(note) = asset_write_note(&workspace.access) {
        return Err(note);
    }
    if policy.status != "active" {
        return Err("Only an active depreciation policy can prepare a monthly run.".into());
    }
    let asset = workspace
        .assets
        .iter()
        .find(|item| item.id == policy.asset_id)
        .ok_or_else(|| "Refresh the asset policies, then prepare the run again.".to_owned())?;
    if !workspace.periods.iter().any(|item| item.id == period_id.trim()) {
        return Err("Choose an open period for the depreciation run.".into());
    }
    let version = accrual_version(policy.version)
        .ok_or_else(|| "Refresh the depreciation policy, then prepare the run again.".to_owned())?;
    let month_text = depreciation_month.trim();
    let month = if month_text.is_empty() {
        Some(
            asset_service_month(asset)
                .ok_or_else(|| "Enter the asset service month (YYYY-MM).".to_owned())?,
        )
    } else {
        Some(month_text.to_owned())
    };
    let (units, evidence) = if policy.content.uses_units() {
        let units: i64 = units_text.trim().parse().map_err(|_| {
            "Usage this month must be a whole number of units (zero is allowed with reviewed reading evidence)."
                .to_owned()
        })?;
        (units, Some(usage_evidence.trim().to_owned()))
    } else {
        (0, None)
    };
    let input = AssetPolicyRunInput {
        expected_version: version,
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
        depreciation_month: month,
        units,
        usage_evidence: evidence,
        reason: reason.trim().to_owned(),
    };
    validate_asset_run_prepare(&input)?;
    Ok(AssetRunPrepareDraft {
        input,
        policy_id: policy.id.clone(),
        asset_label: asset_label(asset),
    })
}

pub fn asset_run_prepare_notice(
    prepared: &PreparedAssetPolicyRun,
    draft: &AssetRunPrepareDraft,
) -> String {
    format!(
        "Depreciation run for {} prepared — server confirms status {} (version {}), month ordinal {} across {} book(s). An independent approver must post it.",
        draft.asset_label,
        prepared.status,
        prepared.version,
        prepared.result.ordinal,
        prepared.result.books.len()
    )
}

pub fn confirm_asset_run_prepare(
    prepared: &PreparedAssetPolicyRun,
    draft: &AssetRunPrepareDraft,
    workspace: &AssetPolicyWorkspace,
) -> Result<(), String> {
    let found = workspace
        .runs
        .iter()
        .find(|item| item.id == prepared.id)
        .ok_or_else(|| "Confirmation mismatch: the prepared run was not found.".to_owned())?;
    if found.status != prepared.status
        || found.version != prepared.version
        || found.policy_id != draft.policy_id
        || found.ordinal != prepared.result.ordinal
    {
        return Err("Confirmation mismatch: the prepared run differs.".into());
    }
    Ok(())
}

pub fn asset_run_decide_basis(
    run: &AssetPolicyRun,
    workspace: &AssetPolicyWorkspace,
) -> Option<i64> {
    if run.status != "draft" || !workspace.access.approve {
        return None;
    }
    if !accrual_different_user(workspace.current_user_id.as_deref(), &run.prepared_by) {
        return None;
    }
    accrual_version(run.version)
}

pub fn can_decide_asset_run(run: &AssetPolicyRun, workspace: &AssetPolicyWorkspace) -> bool {
    asset_run_decide_basis(run, workspace).is_some()
}

pub fn asset_run_decide_note(
    run: &AssetPolicyRun,
    workspace: &AssetPolicyWorkspace,
) -> Option<String> {
    if can_decide_asset_run(run, workspace) {
        return None;
    }
    if accrual_same_user(workspace.current_user_id.as_deref(), &run.prepared_by) {
        return Some(
            "Waiting for an independent Finance approver. The preparer cannot post this run — the server refuses self-review."
                .to_owned(),
        );
    }
    if run.status != "draft" {
        return Some(format!(
            "Only a draft depreciation run can be posted or rejected. This run is {}",
            run.status
        ));
    }
    if !workspace.access.approve {
        return Some(
            "Your role can view this run but cannot decide it. Deciding needs the finance.approve permission."
                .to_owned(),
        );
    }
    Some("Refresh the depreciation run, then decide it again.".to_owned())
}

pub fn build_asset_run_decision(
    run: &AssetPolicyRun,
    workspace: &AssetPolicyWorkspace,
    action: &str,
    reason: &str,
) -> Result<AssetDecisionDraft, String> {
    let action = asset_run_action(action)
        .ok_or_else(|| "Refresh the depreciation run, then decide it again.".to_owned())?;
    let version = asset_run_decide_basis(run, workspace).ok_or_else(|| {
        asset_run_decide_note(run, workspace)
            .unwrap_or_else(|| "Refresh the depreciation run, then decide it again.".to_owned())
    })?;
    validate_asset_decision(version, reason)?;
    Ok(AssetDecisionDraft {
        target_id: run.id.clone(),
        action: action.to_owned(),
        expected_version: version,
        reason: reason.trim().to_owned(),
        label: format!("{} month {}", run.entry_date, run.ordinal),
    })
}

pub fn asset_run_decision_notice(
    decided: &DecidedAssetPolicyRun,
    draft: &AssetDecisionDraft,
) -> String {
    let verb = if draft.action == "post" {
        "posted"
    } else {
        "rejected"
    };
    format!(
        "Depreciation run ({}) {verb} — server confirms state {} (version {}), {} journal(s).",
        draft.label,
        decided.status,
        decided.version,
        decided.journal_ids.len()
    )
}

pub fn asset_reverse_basis(
    run: &AssetPolicyRun,
    workspace: &AssetPolicyWorkspace,
) -> Option<i64> {
    if run.status != "posted" || !workspace.access.approve {
        return None;
    }
    if !accrual_different_user(workspace.current_user_id.as_deref(), &run.prepared_by) {
        return None;
    }
    accrual_version(run.version)
}

pub fn can_reverse_asset_run(run: &AssetPolicyRun, workspace: &AssetPolicyWorkspace) -> bool {
    asset_reverse_basis(run, workspace).is_some()
}

pub fn asset_reverse_note(
    run: &AssetPolicyRun,
    workspace: &AssetPolicyWorkspace,
) -> Option<String> {
    if can_reverse_asset_run(run, workspace) {
        return None;
    }
    if accrual_same_user(workspace.current_user_id.as_deref(), &run.prepared_by) {
        return Some(
            "Waiting for an independent Finance approver. The preparer cannot reverse this posting — the server refuses self-review."
                .to_owned(),
        );
    }
    if run.status != "posted" {
        return Some(format!(
            "Only a posted depreciation run can be reversed. This run is {}",
            run.status
        ));
    }
    if !workspace.access.approve {
        return Some(
            "Your role can view this run but cannot reverse it. Reversing needs the finance.approve permission."
                .to_owned(),
        );
    }
    Some("Refresh the depreciation run, then reverse it again.".to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetReverseDraft {
    pub input: AssetPolicyReversalInput,
    pub run_id: String,
}

pub fn build_asset_reverse(
    run: &AssetPolicyRun,
    workspace: &AssetPolicyWorkspace,
    period_id: &str,
    entry_date: &str,
    reason: &str,
) -> Result<AssetReverseDraft, String> {
    let version = asset_reverse_basis(run, workspace).ok_or_else(|| {
        asset_reverse_note(run, workspace)
            .unwrap_or_else(|| "Refresh the depreciation run, then reverse it again.".to_owned())
    })?;
    if !workspace.periods.iter().any(|item| item.id == period_id.trim()) {
        return Err("Choose an open period for the reversal.".into());
    }
    let input = AssetPolicyReversalInput {
        expected_version: version,
        reason: reason.trim().to_owned(),
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
    };
    validate_asset_reverse(&input)?;
    Ok(AssetReverseDraft {
        input,
        run_id: run.id.clone(),
    })
}

pub fn asset_reverse_notice(
    reversed: &ReversedAssetPolicyRun,
    draft: &AssetReverseDraft,
) -> String {
    format!(
        "Depreciation run {} reversed — server confirms state {} (version {}), {} reversal journal(s).",
        draft.run_id,
        reversed.status,
        reversed.version,
        reversed.reversal_journal_ids.len()
    )
}

pub fn confirm_asset_record(
    workspace: &AssetPolicyWorkspace,
    id: &str,
    status: &str,
    version: i64,
    is_run: bool,
) -> Result<(), String> {
    let found = if is_run {
        workspace
            .runs
            .iter()
            .find(|item| item.id == id)
            .map(|item| (item.status.clone(), item.version))
    } else {
        workspace
            .policies
            .iter()
            .find(|item| item.id == id)
            .map(|item| (item.status.clone(), item.version))
    };
    match found {
        Some((found_status, found_version)) if found_status == status && found_version == version => {
            Ok(())
        }
        _ => Err("Confirmation mismatch: the record differs after re-read.".into()),
    }
}

pub fn confirm_asset_reverse(
    reversed: &ReversedAssetPolicyRun,
    draft: &AssetReverseDraft,
    workspace: &AssetPolicyWorkspace,
) -> Result<(), String> {
    if reversed.id != draft.run_id {
        return Err("Confirmation mismatch: the reversed run differs.".into());
    }
    confirm_asset_record(workspace, &reversed.id, &reversed.status, reversed.version, true)
}


fn held_asset_prepare_uncertain(
    held: Option<&PreparedAssetPrepare>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_asset_prepare_line(held: &PreparedAssetPrepare) -> String {
    format!(
        "Result unknown: this depreciation policy ({}) may already have been prepared. Try again resends exactly this policy under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the asset policies, or reload, to see whether it landed before changing anything.",
        held.input.asset_label
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedAssetPrepare {
    input: AssetPolicyPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AssetPrepareAttempt {
    key: String,
    input: AssetPolicyPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AssetPrepareReceipt {
    prepared: PreparedAssetPolicy,
    input: AssetPolicyPrepareDraft,
}

#[allow(non_snake_case)]
fn AssetPrepareView(
    port: Arc<dyn FinancePort>,
    workspace: AssetPolicyWorkspace,
    initial: Option<AssetPolicy>,
    prefix: String,
    done: Callback<()>,
) -> Element {
    if workspace.access.can_write() {
        AssetPrepareForm(port, workspace, initial, prefix, done)
    } else {
        match asset_write_note(&workspace.access) {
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
fn AssetPrepareForm(
    port: Arc<dyn FinancePort>,
    workspace: AssetPolicyWorkspace,
    initial: Option<AssetPolicy>,
    prefix: String,
    done: Callback<()>,
) -> Element {
    let first_asset = initial
        .as_ref()
        .map(|item| item.asset_id.clone())
        .or_else(|| workspace.assets.first().map(|item| item.id.clone()))
        .unwrap_or_default();
    let first_forms = asset_book_forms(&workspace, &first_asset, initial.as_ref());
    let first_dims = initial
        .as_ref()
        .map(|item| {
            item.content
                .dimensions
                .iter()
                .map(|(key, value)| format!("{key}={value}"))
                .collect::<Vec<String>>()
                .join("\n")
        })
        .unwrap_or_default();
    let revising = initial.is_some();
    let mut asset_sel = use_signal(|| first_asset.clone());
    let mut forms_sig = use_signal(|| first_forms.clone());
    let mut effective_in = use_signal(String::new);
    let mut adopt_in = use_signal(|| false);
    let mut dims_in = use_signal(|| first_dims.clone());
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedAssetPrepare>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<AssetPrepareAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<AssetPrepareReceipt>);
    let submit_port = port.clone();
    let submit_res = use_resource(move || {
        let p = submit_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.prepare_asset_policy(&a.input.input, &a.key).await,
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
        let outcome = (*submit_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(prepared_policy) => {
                latched_uncertain.set(false);
                receipt.set(Some(AssetPrepareReceipt {
                    prepared: prepared_policy,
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
                Some(_) => Some(p.get_asset_policy_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let workspace_prepare = workspace.clone();
    let initial_prepare = initial.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_asset_prepare_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_asset_prepare_line(held_item)));
            }
            return;
        }
        match build_asset_prepare(
            &workspace_prepare,
            &asset_sel.read().clone(),
            initial_prepare.as_ref(),
            &effective_in.read().clone(),
            *adopt_in.read(),
            &forms_sig.read().clone(),
            &dims_in.read().clone(),
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| asset_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedAssetPrepare { input, key }));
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
        attempt.set(Some(AssetPrepareAttempt {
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
    let workspace_asset = workspace.clone();
    let asset_now = asset_sel.read().clone();
    let forms_now = forms_sig.read().clone();
    let effective_now = effective_in.read().clone();
    let adopt_now = *adopt_in.read();
    let dims_now = dims_in.read().clone();
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_asset_prepare_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let chosen_asset = workspace
        .assets
        .iter()
        .find(|item| item.id == asset_now)
        .cloned();
    let show_adopt = !revising
        && chosen_asset
            .as_ref()
            .is_some_and(|item| item.accumulated_depreciation_minor > 0);
    let title = if revising {
        "Prepare a revised depreciation policy"
    } else {
        "Prepare depreciation policies"
    };
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "{title}" }
            p { class: "fin-muted", "Prepare one reviewed method per enabled book for an asset in service. An independent approver must activate the draft — the preparer cannot approve it. Straight line assigns the final cent in the last full month; declining balance caps depreciation at the residual value; units of production uses cumulative reviewed readings." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This policy draft was prepared below. It appears in the policies list above." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{prefix}-asset", "Recognized asset" }
                if workspace.assets.is_empty() {
                    p { class: "fin-muted", "No asset is in service in this workspace." }
                } else {
                    select {
                        id: "{prefix}-asset",
                        class: "fin-select",
                        value: "{asset_now}",
                        disabled: busy || locked || revising,
                        onchange: move |event| {
                            let next = event.value();
                            asset_sel.set(next.clone());
                            forms_sig.set(asset_book_forms(&workspace_asset, &next, None));
                            reset_prepared.call(());
                        },
                        for asset in workspace.assets.clone() {
                            option { key: "{asset.id}", value: "{asset.id}", "{asset_label(&asset)}" }
                        }
                    }
                }
                label { class: "fin-label", r#for: "{prefix}-effective", "First date under this policy (optional)" }
                input {
                    id: "{prefix}-effective",
                    class: "fin-input",
                    value: "{effective_now}",
                    placeholder: "YYYY-MM-DD",
                    disabled: busy || locked,
                    oninput: move |event| { effective_in.set(event.value()); reset_prepared.call(()); }
                }
                if show_adopt {
                    label { class: "fin-label",
                        input {
                            r#type: "checkbox",
                            class: "fin-check",
                            checked: adopt_now,
                            disabled: busy || locked,
                            onclick: move |_| {
                                let next = !*adopt_in.read();
                                adopt_in.set(next);
                                reset_prepared.call(());
                            },
                        }
                        " Adopt the retained depreciation history"
                    }
                    if let Some(asset) = &chosen_asset {
                        p { class: "fin-muted", "Primary book accumulated depreciation: {money(asset.accumulated_depreciation_minor, &asset.currency)}. The reviewer receives the original journals and each book's carrying basis. Posted history stays intact." }
                    }
                }
                if forms_now.is_empty() {
                    p { class: "fin-muted", "No enabled book is available for this asset. Configure its book mapping first." }
                }
                for (index, form) in forms_now.iter().enumerate() {
                    div { key: "{form.chart_id}", class: "fin-void",
                        p { class: "fin-void-title", "{form.chart_name}" }
                        label { class: "fin-label", r#for: "{prefix}-book-{index}-method", "Depreciation method" }
                        select {
                            id: "{prefix}-book-{index}-method",
                            class: "fin-select",
                            value: "{form.method}",
                            disabled: busy || locked,
                            onchange: move |event| {
                                let mut next = forms_sig.read().clone();
                                if let Some(slot) = next.get_mut(index) {
                                    slot.method = event.value();
                                }
                                forms_sig.set(next);
                                reset_prepared.call(());
                            },
                            option { value: "straight_line", "Straight line" }
                            option { value: "declining_balance", "Declining balance" }
                            option { value: "units_of_production", "Units of production" }
                        }
                        if form.method == "declining_balance" {
                            label { class: "fin-label", r#for: "{prefix}-book-{index}-rate", "Annual depreciation rate (%)" }
                            input {
                                id: "{prefix}-book-{index}-rate",
                                class: "fin-input",
                                value: "{form.rate_pct}",
                                placeholder: "20",
                                disabled: busy || locked,
                                oninput: move |event| {
                                    let mut next = forms_sig.read().clone();
                                    if let Some(slot) = next.get_mut(index) {
                                        slot.rate_pct = event.value();
                                    }
                                    forms_sig.set(next);
                                    reset_prepared.call(());
                                }
                            }
                        }
                        if form.method == "units_of_production" {
                            label { class: "fin-label", r#for: "{prefix}-book-{index}-units", "Reviewed lifetime units" }
                            input {
                                id: "{prefix}-book-{index}-units",
                                class: "fin-input",
                                value: "{form.units}",
                                placeholder: "10000",
                                disabled: busy || locked,
                                oninput: move |event| {
                                    let mut next = forms_sig.read().clone();
                                    if let Some(slot) = next.get_mut(index) {
                                        slot.units = event.value();
                                    }
                                    forms_sig.set(next);
                                    reset_prepared.call(());
                                }
                            }
                        }
                    }
                }
                label { class: "fin-label", r#for: "{prefix}-dimensions", "Dimensions · one code=value per line" }
                textarea {
                    id: "{prefix}-dimensions",
                    class: "fin-input",
                    value: "{dims_now}",
                    disabled: busy || locked,
                    oninput: move |event| { dims_in.set(event.value()); reset_prepared.call(()); }
                }
                label { class: "fin-label", r#for: "{prefix}-reason", "Policy evidence and reason" }
                input {
                    id: "{prefix}-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()),
                            if revising { "Prepare revised policy" } else { "Prepare policy review" } }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending policy…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared depreciation policy" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Asset" } dd { "{current.input.asset_label}" } }
                            div { class: "fin-field", dt { "Basis version" } dd { "{current.input.input.expected_version}" } }
                            for line in current.input.book_lines.clone() {
                                div { class: "fin-field", dt { "Book" } dd { "{line}" } }
                            }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this policy. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare policy" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh policies" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_asset_prepare_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this policy, so none was prepared. Try again resends exactly this policy under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh policies" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Policy draft prepared" }
                    p { class: "fin-balance-ok", role: "status", "{asset_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "State" } dd { "{current_receipt.prepared.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.prepared.version}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the asset policies…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The policy was confirmed, but the asset policies could not be re-read ({error_line(error)}). Reopen the policies list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_asset_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the draft policy appears in the policies list with these terms." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the policies list before doing anything else with it." }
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

fn held_asset_decision_uncertain(
    held: Option<&PreparedAssetDecision>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_asset_decision_line(held: &PreparedAssetDecision) -> String {
    format!(
        "Result unknown: this depreciation decision ({}, {}) may already have applied. Try again resends exactly this decision under the same reference, so it cannot decide twice. Terms are locked until this resolves — check the record, or reload, to see whether it landed before changing anything.",
        held.input.label, held.input.action
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedAssetDecision {
    input: AssetDecisionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AssetDecisionAttempt {
    key: String,
    input: AssetDecisionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AssetDecisionReceipt {
    id: String,
    status: String,
    version: i64,
    journal_ids: Vec<String>,
    input: AssetDecisionDraft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AssetDecideKind {
    Policy,
    Run,
}

#[allow(non_snake_case)]
fn AssetPolicyDecideView(
    port: Arc<dyn FinancePort>,
    policy: AssetPolicy,
    workspace: AssetPolicyWorkspace,
    done: Callback<()>,
) -> Element {
    if asset_policy_decide_basis(&policy, &workspace).is_some() {
        AssetDecisionForm(
            port,
            AssetDecideKind::Policy,
            workspace,
            Some(policy),
            None,
            done,
        )
    } else if policy.status == "draft" {
        match asset_policy_decide_note(&policy, &workspace) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    } else {
        rsx! {}
    }
}

#[allow(non_snake_case)]
fn AssetRunDecideView(
    port: Arc<dyn FinancePort>,
    run: AssetPolicyRun,
    workspace: AssetPolicyWorkspace,
    done: Callback<()>,
) -> Element {
    if asset_run_decide_basis(&run, &workspace).is_some() {
        AssetDecisionForm(port, AssetDecideKind::Run, workspace, None, Some(run), done)
    } else if run.status == "draft" {
        match asset_run_decide_note(&run, &workspace) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    } else {
        rsx! {}
    }
}

#[allow(non_snake_case)]
fn AssetDecisionForm(
    port: Arc<dyn FinancePort>,
    kind: AssetDecideKind,
    workspace: AssetPolicyWorkspace,
    policy: Option<AssetPolicy>,
    run: Option<AssetPolicyRun>,
    done: Callback<()>,
) -> Element {
    let is_run = kind == AssetDecideKind::Run;
    let target_id = match (&policy, &run) {
        (Some(item), _) => item.id.clone(),
        (_, Some(item)) => item.id.clone(),
        _ => String::new(),
    };
    let prefix = if is_run {
        format!("fin-asset-run-{target_id}")
    } else {
        format!("fin-asset-policy-{target_id}")
    };
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedAssetDecision>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<AssetDecisionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<AssetDecisionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run_tick = tick.read();
            match attempt.read().clone() {
                Some(a) => {
                    let outcome = if is_run {
                        p.decide_asset_run(
                            &a.input.target_id,
                            &a.input.action,
                            a.input.expected_version,
                            &a.input.reason,
                            &a.key,
                        )
                        .await
                        .map(|decided| {
                            (
                                decided.id,
                                decided.status,
                                decided.version,
                                decided.journal_ids,
                            )
                        })
                    } else {
                        p.decide_asset_policy(
                            &a.input.target_id,
                            &a.input.action,
                            a.input.expected_version,
                            &a.input.reason,
                            &a.key,
                        )
                        .await
                        .map(|decided| {
                            (
                                decided.id,
                                decided.status,
                                decided.version,
                                Vec::new(),
                            )
                        })
                    };
                    Some((a.key.clone(), outcome))
                }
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
            Ok((id, status, version, journal_ids)) => {
                latched_uncertain.set(false);
                receipt.set(Some(AssetDecisionReceipt {
                    id,
                    status,
                    version,
                    journal_ids,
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
                Some(_) => Some(p.get_asset_policy_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let policy_build = policy.clone();
    let run_build = run.clone();
    let workspace_build = workspace.clone();
    let prepare_cb = Callback::new(move |action: String| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_asset_decision_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_asset_decision_line(held_item)));
            }
            return;
        }
        let built = if is_run {
            match &run_build {
                Some(item) => {
                    build_asset_run_decision(item, &workspace_build, &action, &reason_in.read())
                }
                None => Err("Refresh the depreciation run, then decide it again.".to_owned()),
            }
        } else {
            match &policy_build {
                Some(item) => build_asset_policy_decision(
                    item,
                    &workspace_build,
                    &action,
                    &reason_in.read(),
                ),
                None => Err("Refresh the depreciation policy, then decide it again.".to_owned()),
            }
        };
        match built {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                let keyed = erpx_client::new_intent_nonce().and_then(|nonce| {
                    if is_run {
                        asset_run_decide_key(&input.action, &nonce)
                    } else {
                        asset_decision_key(&input.action, &nonce)
                    }
                });
                match keyed {
                    Some(key) => {
                        prepared.set(Some(PreparedAssetDecision { input, key }));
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
        attempt.set(Some(AssetDecisionAttempt {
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
        || held_asset_decision_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let receipt_notice = receipt_now.as_ref().map(|current| {
        if is_run {
            asset_run_decision_notice(
                &DecidedAssetPolicyRun {
                    id: current.id.clone(),
                    status: current.status.clone(),
                    version: current.version,
                    journal_ids: current.journal_ids.clone(),
                },
                &current.input,
            )
        } else {
            asset_policy_decision_notice(
                &DecidedAssetPolicy {
                    id: current.id.clone(),
                    status: current.status.clone(),
                    version: current.version,
                },
                &current.input,
            )
        }
    });
    let approve_action = if is_run { "post" } else { "approve" };
    let approve_label = if is_run {
        "Prepare posting"
    } else {
        "Prepare approval"
    };
    let title = if is_run {
        "Decide this depreciation run"
    } else {
        "Decide this depreciation policy"
    };
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "{title}" }
            p { class: "fin-muted", "Deciding needs finance.approve by a different person than the preparer. The server re-checks this and refuses a record that changed since it was loaded." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This record was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{prefix}-reason", "Review reason" }
                input {
                    id: "{prefix}-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(approve_action.to_owned()), "{approve_label}" }
                        button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call("reject".to_owned()), "Prepare rejection" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending decision request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Record" } dd { "{current.input.label}" } }
                            div { class: "fin-field", dt { "Action" } dd { "{current.input.action}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Deciding…" } else { "Decide record" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh record" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_asset_decision_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the record is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh record" }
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
                    p { class: "fin-balance-ok", role: "status", "{receipt_notice.clone().unwrap_or_default()}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "State" } dd { "{current_receipt.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.version}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the asset policies…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the record could not be re-read ({error_line(error)}). Reopen the record before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_asset_record(found, &current_receipt.id, &current_receipt.status, current_receipt.version, is_run) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the record before doing anything else with it." }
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

fn held_asset_run_prepare_uncertain(
    held: Option<&PreparedAssetRunPrepare>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_asset_run_prepare_line(held: &PreparedAssetRunPrepare) -> String {
    format!(
        "Result unknown: this depreciation run ({}) may already have been prepared. Try again resends exactly this run under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the depreciation runs, or reload, to see whether it landed before changing anything.",
        held.input.asset_label
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedAssetRunPrepare {
    input: AssetRunPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AssetRunPrepareAttempt {
    key: String,
    input: AssetRunPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AssetRunPrepareReceipt {
    prepared: PreparedAssetPolicyRun,
    input: AssetRunPrepareDraft,
}

#[allow(non_snake_case)]
fn AssetRunPrepareView(
    port: Arc<dyn FinancePort>,
    workspace: AssetPolicyWorkspace,
    policy: AssetPolicy,
    done: Callback<()>,
) -> Element {
    if workspace.access.can_write() {
        AssetRunPrepareForm(port, workspace, policy, done)
    } else {
        match asset_write_note(&workspace.access) {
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
fn AssetRunPrepareForm(
    port: Arc<dyn FinancePort>,
    workspace: AssetPolicyWorkspace,
    policy: AssetPolicy,
    done: Callback<()>,
) -> Element {
    let prefix = format!("fin-asset-run-prepare-{}", policy.id);
    let default_month = workspace
        .assets
        .iter()
        .find(|item| item.id == policy.asset_id)
        .and_then(asset_service_month)
        .unwrap_or_default();
    let uses_units = policy.content.uses_units();
    let mut period_sel = use_signal(|| {
        workspace
            .periods
            .first()
            .map(|item| item.id.clone())
            .unwrap_or_default()
    });
    let mut entry_in = use_signal(String::new);
    let mut month_in = use_signal(|| default_month.clone());
    let mut units_in = use_signal(String::new);
    let mut evidence_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedAssetRunPrepare>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<AssetRunPrepareAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<AssetRunPrepareReceipt>);
    let submit_port = port.clone();
    let submit_res = use_resource(move || {
        let p = submit_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.prepare_asset_run(&a.input.policy_id, &a.input.input, &a.key)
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
        let outcome = (*submit_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(prepared_run) => {
                latched_uncertain.set(false);
                receipt.set(Some(AssetRunPrepareReceipt {
                    prepared: prepared_run,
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
                Some(_) => Some(p.get_asset_policy_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let workspace_prepare = workspace.clone();
    let policy_prepare = policy.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_asset_run_prepare_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_asset_run_prepare_line(held_item)));
            }
            return;
        }
        match build_asset_run_prepare(
            &workspace_prepare,
            &policy_prepare,
            &period_sel.read().clone(),
            &entry_in.read().clone(),
            &month_in.read().clone(),
            &units_in.read().clone(),
            &evidence_in.read().clone(),
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| asset_run_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedAssetRunPrepare { input, key }));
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
        attempt.set(Some(AssetRunPrepareAttempt {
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
    let period_now = period_sel.read().clone();
    let entry_now = entry_in.read().clone();
    let month_now = month_in.read().clone();
    let units_now = units_in.read().clone();
    let evidence_now = evidence_in.read().clone();
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_asset_run_prepare_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare monthly depreciation" }
            p { class: "fin-muted", "An independent approver posts the prepared draft. For a correction to a closed month, retain the service month and select a current open accounting date." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This depreciation draft was prepared below. It appears in the runs for this policy." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{prefix}-period", "Open period" }
                if workspace.periods.is_empty() {
                    p { class: "fin-muted", "No open period is available in this workspace." }
                } else {
                    select {
                        id: "{prefix}-period",
                        class: "fin-select",
                        value: "{period_now}",
                        disabled: busy || locked,
                        onchange: move |event| { period_sel.set(event.value()); reset_prepared.call(()); },
                        for period in workspace.periods.clone() {
                            option { key: "{period.id}", value: "{period.id}", "{period.name} · {period.start_date} to {period.end_date}" }
                        }
                    }
                }
                label { class: "fin-label", r#for: "{prefix}-month", "Asset service month" }
                input {
                    id: "{prefix}-month",
                    class: "fin-input",
                    value: "{month_now}",
                    placeholder: "YYYY-MM",
                    disabled: busy || locked,
                    oninput: move |event| { month_in.set(event.value()); reset_prepared.call(()); }
                }
                label { class: "fin-label", r#for: "{prefix}-entry", "Accounting date" }
                input {
                    id: "{prefix}-entry",
                    class: "fin-input",
                    value: "{entry_now}",
                    placeholder: "YYYY-MM-DD",
                    disabled: busy || locked,
                    oninput: move |event| { entry_in.set(event.value()); reset_prepared.call(()); }
                }
                if uses_units {
                    label { class: "fin-label", r#for: "{prefix}-units", "Usage this month" }
                    input {
                        id: "{prefix}-units",
                        class: "fin-input",
                        value: "{units_now}",
                        placeholder: "0",
                        disabled: busy || locked,
                        oninput: move |event| { units_in.set(event.value()); reset_prepared.call(()); }
                    }
                    label { class: "fin-label", r#for: "{prefix}-evidence", "Reviewed reading evidence, including zero usage" }
                    input {
                        id: "{prefix}-evidence",
                        class: "fin-input",
                        value: "{evidence_now}",
                        disabled: busy || locked,
                        oninput: move |event| { evidence_in.set(event.value()); reset_prepared.call(()); }
                    }
                }
                label { class: "fin-label", r#for: "{prefix}-reason", "Preparation reason" }
                input {
                    id: "{prefix}-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare depreciation draft" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending depreciation run…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared depreciation run" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Asset" } dd { "{current.input.asset_label}" } }
                            div { class: "fin-field", dt { "Service month" } dd { "{current.input.input.depreciation_month.clone().unwrap_or_default()}" } }
                            div { class: "fin-field", dt { "Accounting date" } dd { "{current.input.input.entry_date}" } }
                            div { class: "fin-field", dt { "Policy version" } dd { "{current.input.input.expected_version}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare run" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh policies" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_asset_run_prepare_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this run, so none was prepared. Try again resends exactly this run under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh policies" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Depreciation draft prepared" }
                    p { class: "fin-balance-ok", role: "status", "{asset_run_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "State" } dd { "{current_receipt.prepared.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.prepared.version}" } }
                        div { class: "fin-field", dt { "Month ordinal" } dd { "{current_receipt.prepared.result.ordinal}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the depreciation runs…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The run was confirmed, but the asset policies could not be re-read ({error_line(error)}). Reopen the runs before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_asset_run_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the draft run appears under this policy with these terms." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the runs before doing anything else with it." }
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

fn held_asset_reverse_uncertain(
    held: Option<&PreparedAssetReverse>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_asset_reverse_line(held: &PreparedAssetReverse) -> String {
    format!(
        "Result unknown: this depreciation reversal ({}) may already have applied. Try again resends exactly this reversal under the same reference, so it cannot reverse twice. Terms are locked until this resolves — check the run, or reload, to see whether it landed before changing anything.",
        held.input.run_id
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedAssetReverse {
    input: AssetReverseDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AssetReverseAttempt {
    key: String,
    input: AssetReverseDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AssetReverseReceipt {
    reversed: ReversedAssetPolicyRun,
    input: AssetReverseDraft,
}

#[allow(non_snake_case)]
fn AssetReverseView(
    port: Arc<dyn FinancePort>,
    run: AssetPolicyRun,
    workspace: AssetPolicyWorkspace,
    done: Callback<()>,
) -> Element {
    if asset_reverse_basis(&run, &workspace).is_some() {
        AssetReverseForm(port, workspace, run, done)
    } else if run.status == "posted" {
        match asset_reverse_note(&run, &workspace) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    } else {
        rsx! {}
    }
}

#[allow(non_snake_case)]
fn AssetReverseForm(
    port: Arc<dyn FinancePort>,
    workspace: AssetPolicyWorkspace,
    run: AssetPolicyRun,
    done: Callback<()>,
) -> Element {
    let prefix = format!("fin-asset-reverse-{}", run.id);
    let mut period_sel = use_signal(|| {
        workspace
            .periods
            .first()
            .map(|item| item.id.clone())
            .unwrap_or_default()
    });
    let mut entry_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedAssetReverse>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<AssetReverseAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<AssetReverseReceipt>);
    let submit_port = port.clone();
    let submit_res = use_resource(move || {
        let p = submit_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.reverse_asset_run(&a.input.run_id, &a.input.input, &a.key)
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
        let outcome = (*submit_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(reversed) => {
                latched_uncertain.set(false);
                receipt.set(Some(AssetReverseReceipt {
                    reversed,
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
                Some(_) => Some(p.get_asset_policy_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let workspace_build = workspace.clone();
    let run_build = run.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_asset_reverse_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_asset_reverse_line(held_item)));
            }
            return;
        }
        match build_asset_reverse(
            &run_build,
            &workspace_build,
            &period_sel.read().clone(),
            &entry_in.read().clone(),
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| asset_reverse_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedAssetReverse { input, key }));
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
        attempt.set(Some(AssetReverseAttempt {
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
    let period_now = period_sel.read().clone();
    let entry_now = entry_in.read().clone();
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_asset_reverse_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Reverse this posting" }
            p { class: "fin-muted", "Reversing needs finance.approve by a different person than the preparer. The reversal posts an exact correction in the open period you choose." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This run was reversed below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{prefix}-period", "Open period" }
                if workspace.periods.is_empty() {
                    p { class: "fin-muted", "No open period is available in this workspace." }
                } else {
                    select {
                        id: "{prefix}-period",
                        class: "fin-select",
                        value: "{period_now}",
                        disabled: busy || locked,
                        onchange: move |event| { period_sel.set(event.value()); reset_prepared.call(()); },
                        for period in workspace.periods.clone() {
                            option { key: "{period.id}", value: "{period.id}", "{period.name} · {period.start_date} to {period.end_date}" }
                        }
                    }
                }
                label { class: "fin-label", r#for: "{prefix}-entry", "Accounting date" }
                input {
                    id: "{prefix}-entry",
                    class: "fin-input",
                    value: "{entry_now}",
                    placeholder: "YYYY-MM-DD",
                    disabled: busy || locked,
                    oninput: move |event| { entry_in.set(event.value()); reset_prepared.call(()); }
                }
                label { class: "fin-label", r#for: "{prefix}-reason", "Correction reason" }
                input {
                    id: "{prefix}-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare reversal" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending reversal…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared reversal" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Run" } dd { "{current.input.run_id}" } }
                            div { class: "fin-field", dt { "Accounting date" } dd { "{current.input.input.entry_date}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.input.expected_version}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Reversing…" } else { "Post exact reversal" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh record" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_asset_reverse_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this reversal, so the posting is unchanged. Try again resends exactly this reversal under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh record" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Reversal confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{asset_reverse_notice(&current_receipt.reversed, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "State" } dd { "{current_receipt.reversed.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.reversed.version}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the depreciation runs…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The reversal was confirmed, but the runs could not be re-read ({error_line(error)}). Reopen the run before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_asset_reverse(&current_receipt.reversed, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the run carries this reversal." }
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

fn asset_policy_detail(policy: &AssetPolicy, workspace: &AssetPolicyWorkspace) -> Element {
    let asset = workspace
        .assets
        .iter()
        .find(|item| item.id == policy.asset_id);
    let asset_text = asset.map(asset_label).unwrap_or_else(|| policy.asset_id.clone());
    let source_short = policy
        .source_hash
        .chars()
        .take(12)
        .collect::<String>();
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Asset" } dd { "{asset_text}" } }
            div { class: "fin-field", dt { "Status" } dd { "{policy.status}" } }
            div { class: "fin-field", dt { "Version" } dd { "{policy.version}" } }
            div { class: "fin-field", dt { "Prepared by" } dd { "{policy.prepared_by}" } }
            if let Some(reviewer) = &policy.reviewed_by {
                div { class: "fin-field", dt { "Reviewed by" } dd { "{reviewer}" } }
            }
            div { class: "fin-field", dt { "Reason" } dd { "{policy.reason}" } }
            div { class: "fin-field", dt { "Source" } dd { "{source_short}" } }
            for book in policy.content.books.clone() {
                div { class: "fin-field", dt { "Book" } dd {
                    "{asset_book_name(workspace, &book.chart_id)} · {asset_method_label(&book.method)}"
                    if book.method == "declining_balance" {
                        " · {book.annual_rate_bps.unwrap_or_default() / 100}.{book.annual_rate_bps.unwrap_or_default() % 100:02}% a year"
                    }
                    if book.method == "units_of_production" {
                        " · {book.total_units.unwrap_or_default()} lifetime units"
                    }
                } }
            }
            for (key, value) in policy.content.dimensions.clone() {
                div { class: "fin-field", dt { "Dimension {key}" } dd { "{value}" } }
            }
            if let Some(basis) = &policy.basis {
                div { class: "fin-field", dt { "Retained basis" } dd { "{basis.ordinal} completed asset months · through {basis.through_date}" } }
                for book in basis.books.clone() {
                    div { class: "fin-field", dt { "Basis {asset_book_name(workspace, &book.chart_id)}" } dd { "accumulated depreciation {book.accumulated} · retained usage {book.units}" } }
                }
            }
        }
    }
}

fn asset_run_detail(run: &AssetPolicyRun, workspace: &AssetPolicyWorkspace) -> Element {
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Entry date" } dd { "{run.entry_date}" } }
            div { class: "fin-field", dt { "Month ordinal" } dd { "{run.ordinal}" } }
            div { class: "fin-field", dt { "Status" } dd { "{run.status}" } }
            div { class: "fin-field", dt { "Version" } dd { "{run.version}" } }
            div { class: "fin-field", dt { "Prepared by" } dd { "{run.prepared_by}" } }
            if let Some(reviewer) = &run.reviewed_by {
                div { class: "fin-field", dt { "Reviewed by" } dd { "{reviewer}" } }
            }
            div { class: "fin-field", dt { "Reason" } dd { "{run.reason}" } }
            for book in run.result.books.clone() {
                div { class: "fin-field", dt { "Book {asset_book_name(workspace, &book.chart_id)}" } dd { "depreciation {book.amount} · accumulated {book.accumulated} · units {book.units}" } }
            }
            for journal in run.journal_ids.clone() {
                div { class: "fin-field", dt { "Posting journal" } dd { "{journal}" } }
            }
            for reversal in run.reversal_ids.clone() {
                div { class: "fin-field", dt { "Retained reversal" } dd { "{reversal}" } }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetPolicies(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            AssetPoliciesBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn AssetPoliciesBodyView(port: AppPort, holding_slug: String) -> Element {
    AssetPoliciesBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn AssetPoliciesBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace_res = use_resource(move || {
        let p = first.clone();
        async move { p.get_asset_policy_workspace().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = workspace_res.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(page) => (
            page.policies
                .iter()
                .map(|policy| asset_policy_row(policy, page))
                .collect::<Vec<Row>>(),
            Some(page.clone()),
            None,
        ),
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
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Asset policies", &holding_slug)}
            section { class: "fin-card", aria_label: "Depreciation by book",
                h2 { class: "fin-h2", "Depreciation by book" }
                p { class: "fin-muted", "Prepare one policy per enabled book. An independent reviewer posts monthly depreciation and retains any correction." }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &error {
                    {fail_block(err, retry)}
                }
                if let Some(page) = &data {
                    p { class: "fin-muted", "{asset_summary(page)}" }
                    if let Some(note) = asset_policy_denied_note(&page.access)
                        .or_else(|| asset_write_note(&page.access))
                    {
                        p { class: "fin-muted", "{note}" }
                    }
                }
                if !waiting && error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No depreciation policies yet" }
                        p { class: "fin-muted", "Prepare a policy for an asset in service below, then have an independent approver activate it." }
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
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Depreciation policy",
                    match &data {
                        Some(page) => {
                            let found = page.policies.iter().find(|item| &item.id == id);
                            rsx! {
                                match found {
                                    Some(policy) => {
                                        let policy_runs: Vec<AssetPolicyRun> = page
                                            .runs
                                            .iter()
                                            .filter(|run| run.policy_id == policy.id)
                                            .cloned()
                                            .collect();
                                        rsx! {
                                            h2 { class: "fin-h2", "{asset_policy_row(policy, page).title} · {policy.status}" }
                                            div { {asset_policy_detail(policy, page)} }
                                            {AssetPolicyDecideView(port.clone(), policy.clone(), page.clone(), done)}
                                            if policy.status == "active" {
                                                {AssetRunPrepareView(port.clone(), page.clone(), policy.clone(), done)}
                                                {AssetPrepareView(port.clone(), page.clone(), Some(policy.clone()), format!("fin-asset-revise-{}", policy.id), done)}
                                            }
                                            h2 { class: "fin-h2", "Retained depreciation and correction evidence" }
                                            if policy_runs.is_empty() {
                                                p { class: "fin-muted", "No depreciation runs yet for this policy." }
                                            }
                                            for run in policy_runs {
                                                div { key: "{run.id}", class: "fin-void",
                                                    p { class: "fin-void-title", "Depreciation run {run.entry_date} · month {run.ordinal} · {run.status}" }
                                                    div { {asset_run_detail(&run, page)} }
                                                    {AssetRunDecideView(port.clone(), run.clone(), page.clone(), done)}
                                                    {AssetReverseView(port.clone(), run.clone(), page.clone(), done)}
                                                }
                                            }
                                        }
                                    },
                                    None => not_found("Depreciation policy not found"),
                                }
                            }
                        }
                        None => rsx! {
                            if error.is_none() && !waiting {
                                {not_found("Depreciation policy not found")}
                            }
                        },
                    }
                }
            }
            if let Some(page) = &data {
                section { class: "fin-card", aria_label: "New depreciation policy",
                    h2 { class: "fin-h2", "New depreciation policy" }
                    {AssetPrepareView(port.clone(), page.clone(), None, "fin-asset-new".to_owned(), done)}
                }
            }
        }
    }
}

pub fn asset_policy_denied_note(access: &Access) -> Option<String> {
    if access.read {
        None
    } else {
        Some("Your role cannot view this asset policy.".to_owned())
    }
}

pub fn asset_policy_is(detail: &AssetPolicyDetail, id: &str) -> bool {
    let id = id.trim();
    !id.is_empty() && detail.policy.id == id
}

pub fn asset_policy_duplicate_note() -> &'static str {
    "Asset policy data is inconsistent and could not be shown."
}

#[allow(non_snake_case)]
pub fn AssetPolicyRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            AssetPolicyRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn AssetPolicyRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    AssetPolicyRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn AssetPolicyRecordBody(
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
                Ok(AssetPolicyDetailOutcome::Missing)
            } else {
                p.get_asset_policy_detail(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Asset policy", &holding_slug)}
            section { class: "fin-card", aria_label: "Asset policy record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(outcome) => match outcome {
                        AssetPolicyDetailOutcome::Found(detail) if asset_policy_is(detail, &want) => match asset_policy_denied_note(&detail.access) {
                            Some(note) => rsx! { p { class: "fin-error", role: "alert", "{note}" } },
                            None => {
                                let workspace = AssetPolicyWorkspace {
                                    policies: vec![detail.policy.clone()],
                                    runs: detail.runs.clone(),
                                    assets: Vec::new(),
                                    books: Vec::new(),
                                    periods: Vec::new(),
                                    access: detail.access.clone(),
                                    current_user_id: detail.current_user_id.clone(),
                                };
                                rsx! {
                                    div { key: "{detail.policy.id}",
                                        h2 { class: "fin-h2", "{asset_policy_row(&detail.policy, &workspace).title} · {detail.policy.status}" }
                                        div { {asset_policy_detail(&detail.policy, &workspace)} }
                                        h2 { class: "fin-h2", "Retained depreciation and correction evidence" }
                                        if detail.runs.is_empty() {
                                            p { class: "fin-muted", "No depreciation runs yet for this policy." }
                                        }
                                        for run in detail.runs.clone() {
                                            div { key: "{run.id}", class: "fin-void",
                                                p { class: "fin-void-title", "Depreciation run {run.entry_date} · month {run.ordinal} · {run.status}" }
                                                div { {asset_run_detail(&run, &workspace)} }
                                            }
                                        }
                                    }
                                }
                            },
                        },
                        AssetPolicyDetailOutcome::Denied => rsx! {
                            p { class: "fin-error", role: "alert", "Your role cannot view this asset policy." }
                        },
                        AssetPolicyDetailOutcome::Duplicate => rsx! {
                            p { class: "fin-error", role: "alert", "{asset_policy_duplicate_note()}" }
                        },
                        _ => not_found("Asset policy not found"),
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetPolicyRecordSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Asset policy", &holding_slug)}
                section { class: "fin-card", aria_label: "Asset policy record",
                    {not_found("Asset policy not found")}
                }
            }
        }
    } else {
        AssetPolicyRecord(port, holding_slug, id)
    }
}

pub fn asset_policy_run_denied_note(access: &Access) -> Option<String> {
    if access.read {
        None
    } else {
        Some("Your role cannot view this asset policy run.".to_owned())
    }
}

pub fn asset_policy_run_is(detail: &AssetPolicyRunDetail, id: &str) -> bool {
    let id = id.trim();
    !id.is_empty() && detail.run.id == id
}

pub fn asset_policy_run_duplicate_note() -> &'static str {
    "Asset policy run data is inconsistent and could not be shown."
}

#[allow(non_snake_case)]
pub fn AssetPolicyRunRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            AssetPolicyRunRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn AssetPolicyRunRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    AssetPolicyRunRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn AssetPolicyRunRecordBody(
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
                Ok(AssetPolicyRunDetailOutcome::Missing)
            } else {
                p.get_asset_policy_run_detail(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Asset policy run", &holding_slug)}
            section { class: "fin-card", aria_label: "Asset policy run record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(outcome) => match outcome {
                        AssetPolicyRunDetailOutcome::Found(detail) if asset_policy_run_is(detail, &want) => match asset_policy_run_denied_note(&detail.access) {
                            Some(note) => rsx! { p { class: "fin-error", role: "alert", "{note}" } },
                            None => {
                                let workspace = AssetPolicyWorkspace {
                                    policies: vec![detail.policy.clone()],
                                    runs: vec![detail.run.clone()],
                                    assets: Vec::new(),
                                    books: Vec::new(),
                                    periods: Vec::new(),
                                    access: detail.access.clone(),
                                    current_user_id: detail.current_user_id.clone(),
                                };
                                rsx! {
                                    div { key: "{detail.run.id}",
                                        h2 { class: "fin-h2", "Depreciation run {detail.run.entry_date} · month {detail.run.ordinal} · {detail.run.status}" }
                                        p { class: "fin-muted", "Depreciation policy {detail.policy.id} · {detail.policy.status}" }
                                        div { {asset_run_detail(&detail.run, &workspace)} }
                                    }
                                }
                            },
                        },
                        AssetPolicyRunDetailOutcome::Denied => rsx! {
                            p { class: "fin-error", role: "alert", "Your role cannot view this asset policy run." }
                        },
                        AssetPolicyRunDetailOutcome::Duplicate => rsx! {
                            p { class: "fin-error", role: "alert", "{asset_policy_run_duplicate_note()}" }
                        },
                        _ => not_found("Asset policy run not found"),
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetPolicyRunRecordSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Asset policy run", &holding_slug)}
                section { class: "fin-card", aria_label: "Asset policy run record",
                    {not_found("Asset policy run not found")}
                }
            }
        }
    } else {
        AssetPolicyRunRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn AssetPolicyRunRecordPane(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    AssetPolicyRunRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn AssetPolicyRunRecordPaneSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Asset policy run", &holding_slug)}
                section { class: "fin-card", aria_label: "Asset policy run record",
                    {not_found("Asset policy run not found")}
                }
            }
        }
    } else {
        AssetPolicyRunRecordPane(port, holding_slug, id)
    }
}
