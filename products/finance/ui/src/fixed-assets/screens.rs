use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, AccountRef, ChartRef, DecidedFixedAsset, DecidedFixedDisposal,
    DepreciatedFixedAsset, FinanceError, FinancePort, FixedAsset, FixedAssetActivateInput,
    FixedAssetCreateInput, FixedAssetDepreciateInput, FixedAssetDetail, FixedAssetDisposal,
    FixedAssetDisposalInput, FixedAssetEditInput, FixedAssetPage, PeriodRef,
    PreparedFixedDisposal, WrittenFixedAsset, fixed_asset_activate_key,
    fixed_asset_cancel_key, fixed_asset_create_key, fixed_asset_depreciate_key,
    fixed_asset_edit_key, fixed_disposal_decision_key, fixed_disposal_prepare_key,
    minor_text, payment_create_amount_minor, valid_date, validate_fixed_asset_activate,
    validate_fixed_asset_create,
    validate_fixed_asset_decision, validate_fixed_asset_depreciate,
    validate_fixed_asset_disposal, validate_fixed_asset_edit,
};

use super::{
    AppPort, CSS, Row, View, ctx_scope, error_line, fail_block, head, join_bits, money,
    not_found, record_section, view,
};

pub fn fixed_row(asset: &FixedAsset) -> Row {
    Row {
        id: asset.id.clone(),
        title: format!("{} · {}", asset.asset_number, asset.name),
        sub: join_bits(&[&asset.status, &asset.in_service_date]),
        amount: money(asset.cost_minor, &asset.currency),
    }
}

pub fn fixed_rows(page: &FixedAssetPage) -> Vec<Row> {
    page.items.iter().map(fixed_row).collect()
}

pub fn fixed_summary(page: &FixedAssetPage) -> String {
    join_bits(&[
        &format!("{} fixed assets", page.items.len()),
        &format!(
            "{} drafts",
            page.items.iter().filter(|item| item.status == "draft").count()
        ),
        &format!(
            "{} in service",
            page.items
                .iter()
                .filter(|item| item.status == "in_service")
                .count()
        ),
    ])
}

pub fn fixed_display_status(detail: &FixedAssetDetail) -> String {
    let asset = &detail.asset;
    if asset.status == "retired"
        && asset.activation_journal_id.is_none()
        && detail
            .events
            .iter()
            .any(|event| event.event_type == "cancelled")
    {
        "cancelled".to_owned()
    } else {
        asset.status.clone()
    }
}

pub fn fixed_book_value_minor(asset: &FixedAsset) -> i64 {
    asset.cost_minor - asset.accumulated_depreciation_minor
}

pub fn fixed_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view fixed assets but cannot prepare or change them. Preparing needs the finance.write permission."
                .to_owned(),
        )
    }
}

fn fixed_version_ok(version: i64) -> bool {
    (1..=9_007_199_254_740_990).contains(&version)
}

pub(super) fn fixed_same_user(current: Option<&str>, who: &str) -> bool {
    current.is_some_and(|viewer| viewer == who)
}

pub fn fixed_edit_basis(asset: &FixedAsset) -> Option<i64> {
    if asset.status != "draft" || !fixed_version_ok(asset.version) {
        return None;
    }
    Some(asset.version)
}

pub fn can_edit_fixed(asset: &FixedAsset, access: &Access) -> bool {
    fixed_edit_basis(asset).is_some() && access.can_write()
}

pub fn fixed_edit_note(asset: &FixedAsset, access: &Access) -> Option<String> {
    if can_edit_fixed(asset, access) {
        None
    } else if asset.status == "draft" && !access.can_write() {
        Some(
            "Your role can view this asset but cannot edit it. Editing needs the finance.write permission."
                .to_owned(),
        )
    } else if asset.status == "draft" {
        Some("Only a draft asset with a recorded version can be edited here.".to_owned())
    } else {
        Some("Only a draft asset can be edited. Recognized assets keep their retained terms.".to_owned())
    }
}

pub fn fixed_cancel_basis(asset: &FixedAsset) -> Option<i64> {
    if asset.status != "draft" || asset.activation_journal_id.is_some() {
        return None;
    }
    if !fixed_version_ok(asset.version) {
        return None;
    }
    Some(asset.version)
}

pub fn can_cancel_fixed(asset: &FixedAsset, access: &Access) -> bool {
    fixed_cancel_basis(asset).is_some() && access.can_write()
}

pub fn fixed_cancel_note(asset: &FixedAsset, access: &Access) -> Option<String> {
    if can_cancel_fixed(asset, access) {
        None
    } else if asset.status == "draft" && !access.can_write() {
        Some(
            "Your role can view this asset but cannot cancel it. Cancelling needs the finance.write permission."
                .to_owned(),
        )
    } else if asset.status == "draft" {
        Some("Only an unrecognized draft asset with a recorded version can be cancelled here.".to_owned())
    } else {
        Some("Only an unrecognized draft asset can be cancelled here.".to_owned())
    }
}

fn fixed_accounts_configured(asset: &FixedAsset) -> bool {
    asset.depreciation_account_id.is_some() && asset.depreciation_expense_account_id.is_some()
}

pub fn fixed_activate_basis(asset: &FixedAsset) -> Option<i64> {
    if asset.status != "draft"
        || asset.activation_journal_id.is_some()
        || !fixed_accounts_configured(asset)
    {
        return None;
    }
    if !fixed_version_ok(asset.version) {
        return None;
    }
    Some(asset.version)
}

pub fn can_activate_fixed(
    asset: &FixedAsset,
    access: &Access,
    viewer_id: Option<&str>,
) -> bool {
    if fixed_activate_basis(asset).is_none() || !access.can_approve() {
        return false;
    }
    asset
        .created_by
        .as_ref()
        .is_none_or(|creator| !fixed_same_user(viewer_id, creator))
}

pub fn fixed_activate_note(
    asset: &FixedAsset,
    access: &Access,
    viewer_id: Option<&str>,
) -> Option<String> {
    if can_activate_fixed(asset, access, viewer_id) {
        None
    } else if asset.status == "draft"
        && asset
            .created_by
            .as_ref()
            .is_some_and(|creator| fixed_same_user(viewer_id, creator))
    {
        Some(
            "You prepared this asset, so another finance reviewer must recognize it. Independent recognition needs the finance.approve permission."
                .to_owned(),
        )
    } else if asset.status == "draft" && !fixed_accounts_configured(asset) {
        Some(
            "Configure both the accumulated depreciation and depreciation expense accounts before recognition."
                .to_owned(),
        )
    } else if asset.status == "draft" && !access.can_approve() {
        Some(
            "Your role can view this asset but cannot recognize it. Recognition needs the finance.approve permission."
                .to_owned(),
        )
    } else if asset.status == "draft" {
        Some("Only an unrecognized draft asset with a recorded version can be recognized here.".to_owned())
    } else {
        Some("Only a draft asset can be recognized here.".to_owned())
    }
}

pub fn fixed_has_draft_disposal(detail: &FixedAssetDetail) -> bool {
    detail
        .disposals
        .iter()
        .any(|disposal| disposal.status == "draft")
}

pub fn fixed_depreciate_basis(detail: &FixedAssetDetail) -> Option<i64> {
    let asset = &detail.asset;
    if asset.status != "in_service"
        || asset.activation_journal_id.is_none()
        || !fixed_accounts_configured(asset)
        || fixed_has_draft_disposal(detail)
        || detail.depreciations.len() as i64 >= asset.useful_life_months
    {
        return None;
    }
    if !fixed_version_ok(asset.version) {
        return None;
    }
    Some(asset.version)
}

pub fn can_depreciate_fixed(detail: &FixedAssetDetail, access: &Access) -> bool {
    fixed_depreciate_basis(detail).is_some() && access.can_write()
}

pub fn fixed_depreciate_note(
    detail: &FixedAssetDetail,
    access: &Access,
) -> Option<String> {
    let asset = &detail.asset;
    if can_depreciate_fixed(detail, access) {
        None
    } else if asset.status == "in_service" && !access.can_write() {
        Some(
            "Your role can view this asset but cannot post depreciation. Posting needs the finance.write permission."
                .to_owned(),
        )
    } else if asset.status == "in_service" && fixed_has_draft_disposal(detail) {
        Some("Decide the prepared disposal before posting more depreciation.".to_owned())
    } else if asset.status == "in_service"
        && detail.depreciations.len() as i64 >= asset.useful_life_months
    {
        Some("The scheduled depreciation for this asset is complete.".to_owned())
    } else if asset.status == "in_service" && !fixed_accounts_configured(asset) {
        Some(
            "Configure both the accumulated depreciation and depreciation expense accounts before posting depreciation."
                .to_owned(),
        )
    } else if asset.status == "in_service" {
        Some("Only a recognized in-service asset with a recorded version can post depreciation here.".to_owned())
    } else {
        Some("Only a recognized in-service asset can post depreciation here. Recognize the acquisition first.".to_owned())
    }
}

pub fn fixed_month_ordinal(date: &str) -> Option<i64> {
    if !valid_date(date) {
        return None;
    }
    let year: i64 = date[..4].parse().ok()?;
    let month: i64 = date[5..7].parse().ok()?;
    Some(year * 12 + month - 1)
}

pub fn fixed_next_month(detail: &FixedAssetDetail) -> Option<String> {
    let ordinal = fixed_month_ordinal(&detail.asset.in_service_date)?
        + detail.depreciations.len() as i64;
    let year = ordinal.div_euclid(12);
    let month = ordinal.rem_euclid(12) + 1;
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    Some(format!("{year:04}-{month:02}-{last:02}"))
}

pub fn fixed_disposal_basis(detail: &FixedAssetDetail) -> Option<i64> {
    let asset = &detail.asset;
    if asset.status != "in_service"
        || asset.activation_journal_id.is_none()
        || fixed_has_draft_disposal(detail)
    {
        return None;
    }
    if !fixed_version_ok(asset.version) {
        return None;
    }
    Some(asset.version)
}

pub fn can_prepare_fixed_disposal(
    detail: &FixedAssetDetail,
    access: &Access,
) -> bool {
    fixed_disposal_basis(detail).is_some() && access.can_write()
}

pub fn fixed_disposal_note(detail: &FixedAssetDetail, access: &Access) -> Option<String> {
    let asset = &detail.asset;
    if can_prepare_fixed_disposal(detail, access) {
        None
    } else if asset.status == "in_service" && !access.can_write() {
        Some(
            "Your role can view this asset but cannot prepare a disposal. Preparing needs the finance.write permission."
                .to_owned(),
        )
    } else if asset.status == "in_service" && fixed_has_draft_disposal(detail) {
        Some("A disposal is already prepared for this asset. Decide it before preparing another.".to_owned())
    } else if asset.status == "in_service" {
        Some("Only a recognized in-service asset with a recorded version can prepare a disposal here.".to_owned())
    } else {
        Some("Only a recognized in-service asset can prepare a disposal here.".to_owned())
    }
}

pub fn fixed_disposal_decide_basis(
    disposal: &FixedAssetDisposal,
) -> Option<i64> {
    if disposal.status != "draft" || !fixed_version_ok(disposal.version) {
        return None;
    }
    Some(disposal.version)
}

pub fn can_decide_fixed_disposal(
    disposal: &FixedAssetDisposal,
    access: &Access,
    viewer_id: Option<&str>,
    post: bool,
) -> bool {
    if fixed_disposal_decide_basis(disposal).is_none() {
        return false;
    }
    if post {
        access.can_approve() && !fixed_same_user(viewer_id, &disposal.created_by)
    } else {
        access.can_write()
    }
}

pub fn fixed_disposal_decide_note(
    disposal: &FixedAssetDisposal,
    access: &Access,
    viewer_id: Option<&str>,
    post: bool,
) -> Option<String> {
    if can_decide_fixed_disposal(disposal, access, viewer_id, post) {
        None
    } else if disposal.status != "draft" {
        Some("This disposal is already decided and closed.".to_owned())
    } else if post && fixed_same_user(viewer_id, &disposal.created_by) {
        Some(
            "You prepared this disposal, so another finance reviewer must post it. Posting needs the finance.approve permission."
                .to_owned(),
        )
    } else if post && !access.can_approve() {
        Some(
            "Your role can view this disposal but cannot post it. Posting needs the finance.approve permission."
                .to_owned(),
        )
    } else if !post && !access.can_write() {
        Some(
            "Your role can view this disposal but cannot cancel it. Cancelling needs the finance.write permission."
                .to_owned(),
        )
    } else {
        Some("Only a draft disposal with a recorded version can be decided here.".to_owned())
    }
}

fn fixed_optional_account(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn fixed_life_months(text: &str) -> Result<i64, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Enter the useful life in whole months.".to_owned());
    }
    trimmed
        .parse::<i64>()
        .map_err(|_| "Enter the useful life in whole months.".to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedCreateDraft {
    pub input: FixedAssetCreateInput,
}

pub fn build_fixed_create(
    access: &Access,
    asset_number: &str,
    name: &str,
    account_id: &str,
    depreciation_account_id: &str,
    depreciation_expense_account_id: &str,
    currency: &str,
    cost: &str,
    residual: &str,
    useful_life_months: &str,
    in_service_date: &str,
) -> Result<FixedCreateDraft, String> {
    if let Some(note) = fixed_write_note(access) {
        return Err(note);
    }
    let input = FixedAssetCreateInput {
        asset_number: asset_number.trim().to_owned(),
        name: name.trim().to_owned(),
        account_id: account_id.trim().to_owned(),
        depreciation_account_id: fixed_optional_account(depreciation_account_id),
        depreciation_expense_account_id: fixed_optional_account(depreciation_expense_account_id),
        currency: currency.trim().to_owned(),
        cost: cost.trim().to_owned(),
        residual: residual.trim().to_owned(),
        useful_life_months: fixed_life_months(useful_life_months)?,
        in_service_date: in_service_date.trim().to_owned(),
    };
    validate_fixed_asset_create(&input)?;
    Ok(FixedCreateDraft { input })
}

pub fn fixed_create_notice(written: &WrittenFixedAsset, draft: &FixedCreateDraft) -> String {
    format!(
        "Fixed asset {} ({}) prepared — server confirms status {} (version {}), cost {} {}.",
        draft.input.asset_number,
        draft.input.name,
        written.status,
        written.version,
        written.cost,
        draft.input.currency.trim().to_uppercase()
    )
}

pub fn confirm_fixed_create(
    written: &WrittenFixedAsset,
    draft: &FixedCreateDraft,
    found: &FixedAssetPage,
) -> Result<(), String> {
    let Some(item) = found.items.iter().find(|item| item.id == written.id) else {
        return Err("Confirmation mismatch: the fixed asset was not found on re-read.".into());
    };
    if item.status != written.status || item.version != written.version {
        return Err("Confirmation mismatch: the fixed asset status or version differs.".into());
    }
    if item.asset_number != draft.input.asset_number.trim()
        || item.name != draft.input.name.trim()
    {
        return Err("Confirmation mismatch: the fixed asset number or name differs.".into());
    }
    let cost = payment_create_amount_minor(&draft.input.cost).unwrap_or(-1);
    if item.cost_minor != cost {
        return Err("Confirmation mismatch: the fixed asset cost differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedEditDraft {
    pub input: FixedAssetEditInput,
}

pub fn build_fixed_edit(
    asset: &FixedAsset,
    access: &Access,
    asset_number: &str,
    name: &str,
    account_id: &str,
    depreciation_account_id: &str,
    depreciation_expense_account_id: &str,
    currency: &str,
    cost: &str,
    residual: &str,
    useful_life_months: &str,
    in_service_date: &str,
    reason: &str,
) -> Result<FixedEditDraft, String> {
    if !can_edit_fixed(asset, access) {
        return Err(fixed_edit_note(asset, access)
            .unwrap_or_else(|| "Refresh the asset, then edit it again.".to_owned()));
    }
    let version = fixed_edit_basis(asset)
        .ok_or_else(|| "Refresh the asset, then edit it again.".to_owned())?;
    let input = FixedAssetEditInput {
        create: FixedAssetCreateInput {
            asset_number: asset_number.trim().to_owned(),
            name: name.trim().to_owned(),
            account_id: account_id.trim().to_owned(),
            depreciation_account_id: fixed_optional_account(depreciation_account_id),
            depreciation_expense_account_id: fixed_optional_account(
                depreciation_expense_account_id,
            ),
            currency: currency.trim().to_owned(),
            cost: cost.trim().to_owned(),
            residual: residual.trim().to_owned(),
            useful_life_months: fixed_life_months(useful_life_months)?,
            in_service_date: in_service_date.trim().to_owned(),
        },
        expected_version: version,
        reason: reason.trim().to_owned(),
    };
    validate_fixed_asset_edit(&input)?;
    Ok(FixedEditDraft { input })
}

pub fn fixed_edit_notice(written: &WrittenFixedAsset, _draft: &FixedEditDraft) -> String {
    format!(
        "Draft revision saved — server confirms status {} (version {}), cost {}.",
        written.status, written.version, written.cost
    )
}

pub fn confirm_fixed_edit(
    written: &WrittenFixedAsset,
    draft: &FixedEditDraft,
    found: &FixedAssetDetail,
) -> Result<(), String> {
    let asset = &found.asset;
    if asset.id != written.id {
        return Err("Confirmation mismatch: the re-read asset is a different asset.".into());
    }
    if asset.status != written.status || asset.version != written.version {
        return Err("Confirmation mismatch: the asset status or version differs.".into());
    }
    if asset.asset_number != draft.input.create.asset_number.trim()
        || asset.name != draft.input.create.name.trim()
    {
        return Err("Confirmation mismatch: the asset number or name differs.".into());
    }
    let cost = payment_create_amount_minor(&draft.input.create.cost).unwrap_or(-1);
    if asset.cost_minor != cost {
        return Err("Confirmation mismatch: the asset cost differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedCancelDraft {
    pub asset_id: String,
    pub expected_version: i64,
    pub reason: String,
    pub asset_number: String,
}

pub fn build_fixed_cancel(
    asset: &FixedAsset,
    access: &Access,
    reason: &str,
) -> Result<FixedCancelDraft, String> {
    if !can_cancel_fixed(asset, access) {
        return Err(fixed_cancel_note(asset, access)
            .unwrap_or_else(|| "Refresh the asset, then cancel it again.".to_owned()));
    }
    let version = fixed_cancel_basis(asset)
        .ok_or_else(|| "Refresh the asset, then cancel it again.".to_owned())?;
    validate_fixed_asset_decision(version, reason)?;
    Ok(FixedCancelDraft {
        asset_id: asset.id.clone(),
        expected_version: version,
        reason: reason.trim().to_owned(),
        asset_number: asset.asset_number.clone(),
    })
}

pub fn fixed_cancel_notice(
    decided: &DecidedFixedAsset,
    draft: &FixedCancelDraft,
) -> String {
    format!(
        "Draft asset {} cancelled — server confirms status {} (version {}).",
        draft.asset_number, decided.status, decided.version
    )
}

pub fn confirm_fixed_cancel(
    decided: &DecidedFixedAsset,
    draft: &FixedCancelDraft,
    found: &FixedAssetDetail,
) -> Result<(), String> {
    let asset = &found.asset;
    if asset.id != draft.asset_id {
        return Err("Confirmation mismatch: the re-read asset is a different asset.".into());
    }
    if asset.status != decided.status || asset.version != decided.version {
        return Err("Confirmation mismatch: the asset status or version differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedActivateDraft {
    pub input: FixedAssetActivateInput,
    pub asset_number: String,
}

pub fn build_fixed_activate(
    asset: &FixedAsset,
    access: &Access,
    viewer_id: Option<&str>,
    period_id: &str,
    entry_date: &str,
    offset_account_id: &str,
    evidence_ref: &str,
) -> Result<FixedActivateDraft, String> {
    if !can_activate_fixed(asset, access, viewer_id) {
        return Err(fixed_activate_note(asset, access, viewer_id)
            .unwrap_or_else(|| "Refresh the asset, then recognize it again.".to_owned()));
    }
    let version = fixed_activate_basis(asset)
        .ok_or_else(|| "Refresh the asset, then recognize it again.".to_owned())?;
    let input = FixedAssetActivateInput {
        expected_version: version,
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
        offset_account_id: offset_account_id.trim().to_owned(),
        evidence_ref: evidence_ref.trim().to_owned(),
    };
    validate_fixed_asset_activate(&input)?;
    if input.entry_date.as_str() > asset.in_service_date.as_str() {
        return Err("Recognize acquisition on or before its in-service date.".to_owned());
    }
    let offset_known = asset.account_id == input.offset_account_id
        || asset.depreciation_account_id.as_deref() == Some(input.offset_account_id.as_str())
        || asset.depreciation_expense_account_id.as_deref()
            == Some(input.offset_account_id.as_str());
    if offset_known {
        return Err("Use a separate acquisition offset account.".to_owned());
    }
    Ok(FixedActivateDraft {
        input,
        asset_number: asset.asset_number.clone(),
    })
}

pub fn fixed_activate_notice(
    decided: &DecidedFixedAsset,
    draft: &FixedActivateDraft,
) -> String {
    format!(
        "Asset {} recognized — server confirms status {} (version {}), acquisition journal {}.",
        draft.asset_number,
        decided.status,
        decided.version,
        decided.journal_id.as_deref().unwrap_or_default()
    )
}

pub fn confirm_fixed_activate(
    decided: &DecidedFixedAsset,
    _draft: &FixedActivateDraft,
    found: &FixedAssetDetail,
) -> Result<(), String> {
    let asset = &found.asset;
    if asset.status != decided.status || asset.version != decided.version {
        return Err("Confirmation mismatch: the asset status or version differs.".into());
    }
    if asset.activation_journal_id != decided.journal_id {
        return Err("Confirmation mismatch: the acquisition journal differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedDepreciateDraft {
    pub input: FixedAssetDepreciateInput,
    pub asset_number: String,
    pub expected_count: usize,
}

pub fn build_fixed_depreciate(
    detail: &FixedAssetDetail,
    access: &Access,
    period_id: &str,
    entry_date: &str,
) -> Result<FixedDepreciateDraft, String> {
    if !can_depreciate_fixed(detail, access) {
        return Err(fixed_depreciate_note(detail, access)
            .unwrap_or_else(|| "Refresh the asset, then post depreciation again.".to_owned()));
    }
    let version = fixed_depreciate_basis(detail)
        .ok_or_else(|| "Refresh the asset, then post depreciation again.".to_owned())?;
    let input = FixedAssetDepreciateInput {
        expected_version: version,
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
    };
    validate_fixed_asset_depreciate(&input)?;
    let asset = &detail.asset;
    let entry_ordinal = fixed_month_ordinal(&input.entry_date)
        .ok_or_else(|| "Choose a valid entry date.".to_owned())?;
    let service_ordinal = fixed_month_ordinal(&asset.in_service_date)
        .ok_or_else(|| "Refresh the asset, then post depreciation again.".to_owned())?;
    if entry_ordinal != service_ordinal + detail.depreciations.len() as i64
        || input.entry_date.as_str() < asset.in_service_date.as_str()
    {
        return Err(
            "Post each in-service calendar month once, in sequence. The next entry month follows the retained depreciation history."
                .to_owned(),
        );
    }
    Ok(FixedDepreciateDraft {
        input,
        asset_number: asset.asset_number.clone(),
        expected_count: detail.depreciations.len() + 1,
    })
}

pub fn fixed_depreciate_notice(
    posted: &DepreciatedFixedAsset,
    draft: &FixedDepreciateDraft,
) -> String {
    format!(
        "Depreciation posted for asset {} — server confirms status {} (version {}), amount {}, journal {}.",
        draft.asset_number, posted.status, posted.version, posted.amount, posted.journal_id
    )
}

pub fn confirm_fixed_depreciate(
    posted: &DepreciatedFixedAsset,
    draft: &FixedDepreciateDraft,
    found: &FixedAssetDetail,
) -> Result<(), String> {
    if found.asset.version != posted.version {
        return Err("Confirmation mismatch: the asset version differs.".into());
    }
    if found.depreciations.len() != draft.expected_count {
        return Err("Confirmation mismatch: the depreciation history differs.".into());
    }
    match found.depreciations.last() {
        Some(last) if last.journal_id == posted.journal_id && last.amount_minor > 0 => Ok(()),
        _ => Err("Confirmation mismatch: the latest depreciation journal differs.".into()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedDisposalPrepareDraft {
    pub input: FixedAssetDisposalInput,
    pub asset_number: String,
}

pub fn build_fixed_disposal_prepare(
    detail: &FixedAssetDetail,
    access: &Access,
    period_id: &str,
    entry_date: &str,
    proceeds: &str,
    proceeds_account_id: &str,
    gain_account_id: &str,
    loss_account_id: &str,
    evidence_ref: &str,
) -> Result<FixedDisposalPrepareDraft, String> {
    if !can_prepare_fixed_disposal(detail, access) {
        return Err(fixed_disposal_note(detail, access)
            .unwrap_or_else(|| "Refresh the asset, then prepare the disposal again.".to_owned()));
    }
    let version = fixed_disposal_basis(detail)
        .ok_or_else(|| "Refresh the asset, then prepare the disposal again.".to_owned())?;
    let input = FixedAssetDisposalInput {
        expected_version: version,
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
        proceeds: proceeds.trim().to_owned(),
        proceeds_account_id: fixed_optional_account(proceeds_account_id),
        gain_account_id: gain_account_id.trim().to_owned(),
        loss_account_id: loss_account_id.trim().to_owned(),
        evidence_ref: evidence_ref.trim().to_owned(),
    };
    validate_fixed_asset_disposal(&input)?;
    if input.entry_date.as_str() < detail.asset.in_service_date.as_str() {
        return Err("Disposal cannot precede the in-service date.".to_owned());
    }
    if let Some(last) = detail.depreciations.last() {
        if &input.entry_date[..7] < last.depreciation_month.as_str() {
            return Err("Disposal cannot precede posted depreciation.".to_owned());
        }
    }
    Ok(FixedDisposalPrepareDraft {
        input,
        asset_number: detail.asset.asset_number.clone(),
    })
}

pub fn fixed_disposal_prepare_notice(
    prepared: &PreparedFixedDisposal,
    draft: &FixedDisposalPrepareDraft,
) -> String {
    format!(
        "Disposal prepared for asset {} — server confirms status {} (version {}), disposal {}.",
        draft.asset_number, prepared.status, prepared.version, prepared.id
    )
}

pub fn confirm_fixed_disposal_prepare(
    prepared: &PreparedFixedDisposal,
    draft: &FixedDisposalPrepareDraft,
    found: &FixedAssetDetail,
) -> Result<(), String> {
    let Some(item) = found
        .disposals
        .iter()
        .find(|disposal| disposal.id == prepared.id)
    else {
        return Err("Confirmation mismatch: the disposal was not found on re-read.".into());
    };
    if item.status != prepared.status || item.version != prepared.version {
        return Err("Confirmation mismatch: the disposal status or version differs.".into());
    }
    let proceeds = payment_create_amount_minor(&draft.input.proceeds).unwrap_or(-1);
    if item.proceeds_minor != proceeds {
        return Err("Confirmation mismatch: the disposal proceeds differ.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedDisposalDecisionDraft {
    pub disposal_id: String,
    pub asset_id: String,
    pub post: bool,
    pub expected_version: i64,
    pub reason: String,
    pub asset_number: String,
}

pub fn build_fixed_disposal_decision(
    detail: &FixedAssetDetail,
    disposal: &FixedAssetDisposal,
    access: &Access,
    viewer_id: Option<&str>,
    post: bool,
    reason: &str,
) -> Result<FixedDisposalDecisionDraft, String> {
    if !can_decide_fixed_disposal(disposal, access, viewer_id, post) {
        return Err(fixed_disposal_decide_note(disposal, access, viewer_id, post)
            .unwrap_or_else(|| "Refresh the disposal, then decide it again.".to_owned()));
    }
    let version = fixed_disposal_decide_basis(disposal)
        .ok_or_else(|| "Refresh the disposal, then decide it again.".to_owned())?;
    validate_fixed_asset_decision(version, reason)?;
    Ok(FixedDisposalDecisionDraft {
        disposal_id: disposal.id.clone(),
        asset_id: detail.asset.id.clone(),
        post,
        expected_version: version,
        reason: reason.trim().to_owned(),
        asset_number: detail.asset.asset_number.clone(),
    })
}

pub fn fixed_disposal_decision_notice(
    decided: &DecidedFixedDisposal,
    draft: &FixedDisposalDecisionDraft,
) -> String {
    format!(
        "Disposal of asset {} {} — server confirms status {} (version {}).",
        draft.asset_number,
        if draft.post { "posted" } else { "cancelled" },
        decided.status,
        decided.version
    )
}

pub fn confirm_fixed_disposal_decision(
    decided: &DecidedFixedDisposal,
    draft: &FixedDisposalDecisionDraft,
    found: &FixedAssetDetail,
) -> Result<(), String> {
    let Some(item) = found
        .disposals
        .iter()
        .find(|disposal| disposal.id == draft.disposal_id)
    else {
        return Err("Confirmation mismatch: the disposal was not found on re-read.".into());
    };
    if item.status != decided.status || item.version != decided.version {
        return Err("Confirmation mismatch: the disposal status or version differs.".into());
    }
    if found.asset.id != draft.asset_id || decided.asset_id != draft.asset_id {
        return Err("Confirmation mismatch: the asset differs.".into());
    }
    if !draft.post && decided.status != "cancelled" {
        return Err("Confirmation mismatch: the disposal status differs.".into());
    }
    match decided.asset_version {
        Some(version) if found.asset.version == version => {}
        _ => {
            return Err("Confirmation mismatch: the asset version differs.".into());
        }
    }
    Ok(())
}

#[allow(non_snake_case)]
pub fn FixedAssets(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            FixedAssetsBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn FixedAssetsBodyView(port: AppPort, holding_slug: String) -> Element {
    FixedAssetsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn FixedAssetsBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let assets = use_resource(move || {
        let p = first.clone();
        async move { p.list_fixed_assets().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_fixed_asset_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = assets.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(page) => (fixed_rows(page), Some(page.clone()), None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = assets;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = assets;
        l.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Fixed assets", &holding_slug)}
            section { class: "fin-card", aria_label: "Fixed assets",
                h2 { class: "fin-h2", "Fixed assets" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &error {
                    {fail_block(err, retry)}
                }
                if let Some(page) = &data {
                    p { class: "fin-muted", "{fixed_summary(page)}" }
                }
                if !waiting && error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No fixed assets yet" }
                        p { class: "fin-muted", "Prepared fixed assets will appear here as soon as they are recorded." }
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
                section { class: "fin-card", aria_label: "Fixed asset record",
                    h2 { class: "fin-h2", "Fixed asset {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                        View::Fail(err) => fail_block(err, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            if detail.asset.id == *id {
                                div { key: "{detail.asset.id}", {FixedAssetRecordView(port.clone(), detail.clone(), done)} }
                            } else {
                                p { class: "fin-muted", role: "status", aria_live: "polite", "Loading…" }
                            }
                        },
                        View::Ready(None) => not_found("Fixed asset not found"),
                    }
                }
            }
            if let Some(page) = &data {
                section { class: "fin-card", aria_label: "New fixed asset",
                    h2 { class: "fin-h2", "New fixed asset" }
                    {FixedAssetCreateView(port.clone(), page.access.clone(), done)}
                }
            }
        }
    }
}

pub fn fixed_asset_is(detail: &FixedAssetDetail, id: &str) -> bool {
    let id = id.trim();
    !id.is_empty() && detail.asset.id == id
}

pub fn fixed_asset_denied_note(access: &Access) -> Option<String> {
    if access.read {
        None
    } else {
        Some("Your role cannot view this fixed asset.".to_owned())
    }
}

#[allow(non_snake_case)]
pub fn FixedAssetRecord(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            FixedAssetRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn FixedAssetRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    FixedAssetRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn FixedAssetRecordBody(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.trim().to_owned();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_fixed_asset_detail(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Fixed asset", &holding_slug)}
            section { class: "fin-card", aria_label: "Fixed asset record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => match (fixed_asset_is(detail, &id), fixed_asset_denied_note(&detail.access)) {
                        (false, _) => rsx! {
                            p { class: "fin-muted", role: "status", aria_live: "polite", "Loading…" }
                        },
                        (true, Some(note)) => rsx! { p { class: "fin-error", role: "alert", "{note}" } },
                        (true, None) => rsx! {
                            div { key: "{detail.asset.id}", {FixedAssetRecordView(port.clone(), detail.clone(), refreshed)} }
                        },
                    },
                    View::Ready(None) => not_found("Fixed asset not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FixedAssetRecordSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Fixed asset", &holding_slug)}
                section { class: "fin-card", aria_label: "Fixed asset record",
                    {not_found("Fixed asset not found")}
                }
            }
        }
    } else {
        FixedAssetRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn FixedAssetRecordPane(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    FixedAssetRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn FixedAssetRecordPaneSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Fixed asset", &holding_slug)}
                section { class: "fin-card", aria_label: "Fixed asset record",
                    {not_found("Fixed asset not found")}
                }
            }
        }
    } else {
        FixedAssetRecordPane(port, holding_slug, id)
    }
}

fn fixed_account_options<'a>(
    accounts: &'a [AccountRef],
    extra_ids: &[&str],
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = accounts
        .iter()
        .filter(|account| account.status == "active")
        .map(|account| {
            (
                account.id.clone(),
                format!("{} · {}", account.code, account.name),
            )
        })
        .collect();
    for id in extra_ids {
        if !id.is_empty() && !out.iter().any(|(known, _)| known == *id) {
            out.push(((*id).to_owned(), (*id).to_owned()));
        }
    }
    out
}

fn fixed_open_periods(periods: &[PeriodRef]) -> Vec<PeriodRef> {
    periods
        .iter()
        .filter(|period| period.state == "open")
        .cloned()
        .collect()
}

fn FixedAssetRecordView(
    port: Arc<dyn FinancePort>,
    detail: FixedAssetDetail,
    done: Callback<()>,
) -> Element {
    let asset = &detail.asset;
    let status = fixed_display_status(&detail);
    let book = money(
        fixed_book_value_minor(asset),
        &asset.currency,
    );
    let accum = asset
        .depreciation_account_id
        .as_deref()
        .unwrap_or("Not configured");
    let expense = asset
        .depreciation_expense_account_id
        .as_deref()
        .unwrap_or("Not configured");
    let activation = asset
        .activation_journal_id
        .as_deref()
        .unwrap_or("Not recognized");
    let creator = asset.created_by.as_deref().unwrap_or("Not recorded");
    rsx! {
        div {
            h2 { class: "fin-h2", "{asset.asset_number} · {asset.name}" }
            p { class: "fin-muted", "{status} · version {asset.version} · in service {asset.in_service_date}" }
            dl { class: "fin-fields",
                div { class: "fin-field", dt { "Cost" } dd { "{money(asset.cost_minor, &asset.currency)}" } }
                div { class: "fin-field", dt { "Residual value" } dd { "{money(asset.residual_minor, &asset.currency)}" } }
                div { class: "fin-field", dt { "Accumulated depreciation" } dd { "{money(asset.accumulated_depreciation_minor, &asset.currency)}" } }
                div { class: "fin-field", dt { "Book value" } dd { "{book}" } }
                div { class: "fin-field", dt { "Useful life" } dd { "{asset.useful_life_months} months" } }
                div { class: "fin-field", dt { "Cost account" } dd { "{asset.account_id}" } }
                div { class: "fin-field", dt { "Accumulated depreciation account" } dd { "{accum}" } }
                div { class: "fin-field", dt { "Depreciation expense account" } dd { "{expense}" } }
                div { class: "fin-field", dt { "Acquisition journal" } dd { "{activation}" } }
                div { class: "fin-field", dt { "Prepared by" } dd { "{creator}" } }
            }
            {FixedAssetEditView(port.clone(), detail.clone(), done)}
            {FixedAssetCancelView(port.clone(), detail.clone(), done)}
            {FixedAssetActivateView(port.clone(), detail.clone(), done)}
            {FixedAssetDepreciateView(port.clone(), detail.clone(), done)}
            {FixedDisposalPrepareView(port.clone(), detail.clone(), done)}
            h2 { class: "fin-h2", "Retained asset history" }
            if detail.depreciations.is_empty() {
                p { class: "fin-muted", "No depreciation posted yet." }
            }
            for item in detail.depreciations.clone() {
                p { class: "fin-muted", key: "{item.id}", "{item.depreciation_month} · {money(item.amount_minor, &asset.currency)} · journal {item.journal_id}" }
            }
            for disposal in detail.disposals.clone() {
                article { key: "{disposal.id}",
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Disposal" } dd { "{disposal.status}" } }
                        div { class: "fin-field", dt { "Proceeds" } dd { "{money(disposal.proceeds_minor, &asset.currency)}" } }
                        div { class: "fin-field", dt { "Entry date" } dd { "{disposal.entry_date}" } }
                        div { class: "fin-field", dt { "Prepared by" } dd { "{disposal.created_by}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{disposal.version}" } }
                    }
                    {FixedDisposalDecideView(port.clone(), detail.clone(), disposal.clone(), done)}
                }
            }
            if detail.events.is_empty() {
                p { class: "fin-muted", "No retained events yet." }
            }
            for event in detail.events.clone() {
                p { class: "fin-muted", key: "{event.id}", "{event.event_type} · asset version {event.asset_version} · {event.actor_id}" }
            }
        }
    }
}

fn FixedAssetCreateView(
    port: Arc<dyn FinancePort>,
    access: Access,
    done: Callback<()>,
) -> Element {
    if access.can_write() {
        FixedAssetCreateForm(port, access, done)
    } else {
        match fixed_write_note(&access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedFixedCreate {
    input: FixedCreateDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedCreateAttempt {
    key: String,
    input: FixedCreateDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedCreateReceipt {
    written: WrittenFixedAsset,
    input: FixedCreateDraft,
}

fn held_fixed_create_uncertain(
    held: Option<&PreparedFixedCreate>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_fixed_create_line(held: &PreparedFixedCreate) -> String {
    format!(
        "Result unknown: this fixed asset ({}) may already have been prepared. Try again resends exactly this asset under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the fixed assets list, or reload, to see whether it landed before changing anything.",
        held.input.input.asset_number
    )
}

#[allow(non_snake_case)]
fn FixedAssetCreateForm(
    port: Arc<dyn FinancePort>,
    access: Access,
    done: Callback<()>,
) -> Element {
    let first = port.clone();
    let charts_res = use_resource(move || {
        let p = first.clone();
        async move { p.list_charts().await }
    });
    let mut chart_sel = use_signal(String::new);
    let chart_sig = chart_sel;
    let second = port.clone();
    let accounts_res = use_resource(move || {
        let p = second.clone();
        async move {
            let want = chart_sig.read().clone();
            if want.is_empty() {
                Ok(Vec::new())
            } else {
                p.list_accounts(&want).await
            }
        }
    });
    use_effect(move || {
        if !chart_sel.read().is_empty() {
            return;
        }
        if let Some(Ok(charts)) = &*charts_res.read() {
            if let Some(first_chart) = charts.first() {
                let id = first_chart.id.clone();
                chart_sel.set(id);
            }
        }
    });
    let mut number_in = use_signal(String::new);
    let mut name_in = use_signal(String::new);
    let mut currency_in = use_signal(String::new);
    let mut cost_in = use_signal(String::new);
    let mut residual_in = use_signal(|| "0".to_owned());
    let mut life_in = use_signal(|| "36".to_owned());
    let mut service_in = use_signal(String::new);
    let mut cost_account_in = use_signal(String::new);
    let mut accum_in = use_signal(String::new);
    let mut expense_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedFixedCreate>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<FixedCreateAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<FixedCreateReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_fixed_asset(&a.input.input, &a.key).await,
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
            Ok(written) => {
                latched_uncertain.set(false);
                receipt.set(Some(FixedCreateReceipt {
                    written,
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
                Some(_) => Some(p.list_fixed_assets().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let retry_charts = Callback::new(move |_: ()| {
        let mut r = charts_res;
        r.restart();
    });
    let retry_accounts = Callback::new(move |_: ()| {
        let mut r = accounts_res;
        r.restart();
    });
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_fixed_create_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_fixed_create_line(held_item)));
            }
            return;
        }
        match build_fixed_create(
            &access_prepare,
            &number_in.read().clone(),
            &name_in.read().clone(),
            &cost_account_in.read().clone(),
            &accum_in.read().clone(),
            &expense_in.read().clone(),
            &currency_in.read().clone(),
            &cost_in.read().clone(),
            &residual_in.read().clone(),
            &life_in.read().clone(),
            &service_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| fixed_asset_create_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedFixedCreate { input, key }));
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
        attempt.set(Some(FixedCreateAttempt {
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
    let charts_got = charts_res.read();
    let (charts_now, charts_error, charts_waiting): (Vec<ChartRef>, Option<FinanceError>, bool) =
        match view((*charts_got).as_ref()) {
            View::Ready(list) => (list.clone(), None, false),
            View::Fail(error) => (Vec::new(), Some(error.clone()), false),
            View::Wait => (Vec::new(), None, true),
        };
    let accounts_got = accounts_res.read();
    let (accounts_now, accounts_error, accounts_waiting): (
        Vec<AccountRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*accounts_got).as_ref()) {
        View::Ready(list) => (list.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let account_options = fixed_account_options(&accounts_now, &[]);
    let number_now = number_in.read().clone();
    let name_now = name_in.read().clone();
    let currency_now = currency_in.read().clone();
    let cost_now = cost_in.read().clone();
    let residual_now = residual_in.read().clone();
    let life_now = life_in.read().clone();
    let service_now = service_in.read().clone();
    let cost_account_now = cost_account_in.read().clone();
    let accum_now = accum_in.read().clone();
    let expense_now = expense_in.read().clone();
    let chart_now = chart_sel.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_fixed_create_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare a fixed asset" }
            p { class: "fin-muted", "Preparing records a draft asset. Recognition is a separate independent step on the asset record. The chart fixes which accounts can be chosen; the server re-checks accounts, currency and amounts." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This asset was prepared below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-fixed-chart", "Chart" }
                if charts_waiting {
                    p { class: "fin-muted", "Loading charts…" }
                }
                if let Some(error) = &charts_error {
                    {fail_block(error, retry_charts)}
                }
                if !charts_waiting && charts_error.is_none() {
                    if charts_now.is_empty() {
                        p { class: "fin-muted", "No active chart is available in this workspace." }
                    } else {
                        select {
                            id: "fin-fixed-chart",
                            class: "fin-select",
                            value: "{chart_now}",
                            disabled: busy || locked,
                            onchange: move |event| {
                                chart_sel.set(event.value());
                                cost_account_in.set(String::new());
                                accum_in.set(String::new());
                                expense_in.set(String::new());
                                reset_prepared.call(());
                            },
                            for chart in charts_now.clone() {
                                option { key: "{chart.id}", value: "{chart.id}",
                                    if chart.name.is_empty() { "{chart.id} ({chart.base_currency})" } else { "{chart.name} ({chart.base_currency})" }
                                }
                            }
                        }
                    }
                }
                label { class: "fin-label", r#for: "fin-fixed-number", "Asset number" }
                input { id: "fin-fixed-number", class: "fin-input", value: "{number_now}", disabled: busy || locked, oninput: move |event| { number_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-fixed-name", "Name" }
                input { id: "fin-fixed-name", class: "fin-input", value: "{name_now}", disabled: busy || locked, oninput: move |event| { name_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-fixed-currency", "Currency" }
                input { id: "fin-fixed-currency", class: "fin-input", value: "{currency_now}", disabled: busy || locked, oninput: move |event| { currency_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-fixed-cost", "Acquisition cost" }
                input { id: "fin-fixed-cost", class: "fin-input", value: "{cost_now}", disabled: busy || locked, oninput: move |event| { cost_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-fixed-residual", "Residual value" }
                input { id: "fin-fixed-residual", class: "fin-input", value: "{residual_now}", disabled: busy || locked, oninput: move |event| { residual_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-fixed-life", "Useful life, months" }
                input { id: "fin-fixed-life", class: "fin-input", value: "{life_now}", disabled: busy || locked, oninput: move |event| { life_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-fixed-service", "In-service date" }
                input { id: "fin-fixed-service", class: "fin-input", value: "{service_now}", disabled: busy || locked, oninput: move |event| { service_in.set(event.value()); reset_prepared.call(()); } }
                if accounts_waiting {
                    p { class: "fin-muted", "Loading accounts…" }
                }
                if let Some(error) = &accounts_error {
                    {fail_block(error, retry_accounts)}
                }
                if !accounts_waiting && accounts_error.is_none() {
                    label { class: "fin-label", r#for: "fin-fixed-cost-account", "Acquisition cost account" }
                    select { id: "fin-fixed-cost-account", class: "fin-select", value: "{cost_account_now}", disabled: busy || locked,
                        onchange: move |event| { cost_account_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Choose an account" }
                        for (value, label) in account_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                    label { class: "fin-label", r#for: "fin-fixed-accum-account", "Accumulated depreciation account (optional)" }
                    select { id: "fin-fixed-accum-account", class: "fin-select", value: "{accum_now}", disabled: busy || locked,
                        onchange: move |event| { accum_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Not configured" }
                        for (value, label) in account_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                    label { class: "fin-label", r#for: "fin-fixed-expense-account", "Depreciation expense account (optional)" }
                    select { id: "fin-fixed-expense-account", class: "fin-select", value: "{expense_now}", disabled: busy || locked,
                        onchange: move |event| { expense_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Not configured" }
                        for (value, label) in account_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare asset" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending prepare request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared asset" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Asset" } dd { "{current.input.input.asset_number} · {current.input.input.name}" } }
                            div { class: "fin-field", dt { "Cost" } dd { "{current.input.input.cost} {current.input.input.currency}" } }
                            div { class: "fin-field", dt { "Residual" } dd { "{current.input.input.residual}" } }
                            div { class: "fin-field", dt { "Useful life" } dd { "{current.input.input.useful_life_months} months" } }
                            div { class: "fin-field", dt { "In service" } dd { "{current.input.input.in_service_date}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this asset. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare fixed asset" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh assets" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_fixed_create_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this asset, so nothing was prepared. Try again resends exactly this asset under the same reference; editing a field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh assets" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Asset prepared" }
                    p { class: "fin-balance-ok", role: "status", "{fixed_create_notice(&current_receipt.written, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the fixed assets record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The asset was prepared, but the fixed assets could not be re-read ({error_line(error)}). Reopen this asset before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_fixed_create(&current_receipt.written, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the fixed assets record carries this asset." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this asset before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                    p { class: "fin-muted", "Fixed asset {current_receipt.written.id} prepared." }
                }
            }
        }
    }
}

fn FixedAssetEditView(
    port: Arc<dyn FinancePort>,
    detail: FixedAssetDetail,
    done: Callback<()>,
) -> Element {
    if can_edit_fixed(&detail.asset, &detail.access) {
        FixedAssetEditForm(port, detail, done)
    } else {
        match fixed_edit_note(&detail.asset, &detail.access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedFixedEdit {
    input: FixedEditDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedEditAttempt {
    key: String,
    input: FixedEditDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedEditReceipt {
    written: WrittenFixedAsset,
    input: FixedEditDraft,
}

fn held_fixed_edit_uncertain(
    held: Option<&PreparedFixedEdit>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_fixed_edit_line(held: &PreparedFixedEdit) -> String {
    format!(
        "Result unknown: this draft revision for asset {} may already have been saved. Try again resends exactly this revision under the same reference, so it cannot save twice. Terms are locked until this resolves — reopen the asset, or reload, to see whether it landed before changing anything.",
        held.input.input.create.asset_number
    )
}

#[allow(non_snake_case)]
fn FixedAssetEditForm(
    port: Arc<dyn FinancePort>,
    detail: FixedAssetDetail,
    done: Callback<()>,
) -> Element {
    let seed = detail.asset.clone();
    let seed_number = seed.asset_number.clone();
    let seed_name = seed.name.clone();
    let seed_currency = seed.currency.clone();
    let seed_cost = minor_text(seed.cost_minor);
    let seed_residual = minor_text(seed.residual_minor);
    let seed_life = seed.useful_life_months.to_string();
    let seed_service = seed.in_service_date.clone();
    let seed_cost_account = seed.account_id.clone();
    let seed_accum = seed.depreciation_account_id.clone().unwrap_or_default();
    let seed_expense = seed
        .depreciation_expense_account_id
        .clone()
        .unwrap_or_default();
    let seed_extra: Vec<String> = [
        seed.account_id.clone(),
        seed.depreciation_account_id.clone().unwrap_or_default(),
        seed.depreciation_expense_account_id.clone().unwrap_or_default(),
    ]
    .into_iter()
    .filter(|value| !value.is_empty())
    .collect();
    let first = port.clone();
    let charts_res = use_resource(move || {
        let p = first.clone();
        async move { p.list_charts().await }
    });
    let mut chart_sel = use_signal(String::new);
    let chart_sig = chart_sel;
    let second = port.clone();
    let accounts_res = use_resource(move || {
        let p = second.clone();
        async move {
            let want = chart_sig.read().clone();
            if want.is_empty() {
                Ok(Vec::new())
            } else {
                p.list_accounts(&want).await
            }
        }
    });
    use_effect(move || {
        if !chart_sel.read().is_empty() {
            return;
        }
        if let Some(Ok(charts)) = &*charts_res.read() {
            if let Some(first_chart) = charts.first() {
                let id = first_chart.id.clone();
                chart_sel.set(id);
            }
        }
    });
    let mut number_in = use_signal(|| seed_number.clone());
    let mut name_in = use_signal(|| seed_name.clone());
    let mut currency_in = use_signal(|| seed_currency.clone());
    let mut cost_in = use_signal(|| seed_cost.clone());
    let mut residual_in = use_signal(|| seed_residual.clone());
    let mut life_in = use_signal(|| seed_life.clone());
    let mut service_in = use_signal(|| seed_service.clone());
    let mut cost_account_in = use_signal(|| seed_cost_account.clone());
    let mut accum_in = use_signal(|| seed_accum.clone());
    let mut expense_in = use_signal(|| seed_expense.clone());
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedFixedEdit>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<FixedEditAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<FixedEditReceipt>);
    let edit_asset = detail.asset.id.clone();
    let edit_port = port.clone();
    let edit_res = use_resource(move || {
        let p = edit_port.clone();
        let asset_id = edit_asset.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.edit_fixed_asset(&asset_id, &a.input.input, &a.key).await,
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
        let outcome = (*edit_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(written) => {
                latched_uncertain.set(false);
                receipt.set(Some(FixedEditReceipt {
                    written,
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
    let receipt_asset = detail.asset.id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let receipt_asset = receipt_asset.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(
                    p.get_fixed_asset_detail(&receipt_asset)
                        .await
                        .and_then(|found| {
                            found.ok_or_else(|| {
                                FinanceError::Unavailable(
                                    "the asset was not found on re-read".to_owned(),
                                )
                            })
                        }),
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let retry_charts = Callback::new(move |_: ()| {
        let mut r = charts_res;
        r.restart();
    });
    let retry_accounts = Callback::new(move |_: ()| {
        let mut r = accounts_res;
        r.restart();
    });
    let asset_prepare = detail.asset.clone();
    let access_prepare = detail.access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_fixed_edit_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_fixed_edit_line(held_item)));
            }
            return;
        }
        match build_fixed_edit(
            &asset_prepare,
            &access_prepare,
            &number_in.read().clone(),
            &name_in.read().clone(),
            &cost_account_in.read().clone(),
            &accum_in.read().clone(),
            &expense_in.read().clone(),
            &currency_in.read().clone(),
            &cost_in.read().clone(),
            &residual_in.read().clone(),
            &life_in.read().clone(),
            &service_in.read().clone(),
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| fixed_asset_edit_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedFixedEdit { input, key }));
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
        attempt.set(Some(FixedEditAttempt {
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
    let charts_got = charts_res.read();
    let (charts_now, charts_error, charts_waiting): (Vec<ChartRef>, Option<FinanceError>, bool) =
        match view((*charts_got).as_ref()) {
            View::Ready(list) => (list.clone(), None, false),
            View::Fail(error) => (Vec::new(), Some(error.clone()), false),
            View::Wait => (Vec::new(), None, true),
        };
    let accounts_got = accounts_res.read();
    let (accounts_now, accounts_error, accounts_waiting): (
        Vec<AccountRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*accounts_got).as_ref()) {
        View::Ready(list) => (list.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let extra_refs: Vec<&str> = seed_extra.iter().map(String::as_str).collect();
    let account_options = fixed_account_options(&accounts_now, &extra_refs);
    let number_now = number_in.read().clone();
    let name_now = name_in.read().clone();
    let currency_now = currency_in.read().clone();
    let cost_now = cost_in.read().clone();
    let residual_now = residual_in.read().clone();
    let life_now = life_in.read().clone();
    let service_now = service_in.read().clone();
    let cost_account_now = cost_account_in.read().clone();
    let accum_now = accum_in.read().clone();
    let expense_now = expense_in.read().clone();
    let reason_now = reason_in.read().clone();
    let chart_now = chart_sel.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_fixed_edit_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Edit unrecognized asset" }
            p { class: "fin-muted", "Editing revises this draft asset only. The server re-checks the current version and refuses if the asset changed since it was loaded." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This draft was revised below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-fixed-edit-chart", "Chart" }
                if charts_waiting {
                    p { class: "fin-muted", "Loading charts…" }
                }
                if let Some(error) = &charts_error {
                    {fail_block(error, retry_charts)}
                }
                if !charts_waiting && charts_error.is_none() && !charts_now.is_empty() {
                    select {
                        id: "fin-fixed-edit-chart",
                        class: "fin-select",
                        value: "{chart_now}",
                        disabled: busy || locked,
                        onchange: move |event| {
                            chart_sel.set(event.value());
                            reset_prepared.call(());
                        },
                        for chart in charts_now.clone() {
                            option { key: "{chart.id}", value: "{chart.id}",
                                if chart.name.is_empty() { "{chart.id} ({chart.base_currency})" } else { "{chart.name} ({chart.base_currency})" }
                            }
                        }
                    }
                }
                label { class: "fin-label", r#for: "fin-fixed-edit-number", "Asset number" }
                input { id: "fin-fixed-edit-number", class: "fin-input", value: "{number_now}", disabled: busy || locked, oninput: move |event| { number_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-fixed-edit-name", "Name" }
                input { id: "fin-fixed-edit-name", class: "fin-input", value: "{name_now}", disabled: busy || locked, oninput: move |event| { name_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-fixed-edit-currency", "Currency" }
                input { id: "fin-fixed-edit-currency", class: "fin-input", value: "{currency_now}", disabled: busy || locked, oninput: move |event| { currency_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-fixed-edit-cost", "Acquisition cost" }
                input { id: "fin-fixed-edit-cost", class: "fin-input", value: "{cost_now}", disabled: busy || locked, oninput: move |event| { cost_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-fixed-edit-residual", "Residual value" }
                input { id: "fin-fixed-edit-residual", class: "fin-input", value: "{residual_now}", disabled: busy || locked, oninput: move |event| { residual_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-fixed-edit-life", "Useful life, months" }
                input { id: "fin-fixed-edit-life", class: "fin-input", value: "{life_now}", disabled: busy || locked, oninput: move |event| { life_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-fixed-edit-service", "In-service date" }
                input { id: "fin-fixed-edit-service", class: "fin-input", value: "{service_now}", disabled: busy || locked, oninput: move |event| { service_in.set(event.value()); reset_prepared.call(()); } }
                if accounts_waiting {
                    p { class: "fin-muted", "Loading accounts…" }
                }
                if let Some(error) = &accounts_error {
                    {fail_block(error, retry_accounts)}
                }
                if !accounts_waiting && accounts_error.is_none() {
                    label { class: "fin-label", r#for: "fin-fixed-edit-cost-account", "Acquisition cost account" }
                    select { id: "fin-fixed-edit-cost-account", class: "fin-select", value: "{cost_account_now}", disabled: busy || locked,
                        onchange: move |event| { cost_account_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Choose an account" }
                        for (value, label) in account_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                    label { class: "fin-label", r#for: "fin-fixed-edit-accum-account", "Accumulated depreciation account (optional)" }
                    select { id: "fin-fixed-edit-accum-account", class: "fin-select", value: "{accum_now}", disabled: busy || locked,
                        onchange: move |event| { accum_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Not configured" }
                        for (value, label) in account_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                    label { class: "fin-label", r#for: "fin-fixed-edit-expense-account", "Depreciation expense account (optional)" }
                    select { id: "fin-fixed-edit-expense-account", class: "fin-select", value: "{expense_now}", disabled: busy || locked,
                        onchange: move |event| { expense_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Not configured" }
                        for (value, label) in account_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                label { class: "fin-label", r#for: "fin-fixed-edit-reason", "Revision reason" }
                input { id: "fin-fixed-edit-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare revision" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending revision request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared revision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Asset" } dd { "{current.input.input.create.asset_number} · {current.input.input.create.name}" } }
                            div { class: "fin-field", dt { "Cost" } dd { "{current.input.input.create.cost} {current.input.input.create.currency}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Saving uses the secure reference held for this revision. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Saving…" } else { "Save draft revision" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh asset" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_fixed_edit_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this revision, so the draft is unchanged. Try again resends exactly this revision under the same reference; editing a field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh asset" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Revision saved" }
                    p { class: "fin-balance-ok", role: "status", "{fixed_edit_notice(&current_receipt.written, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the asset record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The revision was saved, but the asset could not be re-read ({error_line(error)}). Reopen this asset before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_fixed_edit(&current_receipt.written, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the asset record carries this revision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this asset before doing anything else with it." }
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

fn FixedAssetCancelView(
    port: Arc<dyn FinancePort>,
    detail: FixedAssetDetail,
    done: Callback<()>,
) -> Element {
    if can_cancel_fixed(&detail.asset, &detail.access) {
        FixedAssetCancelForm(port, detail, done)
    } else {
        match fixed_cancel_note(&detail.asset, &detail.access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedFixedCancel {
    input: FixedCancelDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedCancelAttempt {
    key: String,
    input: FixedCancelDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedCancelReceipt {
    decided: DecidedFixedAsset,
    input: FixedCancelDraft,
}

fn held_fixed_cancel_uncertain(
    held: Option<&PreparedFixedCancel>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_fixed_cancel_line(held: &PreparedFixedCancel) -> String {
    format!(
        "Result unknown: this draft asset ({}) may already have been cancelled. Try again resends exactly this cancellation under the same reference, so it cannot cancel twice. Terms are locked until this resolves — reopen the asset, or reload, to see whether it landed before changing anything.",
        held.input.asset_number
    )
}

#[allow(non_snake_case)]
fn FixedAssetCancelForm(
    port: Arc<dyn FinancePort>,
    detail: FixedAssetDetail,
    done: Callback<()>,
) -> Element {
    let heading = format!(
        "{} · {}",
        detail.asset.asset_number, detail.asset.name
    );
    let version = detail.asset.version;
    let asset_id = detail.asset.id.clone();
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedFixedCancel>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<FixedCancelAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<FixedCancelReceipt>);
    let cancel_port = port.clone();
    let cancel_res = use_resource(move || {
        let p = cancel_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.cancel_fixed_asset(
                        &a.input.asset_id,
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
        let outcome = (*cancel_res.read()).clone().flatten();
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
                receipt.set(Some(FixedCancelReceipt {
                    decided,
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
    let receipt_asset = asset_id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let receipt_asset = receipt_asset.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(
                    p.get_fixed_asset_detail(&receipt_asset)
                        .await
                        .and_then(|found| {
                            found.ok_or_else(|| {
                                FinanceError::Unavailable(
                                    "the asset was not found on re-read".to_owned(),
                                )
                            })
                        }),
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let asset_prepare = detail.asset.clone();
    let access_prepare = detail.access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_fixed_cancel_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_fixed_cancel_line(held_item)));
            }
            return;
        }
        match build_fixed_cancel(&asset_prepare, &access_prepare, &reason_in.read().clone()) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| fixed_asset_cancel_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedFixedCancel { input, key }));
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
        attempt.set(Some(FixedCancelAttempt {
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
        || held_fixed_cancel_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Cancel unrecognized asset" }
            p { class: "fin-muted", "Cancelling applies to draft asset {heading} (version {version}). It requires finance.write — the server re-checks it and refuses if the asset changed since it was loaded." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This asset was cancelled below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-fixed-cancel-reason", "Draft cancellation reason" }
                input { id: "fin-fixed-cancel-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare cancellation" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending cancellation request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared cancellation" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Asset" } dd { "{heading}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Cancelling uses the secure reference held for this prepared cancellation. Editing the reason discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Cancelling…" } else { "Cancel unrecognized asset" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh asset" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_fixed_cancel_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this cancellation, so the draft is unchanged. Try again resends exactly this cancellation under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh asset" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Cancellation confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{fixed_cancel_notice(&current_receipt.decided, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the asset record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The asset was cancelled, but it could not be re-read ({error_line(error)}). Reopen this asset before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_fixed_cancel(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the asset record carries this cancellation." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this asset before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                    p { class: "fin-muted", "Fixed asset {asset_id} cancelled." }
                }
            }
        }
    }
}

fn FixedAssetActivateView(
    port: Arc<dyn FinancePort>,
    detail: FixedAssetDetail,
    done: Callback<()>,
) -> Element {
    if can_activate_fixed(&detail.asset, &detail.access, detail.viewer_id.as_deref()) {
        FixedAssetActivateForm(port, detail, done)
    } else {
        match fixed_activate_note(&detail.asset, &detail.access, detail.viewer_id.as_deref()) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedFixedActivate {
    input: FixedActivateDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedActivateAttempt {
    key: String,
    input: FixedActivateDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedActivateReceipt {
    decided: DecidedFixedAsset,
    input: FixedActivateDraft,
}

fn held_fixed_activate_uncertain(
    held: Option<&PreparedFixedActivate>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_fixed_activate_line(held: &PreparedFixedActivate) -> String {
    format!(
        "Result unknown: asset {} may already have been recognized. Try again resends exactly this recognition under the same reference, so it cannot recognize twice. Terms are locked until this resolves — reopen the asset, or reload, to see whether it landed before changing anything.",
        held.input.asset_number
    )
}

#[allow(non_snake_case)]
fn FixedAssetActivateForm(
    port: Arc<dyn FinancePort>,
    detail: FixedAssetDetail,
    done: Callback<()>,
) -> Element {
    let heading = format!(
        "{} · {}",
        detail.asset.asset_number, detail.asset.name
    );
    let seed_entry = detail.asset.in_service_date.clone();
    let seed_extra: Vec<String> = [
        detail.asset.account_id.clone(),
        detail.asset.depreciation_account_id.clone().unwrap_or_default(),
        detail
            .asset
            .depreciation_expense_account_id
            .clone()
            .unwrap_or_default(),
    ]
    .into_iter()
    .filter(|value| !value.is_empty())
    .collect();
    let first = port.clone();
    let charts_res = use_resource(move || {
        let p = first.clone();
        async move { p.list_charts().await }
    });
    let second = port.clone();
    let periods_res = use_resource(move || {
        let p = second.clone();
        async move { p.list_periods().await }
    });
    let mut chart_sel = use_signal(String::new);
    let chart_sig = chart_sel;
    let third = port.clone();
    let accounts_res = use_resource(move || {
        let p = third.clone();
        async move {
            let want = chart_sig.read().clone();
            if want.is_empty() {
                Ok(Vec::new())
            } else {
                p.list_accounts(&want).await
            }
        }
    });
    use_effect(move || {
        if !chart_sel.read().is_empty() {
            return;
        }
        if let Some(Ok(charts)) = &*charts_res.read() {
            if let Some(first_chart) = charts.first() {
                let id = first_chart.id.clone();
                chart_sel.set(id);
            }
        }
    });
    let mut period_in = use_signal(String::new);
    let mut entry_in = use_signal(|| seed_entry.clone());
    let mut offset_in = use_signal(String::new);
    let mut evidence_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedFixedActivate>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<FixedActivateAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<FixedActivateReceipt>);
    let activate_port = port.clone();
    let activate_asset = detail.asset.id.clone();
    let activate_res = use_resource(move || {
        let p = activate_port.clone();
        let asset_id = activate_asset.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.activate_fixed_asset(&asset_id, &a.input.input, &a.key).await,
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
        let outcome = (*activate_res.read()).clone().flatten();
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
                receipt.set(Some(FixedActivateReceipt {
                    decided,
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
    let receipt_asset = detail.asset.id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let receipt_asset = receipt_asset.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(
                    p.get_fixed_asset_detail(&receipt_asset)
                        .await
                        .and_then(|found| {
                            found.ok_or_else(|| {
                                FinanceError::Unavailable(
                                    "the asset was not found on re-read".to_owned(),
                                )
                            })
                        }),
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let retry_charts = Callback::new(move |_: ()| {
        let mut r = charts_res;
        r.restart();
    });
    let retry_periods = Callback::new(move |_: ()| {
        let mut r = periods_res;
        r.restart();
    });
    let retry_accounts = Callback::new(move |_: ()| {
        let mut r = accounts_res;
        r.restart();
    });
    let asset_prepare = detail.asset.clone();
    let access_prepare = detail.access.clone();
    let viewer_prepare = detail.viewer_id.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_fixed_activate_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_fixed_activate_line(held_item)));
            }
            return;
        }
        match build_fixed_activate(
            &asset_prepare,
            &access_prepare,
            viewer_prepare.as_deref(),
            &period_in.read().clone(),
            &entry_in.read().clone(),
            &offset_in.read().clone(),
            &evidence_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| fixed_asset_activate_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedFixedActivate { input, key }));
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
        attempt.set(Some(FixedActivateAttempt {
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
    let charts_got = charts_res.read();
    let (charts_now, charts_error, charts_waiting): (Vec<ChartRef>, Option<FinanceError>, bool) =
        match view((*charts_got).as_ref()) {
            View::Ready(list) => (list.clone(), None, false),
            View::Fail(error) => (Vec::new(), Some(error.clone()), false),
            View::Wait => (Vec::new(), None, true),
        };
    let periods_got = periods_res.read();
    let (periods_now, periods_error, periods_waiting): (
        Vec<PeriodRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*periods_got).as_ref()) {
        View::Ready(list) => (fixed_open_periods(list), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let accounts_got = accounts_res.read();
    let (accounts_now, accounts_error, accounts_waiting): (
        Vec<AccountRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*accounts_got).as_ref()) {
        View::Ready(list) => (list.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let extra_refs: Vec<&str> = seed_extra.iter().map(String::as_str).collect();
    let account_options = fixed_account_options(&accounts_now, &extra_refs);
    let chart_now = chart_sel.read().clone();
    let period_now = period_in.read().clone();
    let entry_now = entry_in.read().clone();
    let offset_now = offset_in.read().clone();
    let evidence_now = evidence_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_fixed_activate_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Independent acquisition recognition" }
            p { class: "fin-muted", "Recognition posts the acquisition journal for {heading} and needs finance.approve from a reviewer other than the preparer. The server re-checks status, accounts and the entry date." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This asset was recognized below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-fixed-activate-chart", "Chart" }
                if charts_waiting {
                    p { class: "fin-muted", "Loading charts…" }
                }
                if let Some(error) = &charts_error {
                    {fail_block(error, retry_charts)}
                }
                if !charts_waiting && charts_error.is_none() && !charts_now.is_empty() {
                    select {
                        id: "fin-fixed-activate-chart",
                        class: "fin-select",
                        value: "{chart_now}",
                        disabled: busy || locked,
                        onchange: move |event| {
                            chart_sel.set(event.value());
                            offset_in.set(String::new());
                            reset_prepared.call(());
                        },
                        for chart in charts_now.clone() {
                            option { key: "{chart.id}", value: "{chart.id}",
                                if chart.name.is_empty() { "{chart.id} ({chart.base_currency})" } else { "{chart.name} ({chart.base_currency})" }
                            }
                        }
                    }
                }
                label { class: "fin-label", r#for: "fin-fixed-activate-period", "Open accounting period" }
                if periods_waiting {
                    p { class: "fin-muted", "Loading periods…" }
                }
                if let Some(error) = &periods_error {
                    {fail_block(error, retry_periods)}
                }
                if !periods_waiting && periods_error.is_none() {
                    if periods_now.is_empty() {
                        p { class: "fin-muted", "No open period is available in this workspace." }
                    } else {
                        select { id: "fin-fixed-activate-period", class: "fin-select", value: "{period_now}", disabled: busy || locked,
                            onchange: move |event| { period_in.set(event.value()); reset_prepared.call(()); },
                            option { value: "", "Choose a period" }
                            for period in periods_now.clone() {
                                option { key: "{period.id}", value: "{period.id}", "{period.name} · {period.start_date} to {period.end_date}" }
                            }
                        }
                    }
                }
                label { class: "fin-label", r#for: "fin-fixed-activate-entry", "Entry date" }
                input { id: "fin-fixed-activate-entry", class: "fin-input", value: "{entry_now}", disabled: busy || locked, oninput: move |event| { entry_in.set(event.value()); reset_prepared.call(()); } }
                if accounts_waiting {
                    p { class: "fin-muted", "Loading accounts…" }
                }
                if let Some(error) = &accounts_error {
                    {fail_block(error, retry_accounts)}
                }
                if !accounts_waiting && accounts_error.is_none() {
                    label { class: "fin-label", r#for: "fin-fixed-activate-offset", "Acquisition offset account" }
                    select { id: "fin-fixed-activate-offset", class: "fin-select", value: "{offset_now}", disabled: busy || locked,
                        onchange: move |event| { offset_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Choose an account" }
                        for (value, label) in account_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                label { class: "fin-label", r#for: "fin-fixed-activate-evidence", "Original acquisition review evidence" }
                input { id: "fin-fixed-activate-evidence", class: "fin-input", value: "{evidence_now}", disabled: busy || locked, oninput: move |event| { evidence_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare recognition" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending recognition request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared recognition" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Asset" } dd { "{heading}" } }
                            div { class: "fin-field", dt { "Period" } dd { "{current.input.input.period_id}" } }
                            div { class: "fin-field", dt { "Entry date" } dd { "{current.input.input.entry_date}" } }
                            div { class: "fin-field", dt { "Offset account" } dd { "{current.input.input.offset_account_id}" } }
                            div { class: "fin-field", dt { "Evidence" } dd { "{current.input.input.evidence_ref}" } }
                        }
                        p { class: "fin-muted", "Recognizing uses the secure reference held for this recognition. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Recognizing…" } else { "Recognize acquisition and activate" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh asset" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_fixed_activate_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this recognition, so the asset is unchanged. Try again resends exactly this recognition under the same reference; editing a field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh asset" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Recognition confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{fixed_activate_notice(&current_receipt.decided, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the asset record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The asset was recognized, but it could not be re-read ({error_line(error)}). Reopen this asset before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_fixed_activate(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the asset record carries this recognition." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this asset before doing anything else with it." }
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

fn FixedAssetDepreciateView(
    port: Arc<dyn FinancePort>,
    detail: FixedAssetDetail,
    done: Callback<()>,
) -> Element {
    if can_depreciate_fixed(&detail, &detail.access) {
        FixedAssetDepreciateForm(port, detail, done)
    } else {
        match fixed_depreciate_note(&detail, &detail.access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedFixedDepreciate {
    input: FixedDepreciateDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedDepreciateAttempt {
    key: String,
    input: FixedDepreciateDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedDepreciateReceipt {
    posted: DepreciatedFixedAsset,
    input: FixedDepreciateDraft,
}

fn held_fixed_depreciate_uncertain(
    held: Option<&PreparedFixedDepreciate>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_fixed_depreciate_line(held: &PreparedFixedDepreciate) -> String {
    format!(
        "Result unknown: depreciation for asset {} may already have been posted. Try again resends exactly this posting under the same reference, so it cannot post twice. Terms are locked until this resolves — reopen the asset, or reload, to see whether it landed before changing anything.",
        held.input.asset_number
    )
}

#[allow(non_snake_case)]
fn FixedAssetDepreciateForm(
    port: Arc<dyn FinancePort>,
    detail: FixedAssetDetail,
    done: Callback<()>,
) -> Element {
    let heading = format!(
        "{} · {}",
        detail.asset.asset_number, detail.asset.name
    );
    let seed_entry = fixed_next_month(&detail).unwrap_or_default();
    let second = port.clone();
    let periods_res = use_resource(move || {
        let p = second.clone();
        async move { p.list_periods().await }
    });
    let mut period_in = use_signal(String::new);
    let mut entry_in = use_signal(|| seed_entry.clone());
    let mut prepared = use_signal(|| None::<PreparedFixedDepreciate>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<FixedDepreciateAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<FixedDepreciateReceipt>);
    let depr_port = port.clone();
    let depr_asset = detail.asset.id.clone();
    let depr_res = use_resource(move || {
        let p = depr_port.clone();
        let asset_id = depr_asset.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.depreciate_fixed_asset(&asset_id, &a.input.input, &a.key).await,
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
        let outcome = (*depr_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(posted) => {
                latched_uncertain.set(false);
                receipt.set(Some(FixedDepreciateReceipt {
                    posted,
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
    let receipt_asset = detail.asset.id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let receipt_asset = receipt_asset.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(
                    p.get_fixed_asset_detail(&receipt_asset)
                        .await
                        .and_then(|found| {
                            found.ok_or_else(|| {
                                FinanceError::Unavailable(
                                    "the asset was not found on re-read".to_owned(),
                                )
                            })
                        }),
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let retry_periods = Callback::new(move |_: ()| {
        let mut r = periods_res;
        r.restart();
    });
    let detail_prepare = detail.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_fixed_depreciate_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_fixed_depreciate_line(held_item)));
            }
            return;
        }
        match build_fixed_depreciate(
            &detail_prepare,
            &detail_prepare.access,
            &period_in.read().clone(),
            &entry_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| fixed_asset_depreciate_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedFixedDepreciate { input, key }));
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
        attempt.set(Some(FixedDepreciateAttempt {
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
    let periods_got = periods_res.read();
    let (periods_now, periods_error, periods_waiting): (
        Vec<PeriodRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*periods_got).as_ref()) {
        View::Ready(list) => (fixed_open_periods(list), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let period_now = period_in.read().clone();
    let entry_now = entry_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_fixed_depreciate_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Post monthly depreciation" }
            p { class: "fin-muted", "Posting posts the next monthly depreciation for {heading}. Each in-service month posts once, in sequence; the server re-checks the retained history." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "Depreciation was posted below. Reopen the asset to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-fixed-depreciate-period", "Open accounting period" }
                if periods_waiting {
                    p { class: "fin-muted", "Loading periods…" }
                }
                if let Some(error) = &periods_error {
                    {fail_block(error, retry_periods)}
                }
                if !periods_waiting && periods_error.is_none() {
                    if periods_now.is_empty() {
                        p { class: "fin-muted", "No open period is available in this workspace." }
                    } else {
                        select { id: "fin-fixed-depreciate-period", class: "fin-select", value: "{period_now}", disabled: busy || locked,
                            onchange: move |event| { period_in.set(event.value()); reset_prepared.call(()); },
                            option { value: "", "Choose a period" }
                            for period in periods_now.clone() {
                                option { key: "{period.id}", value: "{period.id}", "{period.name} · {period.start_date} to {period.end_date}" }
                            }
                        }
                    }
                }
                label { class: "fin-label", r#for: "fin-fixed-depreciate-entry", "Entry date" }
                input { id: "fin-fixed-depreciate-entry", class: "fin-input", value: "{entry_now}", disabled: busy || locked, oninput: move |event| { entry_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare depreciation" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending depreciation request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared depreciation" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Asset" } dd { "{heading}" } }
                            div { class: "fin-field", dt { "Period" } dd { "{current.input.input.period_id}" } }
                            div { class: "fin-field", dt { "Entry date" } dd { "{current.input.input.entry_date}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Posting uses the secure reference held for this posting. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Posting…" } else { "Post monthly depreciation" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh asset" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_fixed_depreciate_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this posting, so nothing was posted. Try again resends exactly this posting under the same reference; editing a field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh asset" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Depreciation posted" }
                    p { class: "fin-balance-ok", role: "status", "{fixed_depreciate_notice(&current_receipt.posted, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the asset record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "Depreciation was posted, but the asset could not be re-read ({error_line(error)}). Reopen this asset before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_fixed_depreciate(&current_receipt.posted, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the asset record carries this posting." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this asset before doing anything else with it." }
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

fn FixedDisposalPrepareView(
    port: Arc<dyn FinancePort>,
    detail: FixedAssetDetail,
    done: Callback<()>,
) -> Element {
    if can_prepare_fixed_disposal(&detail, &detail.access) {
        FixedDisposalPrepareForm(port, detail, done)
    } else {
        match fixed_disposal_note(&detail, &detail.access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedDisposalForm {
    input: FixedDisposalPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedDisposalAttempt {
    key: String,
    input: FixedDisposalPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedDisposalReceipt {
    prepared: PreparedFixedDisposal,
    input: FixedDisposalPrepareDraft,
}

fn held_fixed_disposal_uncertain(
    held: Option<&PreparedDisposalForm>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_fixed_disposal_line(held: &PreparedDisposalForm) -> String {
    format!(
        "Result unknown: a disposal for asset {} may already have been prepared. Try again resends exactly this disposal under the same reference, so it cannot prepare twice. Terms are locked until this resolves — reopen the asset, or reload, to see whether it landed before changing anything.",
        held.input.asset_number
    )
}

#[allow(non_snake_case)]
fn FixedDisposalPrepareForm(
    port: Arc<dyn FinancePort>,
    detail: FixedAssetDetail,
    done: Callback<()>,
) -> Element {
    let heading = format!(
        "{} · {}",
        detail.asset.asset_number, detail.asset.name
    );
    let seed_extra: Vec<String> = [
        detail.asset.account_id.clone(),
        detail.asset.depreciation_account_id.clone().unwrap_or_default(),
        detail
            .asset
            .depreciation_expense_account_id
            .clone()
            .unwrap_or_default(),
    ]
    .into_iter()
    .filter(|value| !value.is_empty())
    .collect();
    let first = port.clone();
    let charts_res = use_resource(move || {
        let p = first.clone();
        async move { p.list_charts().await }
    });
    let second = port.clone();
    let periods_res = use_resource(move || {
        let p = second.clone();
        async move { p.list_periods().await }
    });
    let mut chart_sel = use_signal(String::new);
    let chart_sig = chart_sel;
    let third = port.clone();
    let accounts_res = use_resource(move || {
        let p = third.clone();
        async move {
            let want = chart_sig.read().clone();
            if want.is_empty() {
                Ok(Vec::new())
            } else {
                p.list_accounts(&want).await
            }
        }
    });
    use_effect(move || {
        if !chart_sel.read().is_empty() {
            return;
        }
        if let Some(Ok(charts)) = &*charts_res.read() {
            if let Some(first_chart) = charts.first() {
                let id = first_chart.id.clone();
                chart_sel.set(id);
            }
        }
    });
    let mut period_in = use_signal(String::new);
    let mut entry_in = use_signal(String::new);
    let mut proceeds_in = use_signal(|| "0".to_owned());
    let mut proceeds_account_in = use_signal(String::new);
    let mut gain_in = use_signal(String::new);
    let mut loss_in = use_signal(String::new);
    let mut evidence_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedDisposalForm>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<FixedDisposalAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<FixedDisposalReceipt>);
    let prep_disp_port = port.clone();
    let prep_disp_asset = detail.asset.id.clone();
    let prep_disp_res = use_resource(move || {
        let p = prep_disp_port.clone();
        let asset_id = prep_disp_asset.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.prepare_fixed_disposal(&asset_id, &a.input.input, &a.key).await,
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
        let outcome = (*prep_disp_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(prepared_disp) => {
                latched_uncertain.set(false);
                receipt.set(Some(FixedDisposalReceipt {
                    prepared: prepared_disp,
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
    let receipt_asset = detail.asset.id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let receipt_asset = receipt_asset.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(
                    p.get_fixed_asset_detail(&receipt_asset)
                        .await
                        .and_then(|found| {
                            found.ok_or_else(|| {
                                FinanceError::Unavailable(
                                    "the asset was not found on re-read".to_owned(),
                                )
                            })
                        }),
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let retry_charts = Callback::new(move |_: ()| {
        let mut r = charts_res;
        r.restart();
    });
    let retry_periods = Callback::new(move |_: ()| {
        let mut r = periods_res;
        r.restart();
    });
    let retry_accounts = Callback::new(move |_: ()| {
        let mut r = accounts_res;
        r.restart();
    });
    let detail_prepare = detail.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_fixed_disposal_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_fixed_disposal_line(held_item)));
            }
            return;
        }
        match build_fixed_disposal_prepare(
            &detail_prepare,
            &detail_prepare.access,
            &period_in.read().clone(),
            &entry_in.read().clone(),
            &proceeds_in.read().clone(),
            &proceeds_account_in.read().clone(),
            &gain_in.read().clone(),
            &loss_in.read().clone(),
            &evidence_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| fixed_disposal_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedDisposalForm { input, key }));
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
        attempt.set(Some(FixedDisposalAttempt {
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
    let charts_got = charts_res.read();
    let (charts_now, charts_error, charts_waiting): (Vec<ChartRef>, Option<FinanceError>, bool) =
        match view((*charts_got).as_ref()) {
            View::Ready(list) => (list.clone(), None, false),
            View::Fail(error) => (Vec::new(), Some(error.clone()), false),
            View::Wait => (Vec::new(), None, true),
        };
    let periods_got = periods_res.read();
    let (periods_now, periods_error, periods_waiting): (
        Vec<PeriodRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*periods_got).as_ref()) {
        View::Ready(list) => (fixed_open_periods(list), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let accounts_got = accounts_res.read();
    let (accounts_now, accounts_error, accounts_waiting): (
        Vec<AccountRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*accounts_got).as_ref()) {
        View::Ready(list) => (list.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let extra_refs: Vec<&str> = seed_extra.iter().map(String::as_str).collect();
    let account_options = fixed_account_options(&accounts_now, &extra_refs);
    let chart_now = chart_sel.read().clone();
    let period_now = period_in.read().clone();
    let entry_now = entry_in.read().clone();
    let proceeds_now = proceeds_in.read().clone();
    let proceeds_account_now = proceeds_account_in.read().clone();
    let gain_now = gain_in.read().clone();
    let loss_now = loss_in.read().clone();
    let evidence_now = evidence_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_fixed_disposal_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare retirement or disposal" }
            p { class: "fin-muted", "Preparing records a draft disposal for {heading}. Posting it later retires the asset and needs an independent reviewer. The server re-checks accounts, proceeds and dates." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "A disposal was prepared below. Reopen the asset to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-fixed-disposal-chart", "Chart" }
                if charts_waiting {
                    p { class: "fin-muted", "Loading charts…" }
                }
                if let Some(error) = &charts_error {
                    {fail_block(error, retry_charts)}
                }
                if !charts_waiting && charts_error.is_none() && !charts_now.is_empty() {
                    select {
                        id: "fin-fixed-disposal-chart",
                        class: "fin-select",
                        value: "{chart_now}",
                        disabled: busy || locked,
                        onchange: move |event| {
                            chart_sel.set(event.value());
                            proceeds_account_in.set(String::new());
                            gain_in.set(String::new());
                            loss_in.set(String::new());
                            reset_prepared.call(());
                        },
                        for chart in charts_now.clone() {
                            option { key: "{chart.id}", value: "{chart.id}",
                                if chart.name.is_empty() { "{chart.id} ({chart.base_currency})" } else { "{chart.name} ({chart.base_currency})" }
                            }
                        }
                    }
                }
                label { class: "fin-label", r#for: "fin-fixed-disposal-period", "Open accounting period" }
                if periods_waiting {
                    p { class: "fin-muted", "Loading periods…" }
                }
                if let Some(error) = &periods_error {
                    {fail_block(error, retry_periods)}
                }
                if !periods_waiting && periods_error.is_none() {
                    if periods_now.is_empty() {
                        p { class: "fin-muted", "No open period is available in this workspace." }
                    } else {
                        select { id: "fin-fixed-disposal-period", class: "fin-select", value: "{period_now}", disabled: busy || locked,
                            onchange: move |event| { period_in.set(event.value()); reset_prepared.call(()); },
                            option { value: "", "Choose a period" }
                            for period in periods_now.clone() {
                                option { key: "{period.id}", value: "{period.id}", "{period.name} · {period.start_date} to {period.end_date}" }
                            }
                        }
                    }
                }
                label { class: "fin-label", r#for: "fin-fixed-disposal-entry", "Entry date" }
                input { id: "fin-fixed-disposal-entry", class: "fin-input", value: "{entry_now}", disabled: busy || locked, oninput: move |event| { entry_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-fixed-disposal-proceeds", "Disposal proceeds" }
                input { id: "fin-fixed-disposal-proceeds", class: "fin-input", value: "{proceeds_now}", disabled: busy || locked, oninput: move |event| { proceeds_in.set(event.value()); reset_prepared.call(()); } }
                if accounts_waiting {
                    p { class: "fin-muted", "Loading accounts…" }
                }
                if let Some(error) = &accounts_error {
                    {fail_block(error, retry_accounts)}
                }
                if !accounts_waiting && accounts_error.is_none() {
                    label { class: "fin-label", r#for: "fin-fixed-disposal-proceeds-account", "Proceeds account (needed when proceeds are positive)" }
                    select { id: "fin-fixed-disposal-proceeds-account", class: "fin-select", value: "{proceeds_account_now}", disabled: busy || locked,
                        onchange: move |event| { proceeds_account_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "No proceeds account" }
                        for (value, label) in account_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                    label { class: "fin-label", r#for: "fin-fixed-disposal-gain", "Gain account" }
                    select { id: "fin-fixed-disposal-gain", class: "fin-select", value: "{gain_now}", disabled: busy || locked,
                        onchange: move |event| { gain_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Choose an account" }
                        for (value, label) in account_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                    label { class: "fin-label", r#for: "fin-fixed-disposal-loss", "Loss account" }
                    select { id: "fin-fixed-disposal-loss", class: "fin-select", value: "{loss_now}", disabled: busy || locked,
                        onchange: move |event| { loss_in.set(event.value()); reset_prepared.call(()); },
                        option { value: "", "Choose an account" }
                        for (value, label) in account_options.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                label { class: "fin-label", r#for: "fin-fixed-disposal-evidence", "Condition and disposal evidence" }
                input { id: "fin-fixed-disposal-evidence", class: "fin-input", value: "{evidence_now}", disabled: busy || locked, oninput: move |event| { evidence_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare disposal" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending disposal request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared disposal" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Asset" } dd { "{heading}" } }
                            div { class: "fin-field", dt { "Period" } dd { "{current.input.input.period_id}" } }
                            div { class: "fin-field", dt { "Entry date" } dd { "{current.input.input.entry_date}" } }
                            div { class: "fin-field", dt { "Proceeds" } dd { "{current.input.input.proceeds}" } }
                            div { class: "fin-field", dt { "Gain account" } dd { "{current.input.input.gain_account_id}" } }
                            div { class: "fin-field", dt { "Loss account" } dd { "{current.input.input.loss_account_id}" } }
                            div { class: "fin-field", dt { "Evidence" } dd { "{current.input.input.evidence_ref}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this disposal. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare reviewed disposal" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh asset" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_fixed_disposal_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this disposal, so nothing was prepared. Try again resends exactly this disposal under the same reference; editing a field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh asset" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Disposal prepared" }
                    p { class: "fin-balance-ok", role: "status", "{fixed_disposal_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the asset record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The disposal was prepared, but the asset could not be re-read ({error_line(error)}). Reopen this asset before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_fixed_disposal_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the asset record carries this disposal." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this asset before doing anything else with it." }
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

fn FixedDisposalDecideView(
    port: Arc<dyn FinancePort>,
    detail: FixedAssetDetail,
    disposal: FixedAssetDisposal,
    done: Callback<()>,
) -> Element {
    let can_post = can_decide_fixed_disposal(
        &disposal,
        &detail.access,
        detail.viewer_id.as_deref(),
        true,
    );
    let can_cancel = can_decide_fixed_disposal(
        &disposal,
        &detail.access,
        detail.viewer_id.as_deref(),
        false,
    );
    if can_post || can_cancel {
        FixedDisposalDecideForm(port, detail, disposal, done)
    } else {
        let post_note = fixed_disposal_decide_note(
            &disposal,
            &detail.access,
            detail.viewer_id.as_deref(),
            true,
        );
        let cancel_note = fixed_disposal_decide_note(
            &disposal,
            &detail.access,
            detail.viewer_id.as_deref(),
            false,
        );
        rsx! {
            div { class: "fin-void",
                if let Some(note) = &post_note {
                    p { class: "fin-muted", "{note}" }
                }
                if let Some(note) = &cancel_note {
                    p { class: "fin-muted", "{note}" }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedFixedDisposalDecision {
    input: FixedDisposalDecisionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedDisposalDecisionAttempt {
    key: String,
    input: FixedDisposalDecisionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedDisposalDecisionReceipt {
    decided: DecidedFixedDisposal,
    input: FixedDisposalDecisionDraft,
}

fn held_fixed_disposal_decision_uncertain(
    held: Option<&PreparedFixedDisposalDecision>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_fixed_disposal_decision_line(
    held: &PreparedFixedDisposalDecision,
) -> String {
    format!(
        "Result unknown: this disposal decision for asset {} may already have landed. Try again resends exactly this decision under the same reference, so it cannot decide twice. Terms are locked until this resolves — reopen the asset, or reload, to see whether it landed before changing anything.",
        held.input.asset_number
    )
}

#[allow(non_snake_case)]
fn FixedDisposalDecideForm(
    port: Arc<dyn FinancePort>,
    detail: FixedAssetDetail,
    disposal: FixedAssetDisposal,
    done: Callback<()>,
) -> Element {
    let disposal_id = disposal.id.clone();
    let reason_id = format!("fin-fixed-disposal-decide-{}-reason", disposal.id);
    let version = disposal.version;
    let can_post = can_decide_fixed_disposal(
        &disposal,
        &detail.access,
        detail.viewer_id.as_deref(),
        true,
    );
    let can_cancel = can_decide_fixed_disposal(
        &disposal,
        &detail.access,
        detail.viewer_id.as_deref(),
        false,
    );
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedFixedDisposalDecision>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<FixedDisposalDecisionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<FixedDisposalDecisionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_fixed_disposal(
                        &a.input.disposal_id,
                        a.input.post,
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
                receipt.set(Some(FixedDisposalDecisionReceipt {
                    decided,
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
    let receipt_asset = detail.asset.id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let receipt_asset = receipt_asset.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(
                    p.get_fixed_asset_detail(&receipt_asset)
                        .await
                        .and_then(|found| {
                            found.ok_or_else(|| {
                                FinanceError::Unavailable(
                                    "the asset was not found on re-read".to_owned(),
                                )
                            })
                        }),
                ),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let detail_prepare = detail.clone();
    let disposal_prepare = disposal.clone();
    let prepare_cb = Callback::new(move |post: bool| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_fixed_disposal_decision_uncertain(held.as_ref(), failed_now.as_ref())
            || *latched_uncertain.read()
        {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_fixed_disposal_decision_line(held_item)));
            }
            return;
        }
        match build_fixed_disposal_decision(
            &detail_prepare,
            &disposal_prepare,
            &detail_prepare.access,
            detail_prepare.viewer_id.as_deref(),
            post,
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| fixed_disposal_decision_key(post, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedFixedDisposalDecision { input, key }));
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
        attempt.set(Some(FixedDisposalDecisionAttempt {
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
        || held_fixed_disposal_decision_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Record disposal decision" }
            p { class: "fin-muted", "This decision applies to the prepared disposal (version {version}). Posting retires the asset and needs finance.approve from a reviewer other than the preparer; cancelling needs finance.write. The server re-checks both." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This disposal was decided below. Reopen the asset to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "{reason_id}", "Review reason" }
                input { id: "{reason_id}", class: "fin-input", value: "{reason_now}", disabled: busy || locked, oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        if can_post {
                            button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(true), "Prepare posting" }
                        }
                        if can_cancel {
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call(false), "Prepare cancellation" }
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending disposal decision…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Decision" } dd { if current.input.post { "Post disposal and retire asset" } else { "Cancel disposal preparation" } } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Deciding uses the secure reference held for this prepared decision. Editing the reason discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Recording…" } else if current.input.post { "Post disposal" } else { "Cancel disposal" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh asset" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_fixed_disposal_decision_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the disposal is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh asset" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Disposal decision confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{fixed_disposal_decision_notice(&current_receipt.decided, &current_receipt.input)}" }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the asset record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The disposal was decided, but the asset could not be re-read ({error_line(error)}). Reopen this asset before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_fixed_disposal_decision(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the asset record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this asset before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                    p { class: "fin-muted", "Disposal {disposal_id} decided." }
                }
            }
        }
    }
}

#[cfg(test)]
mod fixed_asset_record_section_tests {
    use std::sync::{Arc, Mutex};

    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations, VirtualDom};
    use dioxus::prelude::{Element, Props};

    use super::*;
    use crate::port::{Invoice, InvoicePage, Journal, JournalPage};

    struct SectionFake {
        seen: Arc<Mutex<Vec<String>>>,
        denied: bool,
    }

    impl FinancePort for SectionFake {
        fn list_invoices<'a>(&'a self, _cursor: Option<&'a str>) -> crate::port::Fut<'a, InvoicePage> {
            Box::pin(async move {
                Ok(InvoicePage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_invoice<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Invoice>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_journals<'a>(&'a self, _cursor: Option<&'a str>) -> crate::port::Fut<'a, JournalPage> {
            Box::pin(async move {
                Ok(JournalPage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_journal<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Journal>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_fixed_asset_detail<'a>(
            &'a self,
            id: &'a str,
        ) -> crate::port::Fut<'a, Option<FixedAssetDetail>> {
            self.seen
                .lock()
                .expect("seen lock")
                .push(id.to_owned());
            let denied = self.denied;
            Box::pin(async move {
                if denied {
                    Err(FinanceError::Forbidden(
                        "Fixed assets are denied for this holding".to_owned(),
                    ))
                } else {
                    Ok(None)
                }
            })
        }
    }

    #[derive(Clone)]
    struct TestPort(Arc<dyn FinancePort>);

    impl PartialEq for TestPort {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct SectionProps {
        port: TestPort,
        section: Option<String>,
        pane: bool,
    }

    fn root(props: SectionProps) -> Element {
        if props.pane {
            FixedAssetRecordPaneSection(
                props.port.0.clone(),
                "acme".to_owned(),
                "asset-1".to_owned(),
                props.section,
            )
        } else {
            FixedAssetRecordSection(
                props.port.0.clone(),
                "acme".to_owned(),
                "asset-1".to_owned(),
                props.section,
            )
        }
    }

    fn collect_texts(texts: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    texts.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => texts.push(value.clone()),
                _ => {}
            }
        }
    }

    fn render_section(
        denied: bool,
        section: Option<String>,
        pane: bool,
    ) -> (Vec<String>, Vec<String>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port: Arc<dyn FinancePort> = Arc::new(SectionFake {
            seen: seen.clone(),
            denied,
        });
        let mut dom = VirtualDom::new_with_props(
            root,
            SectionProps {
                port: TestPort(port),
                section,
                pane,
            },
        );
        let mut texts = Vec::new();
        collect_texts(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect_texts(&mut texts, &mutations);
            if done {
                break;
            }
        }
        (texts, seen.lock().expect("seen lock").clone())
    }

    fn has(texts: &[String], want: &str) -> bool {
        texts.iter().any(|text| text.contains(want))
    }

    #[test]
    fn fixed_asset_bogus_section_denies_without_load() {
        for pane in [false, true] {
            let (texts, seen) = render_section(false, Some("history".to_owned()), pane);
            assert!(has(&texts, "Fixed asset not found"), "{texts:?}");
            assert!(seen.is_empty(), "{seen:?}");
        }
    }

    #[test]
    fn fixed_asset_overview_section_loads_record() {
        for section in [None, Some("overview".to_owned())] {
            let (texts, seen) = render_section(false, section, false);
            assert_eq!(seen, vec!["asset-1".to_owned()]);
            assert!(has(&texts, "Fixed asset not found"), "{texts:?}");
        }
    }

    #[test]
    fn fixed_asset_overview_section_surfaces_forbidden() {
        let (texts, seen) = render_section(true, Some("overview".to_owned()), true);
        assert_eq!(seen, vec!["asset-1".to_owned()]);
        assert!(
            has(&texts, "Fixed assets are denied for this holding"),
            "{texts:?}"
        );
    }
}
