use std::collections::{BTreeMap, HashMap};

use std::sync::Arc;

use dioxus::prelude::*;

use crate::AssetsPort;

use crate::port::{decimal_minor_exact, valid_date, valid_money, valid_rate_quote};

use crate::port::{AccountOption, AssetDetailView, AssetsError, ChartOption, FinancialAccountRequest, FinancialAsset, FinancialAssetOutcome, FinancialCancelOutcome, FinancialChartRequest, FinancialCreateRequest, FinancialDecideOutcome, FinancialDecideRequest, FinancialDecisionRequest, FinancialDepreciateOutcome, FinancialDepreciateRequest, FinancialDepreciation, FinancialDetailView, FinancialDisposal, FinancialDisposalRequest, FinancialEditRequest, FinancialEvent, FinancialLink, FinancialPage, FinancialPeriodRequest, FinancialPrepareOutcome, FinancialPrerequisites, FinancialRateRequest, FinancialRecognizeOutcome, FinancialRecognizeRequest, LIST_PAGE_SIZE, PeriodOption, RateOption};

use crate::shared::{AssignPort, CSS, FINANCIAL_SIGN_IN_TEXT, Row, View, distinct_texts, error_line, fail_block_as, has_next_page, head, join_bits, journal_href, kept_pick, linked_register_rows, minor_decimal, money, next_shown, pick_after_detail, port_scope, record_heading, record_unavailable, record_unavailable_block, register_href, register_prompt_trusted, retry_after_reject, rows_view, selected_detail, shown_count, view, work_reason_error};

pub fn financial_error_line(error: &AssetsError) -> String {
    match error {
        AssetsError::Unauthorized => FINANCIAL_SIGN_IN_TEXT.to_owned(),
        _ => error_line(error),
    }
}

pub fn financial_pick_after_detail(
    picked: &Option<String>,
    detail: Option<&Result<Option<FinancialDetailView>, AssetsError>>,
) -> Option<String> {
    pick_after_detail(picked, detail)
}

pub fn selected_financial_detail<'a>(
    picked: &Option<String>,
    detail: Option<&'a Result<Option<FinancialDetailView>, AssetsError>>,
) -> Option<&'a FinancialDetailView> {
    selected_detail(picked, detail, |view| view.detail.id.as_str())
}

pub fn finance_asset_href(holding_slug: &str, asset_id: &str) -> Option<String> {
    let slug = holding_slug.trim();
    if slug.is_empty()
        || slug.len() > 180
        || !slug
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    let id = asset_id.trim();
    if id.is_empty()
        || matches!(id, "." | "..")
        || id.len() > 180
        || !id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
    {
        return None;
    }
    Some(format!("/holdings/{slug}/services/assets/accounting/{id}"))
}

pub fn finance_card_visible(view: &AssetDetailView) -> bool {
    view.linked_finance.is_some()
}

fn financial_fail_block(error: &AssetsError, retry: Callback<()>) -> Element {
    fail_block_as(error, retry, FINANCIAL_SIGN_IN_TEXT)
}

pub fn financial_row(asset: &FinancialAsset) -> Row {
    Row {
        id: asset.id.clone(),
        title: join_bits(&[&asset.asset_number, &asset.name]),
        sub: join_bits(&[&asset.status, &asset.currency]),
        amount: money(asset.book_value_minor, &asset.currency),
    }
}

pub fn financial_rows(page: &FinancialPage) -> Vec<Row> {
    if !page.available {
        return Vec::new();
    }
    page.items.iter().map(financial_row).collect()
}

pub fn financial_matches(asset: &FinancialAsset, term: &str, status: &str) -> bool {
    let want = term.trim().to_lowercase();
    let found = want.is_empty()
        || [
            asset.asset_number.as_str(),
            asset.name.as_str(),
            asset.status.as_str(),
            asset.currency.as_str(),
        ]
        .iter()
        .any(|text| text.to_lowercase().contains(&want));
    found && (status.trim().is_empty() || asset.status.trim() == status.trim())
}

pub fn matching_financial<'a>(
    page: &'a FinancialPage,
    term: &str,
    status: &str,
) -> Vec<&'a FinancialAsset> {
    if !page.available {
        return Vec::new();
    }
    page.items
        .iter()
        .filter(|asset| financial_matches(asset, term, status))
        .collect()
}

pub fn financial_statuses(page: &FinancialPage) -> Vec<String> {
    if !page.available {
        return Vec::new();
    }
    distinct_texts(
        &page
            .items
            .iter()
            .map(|asset| asset.status.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn financial_page_rows_filtered(
    page: &FinancialPage,
    term: &str,
    status: &str,
    shown: usize,
) -> Vec<Row> {
    let all: Vec<Row> = matching_financial(page, term, status)
        .iter()
        .map(|asset| financial_row(*asset))
        .collect();
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn financial_create_blocker(page: &FinancialPage) -> Option<String> {
    if !page.available {
        return Some(
            page.unavailable_reason
                .clone()
                .unwrap_or_else(|| "Financial assets are unavailable right now.".to_owned()),
        );
    }
    if !page.can_create {
        return Some(
            "You don't have permission to prepare financial assets in this workspace.".to_owned(),
        );
    }
    None
}

fn missing_account(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(|text| text.trim().is_empty())
}

fn depreciate_basis(view: &FinancialDetailView) -> Option<i64> {
    let detail = &view.detail;
    if detail.status != "in_service"
        || missing_account(&detail.activation_journal_id)
        || missing_account(&detail.depreciation_account_id)
        || missing_account(&detail.depreciation_expense_account_id)
        || view.disposals.iter().any(|disposal| disposal.status == "draft")
        || view.depreciations.len() as i64 >= detail.useful_life_months
        || detail.version < 1
    {
        return None;
    }
    Some(detail.version)
}

fn depreciate_blocker_text(view: &FinancialDetailView) -> String {
    let detail = &view.detail;
    if detail.status != "in_service" || missing_account(&detail.activation_journal_id) {
        "Only a recognised in-service asset can post depreciation here. Recognise the acquisition first."
            .to_owned()
    } else if view.disposals.iter().any(|disposal| disposal.status == "draft") {
        "Decide the prepared disposal before posting more depreciation.".to_owned()
    } else if view.depreciations.len() as i64 >= detail.useful_life_months {
        "The scheduled depreciation for this asset is complete.".to_owned()
    } else if missing_account(&detail.depreciation_account_id)
        || missing_account(&detail.depreciation_expense_account_id)
    {
        "Configure both the accumulated depreciation and depreciation expense accounts before posting depreciation."
            .to_owned()
    } else {
        "Refresh the asset, then post depreciation again.".to_owned()
    }
}

pub fn financial_action_blocker(view: &FinancialDetailView, action: &str) -> Option<String> {
    let detail = &view.detail;
    match action {
        "edit" if detail.can_edit => None,
        "edit" => {
            Some("Only a preparer with Finance write permission can edit this draft.".to_owned())
        }
        "cancel" if detail.can_cancel => None,
        "cancel" => Some("This financial asset can no longer be cancelled.".to_owned()),
        "recognize" if detail.can_recognize => None,
        "recognize" => Some(
            "Only a different authorised Finance approver can recognise this draft.".to_owned(),
        ),
        "prepare-disposal" if detail.can_prepare_disposal => None,
        "prepare-disposal" => Some(
            "Only an in-service recognised asset without a draft disposal can take a new disposal."
                .to_owned(),
        ),
        "depreciate" if depreciate_basis(view).is_some() => None,
        "depreciate" => Some(depreciate_blocker_text(view)),
        _ => Some("That action is not available for this financial asset.".to_owned()),
    }
}

pub fn disposal_blocker(disposal: &FinancialDisposal, action: &str) -> Option<String> {
    match action {
        "post" if disposal.can_post => None,
        "post" => {
            Some("Only a different authorised Finance approver can post this disposal.".to_owned())
        }
        "cancel" if disposal.can_cancel => None,
        "cancel" => Some("This disposal can no longer be cancelled.".to_owned()),
        _ => Some("That action is not available for this disposal.".to_owned()),
    }
}

pub fn disposal_stale_blocker(
    disposal: &FinancialDisposal,
    held: Option<&(String, bool, FinancialDecideRequest)>,
    done_version: Option<i64>,
) -> Option<String> {
    let held = held?;
    if let Some(done) = done_version {
        if disposal.version > done {
            return Some(format!(
                "This disposal changed since this decision was recorded (version {done}). Reload the record to review the current disposal."
            ));
        }
        return None;
    }
    if held.0 != disposal.id
        || held.2.asset_version != disposal.asset_version
        || held.2.expected_version != disposal.version
    {
        return Some(format!(
            "This disposal changed since you prepared this decision (version {}). Refresh the record to start again.",
            held.2.expected_version
        ));
    }
    None
}

pub fn prerequisites_blocker(prerequisites: &FinancialPrerequisites) -> Option<String> {
    if !prerequisites.available {
        return Some(
            prerequisites
                .unavailable_reason
                .clone()
                .unwrap_or_else(|| "Posting setup is unavailable right now.".to_owned()),
        );
    }
    None
}

pub fn chart_row(chart: &ChartOption) -> Row {
    Row {
        id: chart.id.clone(),
        title: join_bits(&[&chart.name, &chart.base_currency]),
        sub: "Chart".to_owned(),
        amount: String::new(),
    }
}

pub fn account_row(account: &AccountOption) -> Row {
    Row {
        id: account.id.clone(),
        title: join_bits(&[&account.code, &account.name]),
        sub: join_bits(&[
            &account.category,
            account.control_kind.as_deref().unwrap_or(""),
        ]),
        amount: account.currency.clone().unwrap_or_default(),
    }
}

pub fn period_row(period: &PeriodOption) -> Row {
    Row {
        id: period.id.clone(),
        title: join_bits(&[&period.name, &period.state]),
        sub: join_bits(&[&period.start_date, &period.end_date]),
        amount: String::new(),
    }
}

pub fn rate_row(rate: &RateOption) -> Row {
    Row {
        id: rate.id.clone(),
        title: join_bits(&[&rate.currency, &rate.effective_date]),
        sub: rate.currency_per_usd.clone(),
        amount: String::new(),
    }
}

fn disposal_sub(disposal: &FinancialDisposal, period_bit: &str, proceeds_bit: &str) -> String {
    let evidence = disposal.evidence_ref.as_deref().unwrap_or("").trim();
    let prepared_by = disposal
        .created_by
        .as_deref()
        .map(|value| format!("Prepared by {value}"))
        .unwrap_or_default();
    let decided_by = disposal
        .decided_by
        .as_deref()
        .map(|value| format!("Decided by {value}"))
        .unwrap_or_default();
    let journal = disposal
        .journal_id
        .as_deref()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(|value| format!("Journal {value}"))
        .unwrap_or_default();
    join_bits(&[
        period_bit,
        evidence,
        proceeds_bit,
        &prepared_by,
        &decided_by,
        &journal,
    ])
}

pub fn disposal_record_text(view: &FinancialDetailView, disposal: &FinancialDisposal) -> String {
    let period_bit = disposal
        .period_id
        .as_deref()
        .map(|id| {
            let label = view
                .periods
                .iter()
                .chain(view.prerequisites.periods.iter())
                .find(|period| period.id == id)
                .map(|period| period.name.as_str())
                .unwrap_or(id);
            format!("Period {label}")
        })
        .unwrap_or_default();
    let proceeds_bit = disposal
        .proceeds_account_id
        .as_deref()
        .map(|id| {
            let label = view
                .accounts
                .iter()
                .chain(view.prerequisites.accounts.iter())
                .find(|account| account.id == id)
                .map(|account| join_bits(&[&account.code, &account.name]))
                .filter(|label| !label.is_empty())
                .unwrap_or_else(|| id.to_owned());
            format!("Proceeds account {label}")
        })
        .unwrap_or_default();
    disposal_sub(disposal, &period_bit, &proceeds_bit)
}

pub fn disposal_rows(view: &FinancialDetailView) -> Vec<Row> {
    view.disposals
        .iter()
        .map(|disposal| Row {
            id: disposal.id.clone(),
            title: join_bits(&[&disposal.status, &disposal.entry_date]),
            sub: disposal_record_text(view, disposal),
            amount: money(disposal.proceeds_minor, &view.detail.currency),
        })
        .collect()
}

pub fn disposal_row(disposal: &FinancialDisposal) -> Row {
    let period_bit = disposal
        .period_id
        .as_deref()
        .map(|id| format!("Period {id}"))
        .unwrap_or_default();
    let proceeds_bit = disposal
        .proceeds_account_id
        .as_deref()
        .map(|value| format!("Proceeds account {value}"))
        .unwrap_or_default();
    Row {
        id: disposal.id.clone(),
        title: join_bits(&[&disposal.status, &disposal.entry_date]),
        sub: disposal_sub(disposal, &period_bit, &proceeds_bit),
        amount: money(disposal.proceeds_minor, ""),
    }
}

pub fn disposal_journal_receipt(done: &FinancialDecideOutcome) -> String {
    let primary = done
        .journal_id
        .as_deref()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty());
    let mut bits: Vec<String> = Vec::new();
    if let Some(journal) = primary {
        bits.push(format!("Journal {journal}"));
    }
    let mut secondary: Vec<String> = Vec::new();
    for value in &done.secondary_journal_ids {
        let journal = value.trim();
        if !journal.is_empty()
            && Some(journal) != primary
            && !secondary.iter().any(|id| id == journal)
        {
            secondary.push(journal.to_owned());
        }
    }
    if !secondary.is_empty() {
        bits.push(format!("Secondary journals {}", secondary.join(", ")));
    }
    let parts: Vec<&str> = bits.iter().map(String::as_str).collect();
    join_bits(&parts)
}

pub fn depreciation_row(depreciation: &FinancialDepreciation) -> Row {
    Row {
        id: depreciation.id.clone(),
        title: join_bits(&[&depreciation.month, &depreciation.journal_id]),
        sub: depreciation.entry_date.clone(),
        amount: money(depreciation.amount_minor, ""),
    }
}

pub fn financial_event_row(event: &FinancialEvent) -> Row {
    Row {
        id: event.id.clone(),
        title: event.action.clone(),
        sub: String::new(),
        amount: format!("v{}", event.asset_version),
    }
}

pub fn financial_link_row(link: &FinancialLink) -> Row {
    Row {
        id: link.id.clone(),
        title: join_bits(&[&link.code, &link.name]),
        sub: link.status.clone(),
        amount: format!("v{}", link.version),
    }
}

pub fn financial_journal_links(holding_slug: &str, view: &FinancialDetailView) -> Vec<Row> {
    let mut links = Vec::new();
    let mut push = |id: String, title: &str, journal: &str| {
        if let Some(href) = journal_href(holding_slug, journal) {
            links.push(Row {
                id,
                title: title.to_owned(),
                sub: journal.trim().to_owned(),
                amount: href,
            });
        }
    };
    if let Some(journal) = view.detail.activation_journal_id.as_deref() {
        push(
            "activation".to_owned(),
            "Acquisition journal evidence",
            journal,
        );
    }
    for disposal in &view.disposals {
        if let Some(journal) = disposal.journal_id.as_deref() {
            push(
                format!("disposal-{}", disposal.id),
                "Disposal journal evidence",
                journal,
            );
        }
    }
    for depreciation in &view.depreciations {
        push(
            format!("depreciation-{}", depreciation.id),
            "Journal evidence",
            &depreciation.journal_id,
        );
    }
    links
}

pub fn financial_setup_blocker(
    prerequisites: &FinancialPrerequisites,
    kind: &str,
) -> Option<String> {
    if !prerequisites.available {
        return Some(
            prerequisites
                .unavailable_reason
                .clone()
                .unwrap_or_else(|| "Posting setup is unavailable right now.".to_owned()),
        );
    }
    let allowed = match kind {
        "charts" => prerequisites.can_create_chart,
        "accounts" => prerequisites.can_create_account,
        "periods" => prerequisites.can_create_period,
        "rates" => prerequisites.can_confirm_rate,
        _ => return Some("That setup is not available.".to_owned()),
    };
    if allowed {
        None
    } else {
        Some(format!(
            "You don't have permission to set up {kind} in this workspace."
        ))
    }
}

pub fn financial_action_label(action: &str) -> &'static str {
    match action {
        "edit" => "Edit draft",
        "cancel" => "Cancel draft",
        "recognize" => "Recognise acquisition",
        "depreciate" => "Post depreciation",
        _ => "Prepare disposal",
    }
}

pub fn financial_decision_label(post: bool) -> &'static str {
    if post {
        "Post disposal"
    } else {
        "Cancel disposal"
    }
}

pub fn financial_setup_label(kind: &str) -> &'static str {
    match kind {
        "charts" => "Create a chart",
        "accounts" => "Add an account",
        "periods" => "Create a period",
        "rates" => "Confirm a rate",
        _ => "Record setup",
    }
}

pub fn financial_open_periods<'a>(periods: &'a [PeriodOption]) -> Vec<&'a PeriodOption> {
    periods
        .iter()
        .filter(|period| period.state == "open")
        .collect()
}

pub fn financial_account_options<'a>(
    accounts: &'a [AccountOption],
    chart_id: &str,
    categories: &[&str],
) -> Vec<&'a AccountOption> {
    let chart_id = chart_id.trim();
    accounts
        .iter()
        .filter(|account| {
            (chart_id.is_empty() || account.chart_id == chart_id)
                && categories.contains(&account.category.as_str())
        })
        .collect()
}

pub fn financial_account_label(account: &AccountOption) -> String {
    join_bits(&[
        &account.code,
        &account.name,
        account.currency.as_deref().unwrap_or(""),
    ])
}

#[allow(clippy::too_many_arguments)]
pub fn financial_asset_input_error(
    asset_number: &str,
    name: &str,
    currency: &str,
    cost: &str,
    residual: &str,
    useful_life: &str,
    in_service_date: &str,
    account_id: &str,
    depreciation_account_id: &str,
    depreciation_expense_account_id: &str,
) -> Option<&'static str> {
    if !(1..=64).contains(&asset_number.trim().chars().count()) {
        Some("Enter an asset number between 1 and 64 characters.")
    } else if !(1..=200).contains(&name.trim().chars().count()) {
        Some("Enter a name between 1 and 200 characters.")
    } else if account_id.trim().is_empty() {
        Some("Choose an acquisition account.")
    } else if depreciation_account_id.trim().is_empty() {
        Some("Choose a depreciation account.")
    } else if depreciation_expense_account_id.trim().is_empty() {
        Some("Choose a depreciation expense account.")
    } else if currency.trim().chars().count() != 3 {
        Some("Enter a three-letter currency code.")
    } else if !valid_money(cost.trim()) || !valid_money(residual.trim()) {
        Some("Enter decimal money amounts.")
    } else if decimal_minor_exact(cost.trim()).is_none()
        || decimal_minor_exact(residual.trim()).is_none()
    {
        Some("Enter cost and residual with at most two decimal places.")
    } else if decimal_minor_exact(cost.trim()).is_some_and(|minor| minor < 0)
        || decimal_minor_exact(residual.trim()).is_some_and(|minor| minor < 0)
    {
        Some("Enter cost and residual of zero or more.")
    } else if decimal_minor_exact(residual.trim()).is_some_and(|residual_minor| {
        decimal_minor_exact(cost.trim()).is_some_and(|cost_minor| residual_minor > cost_minor)
    }) {
        Some("Enter a residual no greater than the cost.")
    } else if useful_life
        .trim()
        .parse::<i64>()
        .map_or(true, |months| !(1..=1200).contains(&months))
    {
        Some("Enter a useful life between 1 and 1200 months.")
    } else if !valid_date(in_service_date.trim()) {
        Some("Enter a valid in-service date.")
    } else {
        None
    }
}

pub fn financial_recognize_input_error(
    view: &FinancialDetailView,
    period_id: &str,
    entry_date: &str,
    offset_account_id: &str,
    evidence_ref: &str,
    dimensions: &BTreeMap<String, String>,
) -> Option<&'static str> {
    if period_id.trim().is_empty() {
        Some("Choose an open period.")
    } else if !valid_date(entry_date.trim()) {
        Some("Enter a valid entry date.")
    } else if offset_account_id.trim().is_empty() {
        Some("Choose an offset account.")
    } else if !(3..=2000).contains(&evidence_ref.trim().chars().count()) {
        Some("Enter evidence between 3 and 2000 characters.")
    } else if view.dimensions.iter().any(|dimension| {
        dimension.required
            && dimensions
                .get(&dimension.code)
                .is_none_or(|value| value.trim().is_empty())
    }) {
        Some("Choose a value for every required dimension.")
    } else if dimensions
        .iter()
        .any(|(key, value)| key.chars().count() > 80 || value.chars().count() > 160)
    {
        Some("Dimension values are too long.")
    } else {
        None
    }
}

pub fn financial_month_ordinal(date: &str) -> Option<i64> {
    if !valid_date(date) {
        return None;
    }
    let year: i64 = date[..4].parse().ok()?;
    let month: i64 = date[5..7].parse().ok()?;
    Some(year * 12 + month - 1)
}

pub fn financial_next_month(view: &FinancialDetailView) -> Option<String> {
    let ordinal =
        financial_month_ordinal(&view.detail.in_service_date)? + view.depreciations.len() as i64;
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

pub fn financial_depreciate_input_error(
    view: &FinancialDetailView,
    period_id: &str,
    entry_date: &str,
    dimensions: &BTreeMap<String, String>,
) -> Option<&'static str> {
    let sequence_off = financial_month_ordinal(entry_date.trim()).is_some_and(|entry| {
        financial_month_ordinal(&view.detail.in_service_date).is_some_and(|service| {
            entry != service + view.depreciations.len() as i64
                || entry_date.trim() < view.detail.in_service_date.as_str()
        })
    });
    if period_id.trim().is_empty() {
        Some("Choose an open period.")
    } else if !valid_date(entry_date.trim()) {
        Some("Enter a valid entry date.")
    } else if sequence_off {
        Some(
            "Post each in-service calendar month once, in sequence. The next entry month follows the retained depreciation history.",
        )
    } else if view.dimensions.iter().any(|dimension| {
        dimension.required
            && dimensions
                .get(&dimension.code)
                .is_none_or(|value| value.trim().is_empty())
    }) {
        Some("Choose a value for every required dimension.")
    } else if dimensions
        .iter()
        .any(|(key, value)| key.chars().count() > 80 || value.chars().count() > 160)
    {
        Some("Dimension values are too long.")
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
pub fn financial_disposal_input_error(
    period_id: &str,
    entry_date: &str,
    proceeds: &str,
    proceeds_account_id: &str,
    gain_account_id: &str,
    loss_account_id: &str,
    evidence_ref: &str,
) -> Option<&'static str> {
    let proceeds = proceeds.trim();
    if period_id.trim().is_empty() {
        Some("Choose an open period.")
    } else if !valid_date(entry_date.trim()) {
        Some("Enter a valid entry date.")
    } else if !valid_money(proceeds) {
        Some("Enter decimal money amounts.")
    } else if decimal_minor_exact(proceeds).is_none() {
        Some("Enter proceeds with at most two decimal places.")
    } else if decimal_minor_exact(proceeds).is_some_and(|minor| minor < 0) {
        Some("Enter disposal proceeds of zero or more.")
    } else if decimal_minor_exact(proceeds).is_some_and(|minor| minor > 0)
        && proceeds_account_id.trim().is_empty()
    {
        Some("Choose a proceeds account for positive proceeds.")
    } else if gain_account_id.trim().is_empty() {
        Some("Choose a gain account.")
    } else if loss_account_id.trim().is_empty() {
        Some("Choose a loss account.")
    } else if !(3..=2000).contains(&evidence_ref.trim().chars().count()) {
        Some("Enter evidence between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn financial_chart_input_error(
    name: &str,
    base_currency: &str,
    accounting_basis: &str,
) -> Option<&'static str> {
    if !(1..=160).contains(&name.trim().chars().count()) {
        Some("Enter a chart name between 1 and 160 characters.")
    } else if base_currency.trim().chars().count() != 3 {
        Some("Enter a three-letter currency code.")
    } else if accounting_basis.trim().chars().count() > 40 {
        Some("Enter an accounting basis of at most 40 characters.")
    } else {
        None
    }
}

pub fn financial_account_input_error(
    chart_id: &str,
    code: &str,
    name: &str,
    category: &str,
    currency: &str,
    control_kind: &str,
) -> Option<&'static str> {
    if chart_id.trim().is_empty() {
        Some("Choose a chart.")
    } else if !(1..=40).contains(&code.trim().chars().count()) {
        Some("Enter an account code between 1 and 40 characters.")
    } else if !(1..=160).contains(&name.trim().chars().count()) {
        Some("Enter an account name between 1 and 160 characters.")
    } else if !matches!(
        category,
        "asset" | "liability" | "equity" | "revenue" | "expense" | "other_income" | "other_expense"
    ) {
        Some("Choose an account category.")
    } else if !currency.trim().is_empty() && currency.trim().chars().count() != 3 {
        Some("Enter a three-letter currency code.")
    } else if !matches!(
        control_kind.trim(),
        "none" | "receivable" | "payable" | "bank"
    ) {
        Some("Choose a control role.")
    } else {
        None
    }
}

pub fn financial_period_input_error(
    name: &str,
    start_date: &str,
    end_date: &str,
) -> Option<&'static str> {
    if !(1..=100).contains(&name.trim().chars().count()) {
        Some("Enter a period name between 1 and 100 characters.")
    } else if !valid_date(start_date.trim()) || !valid_date(end_date.trim()) {
        Some("Enter valid period dates.")
    } else if end_date.trim() < start_date.trim() {
        Some("Period end must be on or after its start.")
    } else {
        None
    }
}

pub fn financial_rate_input_error(
    currency: &str,
    effective_date: &str,
    currency_per_usd: &str,
    note: &str,
) -> Option<&'static str> {
    let currency = currency.trim().to_uppercase();
    if currency.chars().count() != 3
        || !currency.bytes().all(|byte| byte.is_ascii_uppercase())
        || currency == "USD"
    {
        Some("Enter a non-USD three-letter currency code.")
    } else if !valid_date(effective_date.trim()) {
        Some("Enter a valid effective date.")
    } else if !valid_rate_quote(currency_per_usd.trim()) {
        Some("Enter a positive decimal rate.")
    } else if note.trim().chars().count() > 500 {
        Some("Enter a note of at most 500 characters.")
    } else {
        None
    }
}

pub fn financial_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-financial-{nonce}"))
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FinancialIntent {
    Edit(FinancialEditRequest),
    Cancel(FinancialDecisionRequest),
    Recognize(FinancialRecognizeRequest),
    Depreciate(FinancialDepreciateRequest),
    Prepare(FinancialDisposalRequest),
}

impl FinancialIntent {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Edit(_) => "edit",
            Self::Cancel(_) => "cancel",
            Self::Recognize(_) => "recognize",
            Self::Depreciate(_) => "depreciate",
            Self::Prepare(_) => "prepare-disposal",
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Edit(request) => request.expected_version,
            Self::Cancel(request) => request.expected_version,
            Self::Recognize(request) => request.expected_version,
            Self::Depreciate(request) => request.expected_version,
            Self::Prepare(request) => request.expected_version,
        }
    }
}

fn same_fin_fields(a_number: &str, a_name: &str, b_number: &str, b_name: &str) -> bool {
    a_number.trim() == b_number.trim() && a_name.trim() == b_name.trim()
}

pub fn same_financial_intent(held: &FinancialIntent, candidate: &FinancialIntent) -> bool {
    match (held, candidate) {
        (FinancialIntent::Edit(a), FinancialIntent::Edit(b)) => {
            same_fin_fields(&a.asset_number, &a.name, &b.asset_number, &b.name)
                && a.account_id.trim() == b.account_id.trim()
                && a.depreciation_account_id == b.depreciation_account_id
                && a.depreciation_expense_account_id == b.depreciation_expense_account_id
                && a.currency.trim().eq_ignore_ascii_case(b.currency.trim())
                && a.cost.trim() == b.cost.trim()
                && a.residual.trim() == b.residual.trim()
                && a.useful_life_months == b.useful_life_months
                && a.in_service_date.trim() == b.in_service_date.trim()
                && a.expected_version == b.expected_version
                && a.reason.trim() == b.reason.trim()
        }
        (FinancialIntent::Cancel(a), FinancialIntent::Cancel(b)) => {
            a.expected_version == b.expected_version && a.reason.trim() == b.reason.trim()
        }
        (FinancialIntent::Recognize(a), FinancialIntent::Recognize(b)) => {
            a.expected_version == b.expected_version
                && a.period_id.trim() == b.period_id.trim()
                && a.entry_date.trim() == b.entry_date.trim()
                && a.offset_account_id.trim() == b.offset_account_id.trim()
                && a.evidence_ref.trim() == b.evidence_ref.trim()
                && a.dimensions == b.dimensions
        }
        (FinancialIntent::Depreciate(a), FinancialIntent::Depreciate(b)) => {
            a.expected_version == b.expected_version
                && a.period_id.trim() == b.period_id.trim()
                && a.entry_date.trim() == b.entry_date.trim()
                && a.dimensions == b.dimensions
        }
        (FinancialIntent::Prepare(a), FinancialIntent::Prepare(b)) => {
            a.expected_version == b.expected_version
                && a.period_id.trim() == b.period_id.trim()
                && a.entry_date.trim() == b.entry_date.trim()
                && a.proceeds.trim() == b.proceeds.trim()
                && a.proceeds_account_id == b.proceeds_account_id
                && a.gain_account_id.trim() == b.gain_account_id.trim()
                && a.loss_account_id.trim() == b.loss_account_id.trim()
                && a.evidence_ref.trim() == b.evidence_ref.trim()
        }
        _ => false,
    }
}

pub fn same_create_financial(
    held: &FinancialCreateRequest,
    candidate: &FinancialCreateRequest,
) -> bool {
    same_fin_fields(
        &held.asset_number,
        &held.name,
        &candidate.asset_number,
        &candidate.name,
    ) && held.account_id.trim() == candidate.account_id.trim()
        && held.depreciation_account_id == candidate.depreciation_account_id
        && held.depreciation_expense_account_id == candidate.depreciation_expense_account_id
        && held
            .currency
            .trim()
            .eq_ignore_ascii_case(candidate.currency.trim())
        && held.cost.trim() == candidate.cost.trim()
        && held.residual.trim() == candidate.residual.trim()
        && held.useful_life_months == candidate.useful_life_months
        && held.in_service_date.trim() == candidate.in_service_date.trim()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FinancialSetupIntent {
    Chart(FinancialChartRequest),
    Account(FinancialAccountRequest),
    Period(FinancialPeriodRequest),
    Rate(FinancialRateRequest),
}

impl FinancialSetupIntent {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Chart(_) => "charts",
            Self::Account(_) => "accounts",
            Self::Period(_) => "periods",
            Self::Rate(_) => "rates",
        }
    }
}

pub fn same_financial_setup_intent(
    held: &FinancialSetupIntent,
    candidate: &FinancialSetupIntent,
) -> bool {
    match (held, candidate) {
        (FinancialSetupIntent::Chart(a), FinancialSetupIntent::Chart(b)) => {
            a.context_key.trim() == b.context_key.trim()
                && a.name.trim() == b.name.trim()
                && a.base_currency
                    .trim()
                    .eq_ignore_ascii_case(b.base_currency.trim())
                && a.accounting_basis.trim() == b.accounting_basis.trim()
        }
        (FinancialSetupIntent::Account(a), FinancialSetupIntent::Account(b)) => {
            a.context_key.trim() == b.context_key.trim()
                && a.chart_id.trim() == b.chart_id.trim()
                && a.code.trim() == b.code.trim()
                && a.name.trim() == b.name.trim()
                && a.category == b.category
                && a.currency == b.currency
                && a.control_kind.trim() == b.control_kind.trim()
                && a.is_control == b.is_control
        }
        (FinancialSetupIntent::Period(a), FinancialSetupIntent::Period(b)) => {
            a.context_key.trim() == b.context_key.trim()
                && a.name.trim() == b.name.trim()
                && a.start_date.trim() == b.start_date.trim()
                && a.end_date.trim() == b.end_date.trim()
        }
        (FinancialSetupIntent::Rate(a), FinancialSetupIntent::Rate(b)) => {
            a.context_key.trim() == b.context_key.trim()
                && a.currency.trim().eq_ignore_ascii_case(b.currency.trim())
                && a.effective_date.trim() == b.effective_date.trim()
                && a.currency_per_usd.trim() == b.currency_per_usd.trim()
                && a.note.trim() == b.note.trim()
        }
        _ => false,
    }
}

#[component]
fn FinancialCreatePanel(
    port: AssignPort,
    page: FinancialPage,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    FinancialCreate(port.0, page, prefix, on_saved)
}

#[allow(non_snake_case)]
fn FinancialCreate(
    port: Arc<dyn AssetsPort>,
    page: FinancialPage,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut chart = use_signal(String::new);
    let mut asset_number = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut currency = use_signal(String::new);
    let mut cost = use_signal(String::new);
    let mut residual = use_signal(|| "0".to_owned());
    let mut useful = use_signal(String::new);
    let mut in_service = use_signal(String::new);
    let mut account = use_signal(String::new);
    let mut depreciation = use_signal(String::new);
    let mut depreciation_expense = use_signal(String::new);
    let mut intent = use_signal(|| None::<FinancialCreateRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.create_financial(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == format!("asset-{}", held.idempotency_key)
                && done.version == 1
                && done.status == "draft"
                && decimal_minor_exact(held.cost.trim())
                    .zip(decimal_minor_exact(&done.cost))
                    .is_some_and(|(want, got)| want == got) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let chart_now = chart.read().clone();
    let account_now = account.read().clone();
    let cost_options: Vec<AccountOption> =
        financial_account_options(&page.accounts, &chart_now, &["asset"])
            .into_iter()
            .cloned()
            .collect();
    let mut depreciation_options: Vec<AccountOption> =
        financial_account_options(&page.accounts, &chart_now, &["asset"])
            .into_iter()
            .cloned()
            .collect();
    depreciation_options.retain(|option| option.id != account_now);
    let expense_options: Vec<AccountOption> =
        financial_account_options(&page.accounts, &chart_now, &["expense"])
            .into_iter()
            .cloned()
            .collect();
    let number_now = asset_number.read().clone();
    let name_now = name.read().clone();
    let currency_now = currency.read().clone();
    let cost_now = cost.read().clone();
    let residual_now = residual.read().clone();
    let useful_now = useful.read().clone();
    let in_service_now = in_service.read().clone();
    let depreciation_now = depreciation.read().clone();
    let depreciation_expense_now = depreciation_expense.read().clone();
    let validation_now = validation.read().clone();
    let page_for_submit = page.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        chart.set(String::new());
        asset_number.set(String::new());
        name.set(String::new());
        currency.set(String::new());
        cost.set(String::new());
        residual.set("0".to_owned());
        useful.set(String::new());
        in_service.set(String::new());
        account.set(String::new());
        depreciation.set(String::new());
        depreciation_expense.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = financial_create_blocker(&page) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Prepare financial asset",
                h3 { class: "ast-h3", "Prepare financial asset" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    let chart_id = format!("{prefix}-chart");
    let number_id = format!("{prefix}-asset-number");
    let name_id = format!("{prefix}-asset-name");
    let currency_id = format!("{prefix}-currency");
    let cost_id = format!("{prefix}-cost");
    let residual_id = format!("{prefix}-residual");
    let useful_id = format!("{prefix}-useful-life");
    let in_service_id = format!("{prefix}-in-service");
    let account_id = format!("{prefix}-account");
    let depreciation_id = format!("{prefix}-depreciation-account");
    let depreciation_expense_id = format!("{prefix}-depreciation-expense-account");
    rsx! {
        div { class: "ast-assign", aria_label: "Prepare financial asset",
            h3 { class: "ast-h3", "Prepare financial asset" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Financial asset prepared" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the prepared draft." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload financial assets"
                    }
                }
            } else {
                p { class: "ast-muted", "Preparing creates an unrecognised draft. A different authorised Finance approver must recognise it before it can be linked or placed. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{financial_error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh financial assets"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{chart_id}",
                    "Chart"
                    select {
                        id: "{chart_id}",
                        class: "ast-input",
                        value: "{chart_now}",
                        onchange: move |event| {
                            chart.set(event.value());
                            account.set(String::new());
                            depreciation.set(String::new());
                            depreciation_expense.set(String::new());
                        },
                        option { value: "", "Choose a chart" }
                        for option in page.prerequisites.charts.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{join_bits(&[&option.name, &option.base_currency])}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{number_id}",
                    "Asset number"
                    input {
                        id: "{number_id}",
                        class: "ast-input",
                        value: "{number_now}",
                        oninput: move |event| asset_number.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{name_id}",
                    "Name"
                    input {
                        id: "{name_id}",
                        class: "ast-input",
                        value: "{name_now}",
                        oninput: move |event| name.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{currency_id}",
                    "Currency"
                    input {
                        id: "{currency_id}",
                        class: "ast-input",
                        maxlength: "3",
                        value: "{currency_now}",
                        oninput: move |event| currency.set(event.value().to_uppercase()),
                    }
                }
                label { class: "ast-form-label", r#for: "{cost_id}",
                    "Cost"
                    input {
                        id: "{cost_id}",
                        class: "ast-input",
                        value: "{cost_now}",
                        oninput: move |event| cost.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{residual_id}",
                    "Residual value"
                    input {
                        id: "{residual_id}",
                        class: "ast-input",
                        value: "{residual_now}",
                        oninput: move |event| residual.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{useful_id}",
                    "Useful life (months)"
                    input {
                        id: "{useful_id}",
                        class: "ast-input",
                        maxlength: "4",
                        value: "{useful_now}",
                        oninput: move |event| useful.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{in_service_id}",
                    "In-service date"
                    input {
                        id: "{in_service_id}",
                        class: "ast-input",
                        r#type: "date",
                        value: "{in_service_now}",
                        oninput: move |event| in_service.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{account_id}",
                    "Acquisition account"
                    select {
                        id: "{account_id}",
                        class: "ast-input",
                        value: "{account_now}",
                        onchange: move |event| account.set(event.value()),
                        option { value: "", "Choose an account" }
                        for option in cost_options.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{depreciation_id}",
                    "Accumulated depreciation account"
                    select {
                        id: "{depreciation_id}",
                        class: "ast-input",
                        value: "{depreciation_now}",
                        onchange: move |event| depreciation.set(event.value()),
                        option { value: "", "Choose an account" }
                        for option in depreciation_options.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{depreciation_expense_id}",
                    "Depreciation expense account"
                    select {
                        id: "{depreciation_expense_id}",
                        class: "ast-input",
                        value: "{depreciation_expense_now}",
                        onchange: move |event| depreciation_expense.set(event.value()),
                        option { value: "", "Choose an account" }
                        for option in expense_options.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                        }
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let number_text = asset_number.read().clone();
                        let name_text = name.read().clone();
                        let currency_text = currency.read().clone();
                        let cost_text = cost.read().clone();
                        let residual_text = residual.read().clone();
                        let useful_text = useful.read().clone();
                        let in_service_text = in_service.read().clone();
                        let account_text = account.read().clone();
                        let depreciation_text = depreciation.read().clone();
                        let expense_text = depreciation_expense.read().clone();
                        match financial_asset_input_error(&number_text, &name_text, &currency_text, &cost_text, &residual_text, &useful_text, &in_service_text, &account_text, &depreciation_text, &expense_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = FinancialCreateRequest {
                                    asset_number: number_text.trim().to_owned(),
                                    name: name_text.trim().to_owned(),
                                    account_id: account_text.trim().to_owned(),
                                    depreciation_account_id: Some(depreciation_text.trim().to_owned()),
                                    depreciation_expense_account_id: Some(expense_text.trim().to_owned()),
                                    currency: currency_text.trim().to_uppercase(),
                                    cost: cost_text.trim().to_owned(),
                                    residual: residual_text.trim().to_owned(),
                                    useful_life_months: useful_text.trim().parse().unwrap_or(0),
                                    in_service_date: in_service_text.trim().to_owned(),
                                    idempotency_key: String::new(),
                                };
                                let _ = &page_for_submit;
                                if let Some(held) = intent.read().clone() {
                                    if same_create_financial(&held, &candidate) {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    } else {
                                        validation.set(Some(
                                            "Retry the submitted preparation first, or refresh financial assets to start again.".to_owned(),
                                        ));
                                    }
                                } else {
                                    match financial_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(FinancialCreateRequest {
                                                idempotency_key: key,
                                                ..candidate
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh financial assets and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Prepare asset" }
                }
            }
        }
    }
}

#[derive(Clone)]
enum FinancialSetupDone {
    Chart(crate::port::FinancialChartOutcome),
    Account(crate::port::FinancialAccountOutcome),
    Period(crate::port::FinancialPeriodOutcome),
    Rate(crate::port::FinancialRateOutcome),
}

impl FinancialSetupDone {
    fn id(&self) -> &str {
        match self {
            Self::Chart(done) => &done.id,
            Self::Account(done) => &done.id,
            Self::Period(done) => &done.id,
            Self::Rate(done) => &done.id,
        }
    }
}

#[component]
fn FinancialSetupPanel(
    port: AssignPort,
    prerequisites: FinancialPrerequisites,
    on_saved: Callback<()>,
) -> Element {
    FinancialSetup(port.0, prerequisites, on_saved)
}

#[allow(non_snake_case)]
fn FinancialSetup(
    port: Arc<dyn AssetsPort>,
    prerequisites: FinancialPrerequisites,
    on_saved: Callback<()>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let allowed_kinds: Vec<&'static str> = ["charts", "accounts", "periods", "rates"]
        .into_iter()
        .filter(|kind| financial_setup_blocker(&prerequisites, kind).is_none())
        .collect();
    let first_kind = allowed_kinds.first().copied().unwrap_or("").to_owned();
    let mut kind = use_signal(|| first_kind);
    let mut name = use_signal(String::new);
    let mut base_currency = use_signal(String::new);
    let mut basis = use_signal(|| "IFRS".to_owned());
    let mut chart_id = use_signal(String::new);
    let mut code = use_signal(String::new);
    let mut category = use_signal(String::new);
    let mut currency = use_signal(String::new);
    let mut control = use_signal(String::new);
    let mut start_date = use_signal(String::new);
    let mut end_date = use_signal(String::new);
    let mut rate_currency = use_signal(String::new);
    let mut effective_date = use_signal(String::new);
    let mut quote = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut intent = use_signal(|| None::<FinancialSetupIntent>);
    let mut validation = use_signal(|| None::<String>);
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match intent.read().clone() {
                Some(FinancialSetupIntent::Chart(request)) => p
                    .create_financial_chart(&request)
                    .await
                    .map(|done| Some(FinancialSetupDone::Chart(done))),
                Some(FinancialSetupIntent::Account(request)) => p
                    .create_financial_account(&request)
                    .await
                    .map(|done| Some(FinancialSetupDone::Account(done))),
                Some(FinancialSetupIntent::Period(request)) => p
                    .create_financial_period(&request)
                    .await
                    .map(|done| Some(FinancialSetupDone::Period(done))),
                Some(FinancialSetupIntent::Rate(request)) => p
                    .confirm_financial_rate(&request)
                    .await
                    .map(|done| Some(FinancialSetupDone::Rate(done))),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id()
                == match &held {
                    FinancialSetupIntent::Chart(request) => {
                        format!("chart-{}", request.idempotency_key)
                    }
                    FinancialSetupIntent::Account(request) => {
                        format!("acct-{}", request.idempotency_key)
                    }
                    FinancialSetupIntent::Period(request) => {
                        format!("period-{}", request.idempotency_key)
                    }
                    FinancialSetupIntent::Rate(_) => done.id().to_owned(),
                } =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let kind_now = kind.read().clone();
    let name_now = name.read().clone();
    let base_now = base_currency.read().clone();
    let basis_now = basis.read().clone();
    let chart_now = chart_id.read().clone();
    let code_now = code.read().clone();
    let category_now = category.read().clone();
    let currency_now = currency.read().clone();
    let control_now = control.read().clone();
    let start_now = start_date.read().clone();
    let end_now = end_date.read().clone();
    let rate_currency_now = rate_currency.read().clone();
    let effective_now = effective_date.read().clone();
    let quote_now = quote.read().clone();
    let note_now = note.read().clone();
    let validation_now = validation.read().clone();
    let prerequisites_for_submit = prerequisites.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        name.set(String::new());
        base_currency.set(String::new());
        basis.set("IFRS".to_owned());
        chart_id.set(String::new());
        code.set(String::new());
        category.set(String::new());
        currency.set(String::new());
        control.set(String::new());
        start_date.set(String::new());
        end_date.set(String::new());
        rate_currency.set(String::new());
        effective_date.set(String::new());
        quote.set(String::new());
        note.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if allowed_kinds.is_empty() {
        let blocker = financial_setup_blocker(&prerequisites, "charts")
            .unwrap_or_else(|| "Posting setup is unavailable right now.".to_owned());
        return rsx! {
            div { class: "ast-assign", aria_label: "Posting setup",
                h3 { class: "ast-h3", "Posting setup" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Posting setup",
            h3 { class: "ast-h3", "Posting setup" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Setup recorded" }
                    p { class: "ast-muted", "Saved reference {done.id()}. Reload to review the updated posting setup." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload financial assets"
                    }
                }
            } else {
                p { class: "ast-muted", "Charts, accounts, periods and manual rates are reviewed posting references. Your permission is checked again when the setup is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{financial_error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh financial assets"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-fin-setup-kind",
                    "Setup"
                    select {
                        id: "ast-fin-setup-kind",
                        class: "ast-input",
                        value: "{kind_now}",
                        onchange: move |event| kind.set(event.value()),
                        for name in allowed_kinds.clone() {
                            option { key: "{name}", value: "{name}", "{financial_setup_label(name)}" }
                        }
                    }
                }
                if kind_now == "charts" {
                    label { class: "ast-form-label", r#for: "ast-fin-chart-name",
                        "Chart name"
                        input {
                            id: "ast-fin-chart-name",
                            class: "ast-input",
                            maxlength: "160",
                            value: "{name_now}",
                            oninput: move |event| name.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-chart-currency",
                        "Base currency"
                        input {
                            id: "ast-fin-chart-currency",
                            class: "ast-input",
                            maxlength: "3",
                            value: "{base_now}",
                            oninput: move |event| base_currency.set(event.value().to_uppercase()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-chart-basis",
                        "Accounting basis"
                        input {
                            id: "ast-fin-chart-basis",
                            class: "ast-input",
                            maxlength: "40",
                            value: "{basis_now}",
                            oninput: move |event| basis.set(event.value()),
                        }
                    }
                }
                if kind_now == "accounts" {
                    label { class: "ast-form-label", r#for: "ast-fin-account-chart",
                        "Chart"
                        select {
                            id: "ast-fin-account-chart",
                            class: "ast-input",
                            value: "{chart_now}",
                            onchange: move |event| chart_id.set(event.value()),
                            option { value: "", "Choose a chart" }
                            for option in prerequisites.charts.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{join_bits(&[&option.name, &option.base_currency])}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-account-code",
                        "Account code"
                        input {
                            id: "ast-fin-account-code",
                            class: "ast-input",
                            maxlength: "40",
                            value: "{code_now}",
                            oninput: move |event| code.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-account-name",
                        "Account name"
                        input {
                            id: "ast-fin-account-name",
                            class: "ast-input",
                            maxlength: "160",
                            value: "{name_now}",
                            oninput: move |event| name.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-account-category",
                        "Category"
                        select {
                            id: "ast-fin-account-category",
                            class: "ast-input",
                            value: "{category_now}",
                            onchange: move |event| category.set(event.value()),
                            option { value: "", "Choose a category" }
                            option { value: "asset", "Asset" }
                            option { value: "liability", "Liability" }
                            option { value: "equity", "Equity" }
                            option { value: "revenue", "Revenue" }
                            option { value: "expense", "Expense" }
                            option { value: "other_income", "Other income" }
                            option { value: "other_expense", "Other expense" }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-account-currency",
                        "Account currency (optional)"
                        input {
                            id: "ast-fin-account-currency",
                            class: "ast-input",
                            maxlength: "3",
                            value: "{currency_now}",
                            oninput: move |event| currency.set(event.value().to_uppercase()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-account-control",
                        "Control role"
                        select {
                            id: "ast-fin-account-control",
                            class: "ast-input",
                            value: "{control_now}",
                            onchange: move |event| control.set(event.value()),
                            option { value: "", "Choose a control role" }
                            option { value: "none", "None" }
                            option { value: "receivable", "Receivable" }
                            option { value: "payable", "Payable" }
                            option { value: "bank", "Bank" }
                        }
                    }
                }
                if kind_now == "periods" {
                    label { class: "ast-form-label", r#for: "ast-fin-period-name",
                        "Period name"
                        input {
                            id: "ast-fin-period-name",
                            class: "ast-input",
                            maxlength: "100",
                            value: "{name_now}",
                            oninput: move |event| name.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-period-start",
                        "Start date"
                        input {
                            id: "ast-fin-period-start",
                            class: "ast-input",
                            r#type: "date",
                            value: "{start_now}",
                            oninput: move |event| start_date.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-period-end",
                        "End date"
                        input {
                            id: "ast-fin-period-end",
                            class: "ast-input",
                            r#type: "date",
                            value: "{end_now}",
                            oninput: move |event| end_date.set(event.value()),
                        }
                    }
                }
                if kind_now == "rates" {
                    label { class: "ast-form-label", r#for: "ast-fin-rate-currency",
                        "Currency (not USD)"
                        input {
                            id: "ast-fin-rate-currency",
                            class: "ast-input",
                            maxlength: "3",
                            value: "{rate_currency_now}",
                            oninput: move |event| rate_currency.set(event.value().to_uppercase()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-rate-date",
                        "Effective date"
                        input {
                            id: "ast-fin-rate-date",
                            class: "ast-input",
                            r#type: "date",
                            value: "{effective_now}",
                            oninput: move |event| effective_date.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-rate-quote",
                        "Amount per 1 USD"
                        input {
                            id: "ast-fin-rate-quote",
                            class: "ast-input",
                            maxlength: "39",
                            value: "{quote_now}",
                            oninput: move |event| quote.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-rate-note",
                        "Note (optional)"
                        input {
                            id: "ast-fin-rate-note",
                            class: "ast-input",
                            maxlength: "500",
                            value: "{note_now}",
                            oninput: move |event| note.set(event.value()),
                        }
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let context_key = prerequisites_for_submit.context_key.clone().unwrap_or_default();
                        let kind_text = kind.read().clone();
                        let candidate = if context_key.trim().is_empty() {
                            validation.set(Some(
                                "Review current posting references, then try again.".to_owned(),
                            ));
                            None
                        } else {
                            match kind_text.as_str() {
                                "charts" => {
                                    let name_text = name.read().clone();
                                    let base_text = base_currency.read().clone();
                                    let basis_text = basis.read().clone();
                                    match financial_chart_input_error(&name_text, &base_text, &basis_text) {
                                        Some(message) => {
                                            validation.set(Some(message.to_owned()));
                                            None
                                        }
                                        None => Some(FinancialSetupIntent::Chart(FinancialChartRequest {
                                            context_key: context_key.clone(),
                                            name: name_text.trim().to_owned(),
                                            base_currency: base_text.trim().to_uppercase(),
                                            accounting_basis: basis_text.trim().to_owned(),
                                            idempotency_key: String::new(),
                                        })),
                                    }
                                }
                                "accounts" => {
                                    let chart_text = chart_id.read().clone();
                                    let code_text = code.read().clone();
                                    let name_text = name.read().clone();
                                    let category_text = category.read().clone();
                                    let currency_text = currency.read().clone();
                                    let control_text = control.read().clone();
                                    match financial_account_input_error(&chart_text, &code_text, &name_text, &category_text, &currency_text, &control_text) {
                                        Some(message) => {
                                            validation.set(Some(message.to_owned()));
                                            None
                                        }
                                        None => Some(FinancialSetupIntent::Account(FinancialAccountRequest {
                                            context_key: context_key.clone(),
                                            chart_id: chart_text.trim().to_owned(),
                                            code: code_text.trim().to_owned(),
                                            name: name_text.trim().to_owned(),
                                            category: category_text.trim().to_owned(),
                                            currency: (!currency_text.trim().is_empty()).then_some(currency_text.trim().to_uppercase()),
                                            control_kind: control_text.trim().to_owned(),
                                            is_control: control_text.trim() != "none",
                                            idempotency_key: String::new(),
                                        })),
                                    }
                                }
                                "periods" => {
                                    let name_text = name.read().clone();
                                    let start_text = start_date.read().clone();
                                    let end_text = end_date.read().clone();
                                    match financial_period_input_error(&name_text, &start_text, &end_text) {
                                        Some(message) => {
                                            validation.set(Some(message.to_owned()));
                                            None
                                        }
                                        None => Some(FinancialSetupIntent::Period(FinancialPeriodRequest {
                                            context_key: context_key.clone(),
                                            name: name_text.trim().to_owned(),
                                            start_date: start_text.trim().to_owned(),
                                            end_date: end_text.trim().to_owned(),
                                            idempotency_key: String::new(),
                                        })),
                                    }
                                }
                                "rates" => {
                                    let currency_text = rate_currency.read().clone();
                                    let effective_text = effective_date.read().clone();
                                    let quote_text = quote.read().clone();
                                    let note_text = note.read().clone();
                                    match financial_rate_input_error(&currency_text, &effective_text, &quote_text, &note_text) {
                                        Some(message) => {
                                            validation.set(Some(message.to_owned()));
                                            None
                                        }
                                        None => Some(FinancialSetupIntent::Rate(FinancialRateRequest {
                                            context_key: context_key.clone(),
                                            currency: currency_text.trim().to_uppercase(),
                                            effective_date: effective_text.trim().to_owned(),
                                            currency_per_usd: quote_text.trim().to_owned(),
                                            note: note_text.trim().to_owned(),
                                            idempotency_key: String::new(),
                                        })),
                                    }
                                }
                                _ => {
                                    validation.set(Some("Choose a setup.".to_owned()));
                                    None
                                }
                            }
                        };
                        if let Some(candidate) = candidate {
                            if let Some(held) = intent.read().clone() {
                                if same_financial_setup_intent(&held, &candidate) {
                                    validation.set(None);
                                    let mut s = submit;
                                    s.restart();
                                } else {
                                    validation.set(Some(
                                        "Retry the submitted setup first, or refresh financial assets to start again.".to_owned(),
                                    ));
                                }
                            } else {
                                match financial_key() {
                                    Some(key) => {
                                        validation.set(None);
                                        let held = match candidate {
                                            FinancialSetupIntent::Chart(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialSetupIntent::Chart(request)
                                            }
                                            FinancialSetupIntent::Account(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialSetupIntent::Account(request)
                                            }
                                            FinancialSetupIntent::Period(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialSetupIntent::Period(request)
                                        }
                                            FinancialSetupIntent::Rate(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialSetupIntent::Rate(request)
                                            }
                                        };
                                        intent.set(Some(held));
                                        let mut s = submit;
                                        s.restart();
                                        s.clear();
                                    }
                                    None => validation.set(Some(
                                        "This action could not be prepared securely. Refresh financial assets and try again.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record setup" }
                }
            }
        }
    }
}

#[derive(Clone)]
pub(crate) enum FinancialDone {
    Asset(FinancialAssetOutcome),
    Cancel(FinancialCancelOutcome),
    Recognize(FinancialRecognizeOutcome),
    Depreciate(FinancialDepreciateOutcome),
    Prepare(FinancialPrepareOutcome),
}

pub(crate) fn financial_done_matches(done: &FinancialDone, held: &FinancialIntent, asset_id: &str) -> bool {
    match (done, held) {
        (FinancialDone::Asset(outcome), FinancialIntent::Edit(request)) => {
            outcome.id == asset_id
                && outcome.status == "draft"
                && request.expected_version.checked_add(1) == Some(outcome.version)
        }
        (FinancialDone::Cancel(outcome), FinancialIntent::Cancel(request)) => {
            outcome.id == asset_id
                && outcome.status == "retired"
                && request.expected_version.checked_add(1) == Some(outcome.version)
        }
        (FinancialDone::Recognize(outcome), FinancialIntent::Recognize(request)) => {
            outcome.id == asset_id
                && outcome.status == "in_service"
                && request.expected_version.checked_add(1) == Some(outcome.version)
                && !outcome.journal_id.trim().is_empty()
        }
        (FinancialDone::Depreciate(outcome), FinancialIntent::Depreciate(request)) => {
            outcome.id == asset_id
                && outcome.status == "posted"
                && request.expected_version.checked_add(1) == Some(outcome.version)
                && !outcome.journal_id.trim().is_empty()
                && decimal_minor_exact(&outcome.amount).is_some_and(|minor| minor > 0)
        }
        (FinancialDone::Prepare(outcome), FinancialIntent::Prepare(_)) => {
            outcome.asset_id == asset_id && outcome.status == "draft" && outcome.version == 1
        }
        _ => false,
    }
}

impl FinancialDone {
    fn id(&self) -> &str {
        match self {
            Self::Asset(done) => &done.id,
            Self::Cancel(done) => &done.id,
            Self::Recognize(done) => &done.id,
            Self::Depreciate(done) => &done.id,
            Self::Prepare(done) => &done.id,
        }
    }

    fn version(&self) -> i64 {
        match self {
            Self::Asset(done) => done.version,
            Self::Cancel(done) => done.version,
            Self::Recognize(done) => done.version,
            Self::Depreciate(done) => done.version,
            Self::Prepare(done) => done.version,
        }
    }

    fn status(&self) -> &str {
        match self {
            Self::Asset(done) => &done.status,
            Self::Cancel(done) => &done.status,
            Self::Recognize(done) => &done.status,
            Self::Depreciate(done) => &done.status,
            Self::Prepare(done) => &done.status,
        }
    }
}

#[component]
fn FinancialDetailPanel(
    port: AssignPort,
    view: FinancialDetailView,
    on_saved: Callback<()>,
) -> Element {
    FinancialDetailActions(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn FinancialDetailActions(
    port: Arc<dyn AssetsPort>,
    view: FinancialDetailView,
    on_saved: Callback<()>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let allowed: Vec<&'static str> = ["edit", "cancel", "recognize", "depreciate", "prepare-disposal"]
        .into_iter()
        .filter(|action| financial_action_blocker(&view, action).is_none())
        .collect();
    let first_action = allowed.first().copied().unwrap_or("").to_owned();
    let mut action = use_signal(|| first_action);
    let edit_number = view.detail.asset_number.clone();
    let mut asset_number = use_signal(|| edit_number);
    let edit_name = view.detail.name.clone();
    let mut name = use_signal(|| edit_name);
    let edit_currency = view.detail.currency.clone();
    let mut currency = use_signal(|| edit_currency);
    let edit_cost = minor_decimal(view.detail.cost_minor);
    let mut cost = use_signal(|| edit_cost);
    let edit_residual = minor_decimal(view.detail.residual_minor);
    let mut residual = use_signal(|| edit_residual);
    let edit_useful = view.detail.useful_life_months.to_string();
    let mut useful = use_signal(|| edit_useful);
    let edit_in_service = view.detail.in_service_date.clone();
    let mut in_service = use_signal(|| edit_in_service);
    let edit_account = view.detail.account_id.clone();
    let mut account = use_signal(|| edit_account);
    let edit_depreciation = view
        .detail
        .depreciation_account_id
        .clone()
        .unwrap_or_default();
    let mut depreciation = use_signal(|| edit_depreciation);
    let edit_expense = view
        .detail
        .depreciation_expense_account_id
        .clone()
        .unwrap_or_default();
    let mut depreciation_expense = use_signal(|| edit_expense);
    let mut period = use_signal(String::new);
    let mut entry_date = use_signal(String::new);
    let mut offset = use_signal(String::new);
    let mut evidence = use_signal(String::new);
    let mut proceeds = use_signal(|| "0".to_owned());
    let mut proceeds_account = use_signal(String::new);
    let mut gain = use_signal(String::new);
    let mut loss = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut dimension_values = use_signal(HashMap::<String, String>::new);
    let mut intent = use_signal(|| None::<FinancialIntent>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.detail.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(FinancialIntent::Edit(request)) => p
                    .edit_financial(&submit_id, &request)
                    .await
                    .map(|done| Some(FinancialDone::Asset(done))),
                Some(FinancialIntent::Cancel(request)) => p
                    .cancel_financial(&submit_id, &request)
                    .await
                    .map(|done| Some(FinancialDone::Cancel(done))),
                Some(FinancialIntent::Recognize(request)) => p
                    .recognize_financial(&submit_id, &request)
                    .await
                    .map(|done| Some(FinancialDone::Recognize(done))),
                Some(FinancialIntent::Depreciate(request)) => p
                    .depreciate_financial(&submit_id, &request)
                    .await
                    .map(|done| Some(FinancialDone::Depreciate(done))),
                Some(FinancialIntent::Prepare(request)) => p
                    .prepare_financial_disposal(&submit_id, &request)
                    .await
                    .map(|done| Some(FinancialDone::Prepare(done))),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if financial_done_matches(&done, &held, &view.detail.id) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let action_now = action.read().clone();
    let number_now = asset_number.read().clone();
    let name_now = name.read().clone();
    let currency_now = currency.read().clone();
    let cost_now = cost.read().clone();
    let residual_now = residual.read().clone();
    let useful_now = useful.read().clone();
    let in_service_now = in_service.read().clone();
    let account_now = account.read().clone();
    let depreciation_now = depreciation.read().clone();
    let depreciation_expense_now = depreciation_expense.read().clone();
    let period_now = period.read().clone();
    let entry_now = entry_date.read().clone();
    let offset_now = offset.read().clone();
    let evidence_now = evidence.read().clone();
    let proceeds_now = proceeds.read().clone();
    let proceeds_account_now = proceeds_account.read().clone();
    let gain_now = gain.read().clone();
    let loss_now = loss.read().clone();
    let reason_now = reason.read().clone();
    let dimensions_now = dimension_values.read().clone();
    let validation_now = validation.read().clone();
    let depreciate_preview = financial_next_month(&view).map(|next| {
        format!(
            "Next in sequence: {next} \u{2014} month {} of {}.",
            view.depreciations.len() + 1,
            view.detail.useful_life_months
        )
    });
    let depreciate_receipt = match &receipt {
        Some(FinancialDone::Depreciate(outcome)) => Some(format!(
            "Depreciation posted {} \u{2014} journal {}. Reload to review the updated record.",
            decimal_minor_exact(&outcome.amount)
                .map(|minor| money(minor, &view.detail.currency))
                .unwrap_or_else(|| outcome.amount.clone()),
            outcome.journal_id
        )),
        _ => None,
    };
    let open_periods: Vec<PeriodOption> = financial_open_periods(&view.periods)
        .into_iter()
        .cloned()
        .collect();
    let cost_options: Vec<AccountOption> =
        financial_account_options(&view.accounts, &view.detail.chart_id, &["asset"])
            .into_iter()
            .cloned()
            .collect();
    let mut depreciation_options: Vec<AccountOption> =
        financial_account_options(&view.accounts, &view.detail.chart_id, &["asset"])
            .into_iter()
            .cloned()
            .collect();
    depreciation_options.retain(|option| option.id != account_now);
    let expense_options: Vec<AccountOption> =
        financial_account_options(&view.accounts, &view.detail.chart_id, &["expense"])
            .into_iter()
            .cloned()
            .collect();
    let mut offset_options: Vec<AccountOption> = financial_account_options(
        &view.accounts,
        &view.detail.chart_id,
        &[
            "asset",
            "liability",
            "equity",
            "revenue",
            "expense",
            "other_income",
            "other_expense",
        ],
    )
    .into_iter()
    .cloned()
    .collect();
    offset_options.retain(|option| {
        option.id != view.detail.account_id
            && Some(&option.id) != view.detail.depreciation_account_id.as_ref()
            && Some(&option.id) != view.detail.depreciation_expense_account_id.as_ref()
    });
    let gain_options: Vec<AccountOption> = financial_account_options(
        &view.accounts,
        &view.detail.chart_id,
        &["revenue", "other_income"],
    )
    .into_iter()
    .cloned()
    .collect();
    let loss_options: Vec<AccountOption> = financial_account_options(
        &view.accounts,
        &view.detail.chart_id,
        &["expense", "other_expense"],
    )
    .into_iter()
    .cloned()
    .collect();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        evidence.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if allowed.is_empty() {
        let blocker = financial_action_blocker(&view, "edit")
            .unwrap_or_else(|| "That action is not available for this financial asset.".to_owned());
        return rsx! {
            div { class: "ast-assign", aria_label: "Financial asset actions",
                h3 { class: "ast-h3", "Financial asset actions" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Financial asset actions",
            h3 { class: "ast-h3", "Financial asset actions" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Financial asset updated" }
                    p { class: "ast-muted", "Asset {done.id()} is now version {done.version()} ({done.status()}). Reload to review the updated record." }
                    if let Some(text) = &depreciate_receipt {
                        p { class: "ast-muted", role: "status", "{text}" }
                    }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Recognition and disposal posting require a different authorised reviewer. Your permission is checked again when the action is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{financial_error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-fin-action",
                    "Action"
                    select {
                        id: "ast-fin-action",
                        class: "ast-input",
                        value: "{action_now}",
                        onchange: move |event| action.set(event.value()),
                        for name in allowed.clone() {
                            option { key: "{name}", value: "{name}", "{financial_action_label(name)}" }
                        }
                    }
                }
                if action_now == "edit" {
                    label { class: "ast-form-label", r#for: "ast-fin-edit-number",
                        "Asset number"
                        input {
                            id: "ast-fin-edit-number",
                            class: "ast-input",
                            value: "{number_now}",
                            oninput: move |event| asset_number.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-name",
                        "Name"
                        input {
                            id: "ast-fin-edit-name",
                            class: "ast-input",
                            value: "{name_now}",
                            oninput: move |event| name.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-currency",
                        "Currency"
                        input {
                            id: "ast-fin-edit-currency",
                            class: "ast-input",
                            maxlength: "3",
                            value: "{currency_now}",
                            oninput: move |event| currency.set(event.value().to_uppercase()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-cost",
                        "Cost"
                        input {
                            id: "ast-fin-edit-cost",
                            class: "ast-input",
                            value: "{cost_now}",
                            oninput: move |event| cost.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-residual",
                        "Residual value"
                        input {
                            id: "ast-fin-edit-residual",
                            class: "ast-input",
                            value: "{residual_now}",
                            oninput: move |event| residual.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-useful",
                        "Useful life (months)"
                        input {
                            id: "ast-fin-edit-useful",
                            class: "ast-input",
                            maxlength: "4",
                            value: "{useful_now}",
                            oninput: move |event| useful.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-in-service",
                        "In-service date"
                        input {
                            id: "ast-fin-edit-in-service",
                            class: "ast-input",
                            r#type: "date",
                            value: "{in_service_now}",
                            oninput: move |event| in_service.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-account",
                        "Acquisition account"
                        select {
                            id: "ast-fin-edit-account",
                            class: "ast-input",
                            value: "{account_now}",
                            onchange: move |event| account.set(event.value()),
                            option { value: "", "Choose an account" }
                            for option in cost_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-depreciation",
                        "Accumulated depreciation account"
                        select {
                            id: "ast-fin-edit-depreciation",
                            class: "ast-input",
                            value: "{depreciation_now}",
                            onchange: move |event| depreciation.set(event.value()),
                            option { value: "", "Choose an account" }
                            for option in depreciation_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-expense",
                        "Depreciation expense account"
                        select {
                            id: "ast-fin-edit-expense",
                            class: "ast-input",
                            value: "{depreciation_expense_now}",
                            onchange: move |event| depreciation_expense.set(event.value()),
                            option { value: "", "Choose an account" }
                            for option in expense_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                }
                if action_now == "recognize" || action_now == "depreciate" || action_now == "prepare-disposal" {
                    label { class: "ast-form-label", r#for: "ast-fin-period",
                        "Open period"
                        select {
                            id: "ast-fin-period",
                            class: "ast-input",
                            value: "{period_now}",
                            onchange: move |event| period.set(event.value()),
                            option { value: "", "Choose a period" }
                            for option in open_periods.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{join_bits(&[&option.name, &option.start_date, &option.end_date])}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-entry-date",
                        "Entry date"
                        input {
                            id: "ast-fin-entry-date",
                            class: "ast-input",
                            r#type: "date",
                            value: "{entry_now}",
                            oninput: move |event| entry_date.set(event.value()),
                        }
                    }
                }
                if action_now == "depreciate" {
                    if let Some(text) = &depreciate_preview {
                        p { class: "ast-muted", role: "status", "{text}" }
                    }
                }
                if action_now == "recognize" || action_now == "depreciate" {
                    if action_now == "recognize" {
                    label { class: "ast-form-label", r#for: "ast-fin-offset",
                        "Offset account"
                        select {
                            id: "ast-fin-offset",
                            class: "ast-input",
                            value: "{offset_now}",
                            onchange: move |event| offset.set(event.value()),
                            option { value: "", "Choose an account" }
                            for option in offset_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                    }
                    for dimension in view.dimensions.clone() {
                        label { class: "ast-form-label", r#for: "ast-fin-dimension-{dimension.code}",
                            "{dimension.name}"
                            select {
                                id: "ast-fin-dimension-{dimension.code}",
                                class: "ast-input",
                                value: "{dimensions_now.get(&dimension.code).cloned().unwrap_or_default()}",
                                onchange: move |event| {
                                    let mut next = dimension_values.read().clone();
                                    next.insert(dimension.code.clone(), event.value());
                                    dimension_values.set(next);
                                },
                                option { value: "", "Choose a value" }
                                for value in view.dimension_values.clone() {
                                    if value.dimension_id == dimension.id {
                                        option { key: "{value.dimension_id}-{value.code}", value: "{value.code}", "{join_bits(&[&value.code, &value.name])}" }
                                    }
                                }
                            }
                        }
                    }
                }
                if action_now == "prepare-disposal" {
                    label { class: "ast-form-label", r#for: "ast-fin-proceeds",
                        "Proceeds"
                        input {
                            id: "ast-fin-proceeds",
                            class: "ast-input",
                            value: "{proceeds_now}",
                            oninput: move |event| proceeds.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-proceeds-account",
                        "Proceeds account (required for positive proceeds)"
                        select {
                            id: "ast-fin-proceeds-account",
                            class: "ast-input",
                            value: "{proceeds_account_now}",
                            onchange: move |event| proceeds_account.set(event.value()),
                            option { value: "", "No proceeds account" }
                            for option in cost_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-gain",
                        "Gain account"
                        select {
                            id: "ast-fin-gain",
                            class: "ast-input",
                            value: "{gain_now}",
                            onchange: move |event| gain.set(event.value()),
                            option { value: "", "Choose an account" }
                            for option in gain_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-loss",
                        "Loss account"
                        select {
                            id: "ast-fin-loss",
                            class: "ast-input",
                            value: "{loss_now}",
                            onchange: move |event| loss.set(event.value()),
                            option { value: "", "Choose an account" }
                            for option in loss_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                }
                if action_now == "recognize" || action_now == "prepare-disposal" {
                    label { class: "ast-form-label", r#for: "ast-fin-evidence",
                        "Evidence"
                        textarea {
                            id: "ast-fin-evidence",
                            class: "ast-input",
                            rows: 3,
                            value: "{evidence_now}",
                            oninput: move |event| evidence.set(event.value()),
                        }
                    }
                }
                if action_now == "edit" || action_now == "cancel" {
                    label { class: "ast-form-label", r#for: "ast-fin-reason",
                        "Reason"
                        textarea {
                            id: "ast-fin-reason",
                            class: "ast-input",
                            rows: 3,
                            value: "{reason_now}",
                            oninput: move |event| reason.set(event.value()),
                        }
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let chosen = action.read().clone();
                        let candidate = match chosen.as_str() {
                            "edit" => {
                                let number_text = asset_number.read().clone();
                                let name_text = name.read().clone();
                                let currency_text = currency.read().clone();
                                let cost_text = cost.read().clone();
                                let residual_text = residual.read().clone();
                                let useful_text = useful.read().clone();
                                let in_service_text = in_service.read().clone();
                                let account_text = account.read().clone();
                                let depreciation_text = depreciation.read().clone();
                                let expense_text = depreciation_expense.read().clone();
                                let reason_text = reason.read().clone();
                                match financial_asset_input_error(&number_text, &name_text, &currency_text, &cost_text, &residual_text, &useful_text, &in_service_text, &account_text, &depreciation_text, &expense_text).map(|message| message.to_owned()).or_else(|| work_reason_error(&reason_text).map(str::to_owned)) {
                                    Some(message) => {
                                        validation.set(Some(message));
                                        None
                                    }
                                    None => Some(FinancialIntent::Edit(FinancialEditRequest {
                                        asset_number: number_text.trim().to_owned(),
                                        name: name_text.trim().to_owned(),
                                        account_id: account_text.trim().to_owned(),
                                        depreciation_account_id: Some(depreciation_text.trim().to_owned()),
                                        depreciation_expense_account_id: Some(expense_text.trim().to_owned()),
                                        currency: currency_text.trim().to_uppercase(),
                                        cost: cost_text.trim().to_owned(),
                                        residual: residual_text.trim().to_owned(),
                                        useful_life_months: useful_text.trim().parse().unwrap_or(0),
                                        in_service_date: in_service_text.trim().to_owned(),
                                        expected_version: view_for_submit.detail.version,
                                        reason: reason_text.trim().to_owned(),
                                        idempotency_key: String::new(),
                                    })),
                                }
                            }
                            "cancel" => {
                                let reason_text = reason.read().clone();
                                match work_reason_error(&reason_text) {
                                    Some(message) => {
                                        validation.set(Some(message.to_owned()));
                                        None
                                    }
                                    None => Some(FinancialIntent::Cancel(FinancialDecisionRequest {
                                        expected_version: view_for_submit.detail.version,
                                        reason: reason_text.trim().to_owned(),
                                        idempotency_key: String::new(),
                                    })),
                                }
                            }
                            "recognize" => {
                                let period_text = period.read().clone();
                                let entry_text = entry_date.read().clone();
                                let offset_text = offset.read().clone();
                                let evidence_text = evidence.read().clone();
                                let dimensions: BTreeMap<String, String> = dimension_values.read().clone().into_iter().filter(|(_, value)| !value.trim().is_empty()).map(|(key, value)| (key, value.trim().to_owned())).collect();
                                match financial_recognize_input_error(&view_for_submit, &period_text, &entry_text, &offset_text, &evidence_text, &dimensions) {
                                    Some(message) => {
                                        validation.set(Some(message.to_owned()));
                                        None
                                    }
                                    None => Some(FinancialIntent::Recognize(FinancialRecognizeRequest {
                                        expected_version: view_for_submit.detail.version,
                                        period_id: period_text.trim().to_owned(),
                                        entry_date: entry_text.trim().to_owned(),
                                        offset_account_id: offset_text.trim().to_owned(),
                                        evidence_ref: evidence_text.trim().to_owned(),
                                        dimensions,
                                        idempotency_key: String::new(),
                                    })),
                                }
                            }
                            "depreciate" => {
                                let period_text = period.read().clone();
                                let entry_text = entry_date.read().clone();
                                let dimensions: BTreeMap<String, String> = dimension_values.read().clone().into_iter().filter(|(_, value)| !value.trim().is_empty()).map(|(key, value)| (key, value.trim().to_owned())).collect();
                                match financial_depreciate_input_error(&view_for_submit, &period_text, &entry_text, &dimensions) {
                                    Some(message) => {
                                        validation.set(Some(message.to_owned()));
                                        None
                                    }
                                    None => Some(FinancialIntent::Depreciate(FinancialDepreciateRequest {
                                        expected_version: view_for_submit.detail.version,
                                        period_id: period_text.trim().to_owned(),
                                        entry_date: entry_text.trim().to_owned(),
                                        dimensions,
                                        idempotency_key: String::new(),
                                    })),
                                }
                            }
                            "prepare-disposal" => {
                                let period_text = period.read().clone();
                                let entry_text = entry_date.read().clone();
                                let proceeds_text = proceeds.read().clone();
                                let proceeds_account_text = proceeds_account.read().clone();
                                let gain_text = gain.read().clone();
                                let loss_text = loss.read().clone();
                                let evidence_text = evidence.read().clone();
                                match financial_disposal_input_error(&period_text, &entry_text, &proceeds_text, &proceeds_account_text, &gain_text, &loss_text, &evidence_text) {
                                    Some(message) => {
                                        validation.set(Some(message.to_owned()));
                                        None
                                    }
                                    None => Some(FinancialIntent::Prepare(FinancialDisposalRequest {
                                        expected_version: view_for_submit.detail.version,
                                        period_id: period_text.trim().to_owned(),
                                        entry_date: entry_text.trim().to_owned(),
                                        proceeds: proceeds_text.trim().to_owned(),
                                        proceeds_account_id: (!proceeds_account_text.trim().is_empty()).then_some(proceeds_account_text.trim().to_owned()),
                                        gain_account_id: gain_text.trim().to_owned(),
                                        loss_account_id: loss_text.trim().to_owned(),
                                        evidence_ref: evidence_text.trim().to_owned(),
                                        idempotency_key: String::new(),
                                    })),
                                }
                            }
                            _ => None,
                        };
                        if let Some(candidate) = candidate {
                            if let Some(held) = intent.read().clone() {
                                if same_financial_intent(&held, &candidate) {
                                    validation.set(None);
                                    let mut s = submit;
                                    s.restart();
                                } else {
                                    validation.set(Some(
                                        "Retry the submitted financial action first, or refresh the record to start again.".to_owned(),
                                    ));
                                }
                            } else {
                                match financial_key() {
                                    Some(key) => {
                                        validation.set(None);
                                        let held = match candidate {
                                            FinancialIntent::Edit(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialIntent::Edit(request)
                                            }
                                            FinancialIntent::Cancel(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialIntent::Cancel(request)
                                            }
                                            FinancialIntent::Recognize(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialIntent::Recognize(request)
                                            }
                                            FinancialIntent::Depreciate(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialIntent::Depreciate(request)
                                            }
                                            FinancialIntent::Prepare(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialIntent::Prepare(request)
                                            }
                                        };
                                        intent.set(Some(held));
                                        let mut s = submit;
                                        s.restart();
                                        s.clear();
                                    }
                                    None => validation.set(Some(
                                        "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record action" }
                }
            }
        }
    }
}

#[component]
fn FinancialDisposalPanel(
    port: AssignPort,
    view: FinancialDetailView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    FinancialDisposalActions(port.0, view, prefix, on_saved)
}

#[allow(non_snake_case)]
fn FinancialDisposalActions(
    port: Arc<dyn AssetsPort>,
    view: FinancialDetailView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let disposals = view.disposals.clone();
    let first_id = disposals
        .first()
        .map(|item| item.id.clone())
        .unwrap_or_default();
    let mut selected_id = use_signal(|| first_id);
    let selected_now = selected_id.read().clone();
    let selected = disposals
        .iter()
        .find(|item| item.id == selected_now)
        .or_else(|| disposals.first())
        .cloned();
    let allowed: Vec<bool> = match &selected {
        Some(disposal) => [true, false]
            .into_iter()
            .filter(|post| {
                disposal_blocker(disposal, if *post { "post" } else { "cancel" }).is_none()
            })
            .collect(),
        None => Vec::new(),
    };
    let first_post = allowed.first().copied().unwrap_or(true);
    let mut choice = use_signal(|| first_post);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<(String, bool, FinancialDecideRequest)>);
    let mut validation = use_signal(|| None::<String>);
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match intent.read().clone() {
                Some((disposal_id, post, request)) => p
                    .decide_financial_disposal(&disposal_id, post, &request)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some((disposal_id, post, held)))
            if done.id == disposal_id
                && held.expected_version.checked_add(1) == Some(done.version)
                && done.status == if post { "posted" } else { "cancelled" } =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let choice_now = choice.read().clone();
    let effective_post = if allowed.contains(&choice_now) {
        choice_now
    } else {
        first_post
    };
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let selected_for_submit = selected.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if disposals.is_empty() {
        return rsx! {
            div { class: "ast-assign", aria_label: "Disposal decisions",
                h3 { class: "ast-h3", "Disposal decisions" }
                p { class: "ast-muted", role: "status", "No disposals yet." }
            }
        };
    }
    let Some(disposal) = selected else {
        return rsx! {
            div { class: "ast-assign", aria_label: "Disposal decisions",
                h3 { class: "ast-h3", "Disposal decisions" }
                p { class: "ast-muted", role: "status", "No disposals yet." }
            }
        };
    };
    let held_intent = intent.read().clone();
    let stale_blocker = if (*got_submit).is_some() {
        disposal_stale_blocker(
            &disposal,
            held_intent.as_ref(),
            receipt.as_ref().map(|done| done.version),
        )
    } else {
        None
    };
    if let Some(message) = &stale_blocker {
        let reload_receipt = receipt.is_some();
        return rsx! {
            div { class: "ast-assign", aria_label: "Disposal decisions",
                h3 { class: "ast-h3", "Disposal decisions" }
                p { class: "ast-muted", role: "status", "{message}" }
                if reload_receipt {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                } else {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Refresh record"
                    }
                }
            }
        };
    }
    let disposal_id_value = disposal.id.clone();
    let decision_id = format!("{prefix}-decision");
    let disposal_pick_id = format!("{prefix}-disposal");
    let reason_id = format!("{prefix}-reason");
    let blocked_text = disposal_blocker(&disposal, "post")
        .unwrap_or_else(|| "That action is not available for this disposal.".to_owned());
    let record_text = disposal_record_text(&view, &disposal);
    let journal_receipt = receipt
        .as_ref()
        .map(disposal_journal_receipt)
        .filter(|text| !text.is_empty());
    rsx! {
        div { class: "ast-assign", aria_label: "Disposal decisions",
            h3 { class: "ast-h3", "Disposal decisions" }
            label { class: "ast-form-label", r#for: "{disposal_pick_id}",
                "Disposal"
                select {
                    id: "{disposal_pick_id}",
                    class: "ast-input",
                    value: "{disposal_id_value}",
                    onchange: move |event| selected_id.set(event.value()),
                    for item in disposals.clone() {
                        option { key: "{item.id}", value: "{item.id}", "{join_bits(&[&item.id, &item.status, &item.entry_date])} v{item.version}" }
                    }
                }
            }
            if !record_text.is_empty() {
                p { class: "ast-muted", "{record_text}" }
            }
            p { class: "ast-muted", "Proceeds {money(disposal.proceeds_minor, &view.detail.currency)} · Book value {money(view.detail.book_value_minor, &view.detail.currency)}" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Disposal updated" }
                    p { class: "ast-muted", "Disposal {done.id} is now version {done.version} ({done.status}). Reload to review the updated record." }
                    if let Some(text) = &journal_receipt {
                        p { class: "ast-muted", role: "status", "{text}" }
                    }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else if allowed.is_empty() {
                p { class: "ast-muted", role: "status", "{blocked_text}" }
            } else {
                p { class: "ast-muted", "Posting a disposal requires a different authorised Finance approver. Your permission is checked again when the decision is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{financial_error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{decision_id}",
                    "Decision"
                    select {
                        id: "{decision_id}",
                        class: "ast-input",
                        value: "{effective_post}",
                        onchange: move |event| choice.set(event.value() == "true"),
                        for post in allowed.clone() {
                            option { key: "{post}", value: "{post}", "{financial_decision_label(post)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{reason_id}",
                    "Reason"
                    textarea {
                        id: "{reason_id}",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let Some(current) = selected_for_submit.clone() else {
                            validation.set(Some("Refresh the record to load the current disposal.".to_owned()));
                            return;
                        };
                        let reason_text = reason.read().clone();
                        match work_reason_error(&reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = FinancialDecideRequest {
                                    asset_id: current.asset_id.clone(),
                                    asset_version: current.asset_version,
                                    expected_version: current.version,
                                    reason: reason_text.trim().to_owned(),
                                    idempotency_key: String::new(),
                                };
                                if let Some((held_id, held_post, held)) = intent.read().clone() {
                                    if held_id == current.id && held_post == effective_post && held.asset_id.trim() == candidate.asset_id.trim() && held.asset_version == candidate.asset_version && held.expected_version == candidate.expected_version && held.reason.trim() == candidate.reason.trim() {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    } else {
                                        validation.set(Some(
                                            "Retry the submitted disposal decision first, or refresh the record to start again.".to_owned(),
                                        ));
                                    }
                                } else {
                                    match financial_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some((current.id.clone(), effective_post, FinancialDecideRequest {
                                                idempotency_key: key,
                                                ..candidate
                                            })));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record decision" }
                }
            }
        }
    }
}

fn prerequisites_view(prerequisites: &FinancialPrerequisites) -> Element {
    if let Some(blocker) = prerequisites_blocker(prerequisites) {
        return rsx! {
            div { class: "ast-empty",
                p { class: "ast-empty-title", "Posting setup unavailable" }
                p { class: "ast-muted", "{blocker}" }
            }
        };
    }
    rsx! {
        div {
            {rows_view(
                "Charts of accounts",
                prerequisites.charts.iter().map(chart_row).collect(),
                "No active chart is available.",
            )}
            {rows_view(
                "Accounts",
                prerequisites.accounts.iter().map(account_row).collect(),
                "No active account is available.",
            )}
            {rows_view(
                "Periods",
                prerequisites.periods.iter().map(period_row).collect(),
                "No period is available.",
            )}
            {rows_view(
                "Exchange rates",
                prerequisites.rates.iter().map(rate_row).collect(),
                "No exchange rate is available.",
            )}
        }
    }
}

fn financial_detail_view(holding_slug: &str, prompt: bool, view: &FinancialDetailView) -> Element {
    let detail = &view.detail;
    let journal_links = financial_journal_links(holding_slug, view);
    rsx! {
        div {
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Asset number" } dd { "{detail.asset_number}" } }
                div { class: "ast-field", dt { "Name" } dd { "{detail.name}" } }
                div { class: "ast-field", dt { "Status" } dd { "{detail.status}" } }
                div { class: "ast-field", dt { "Cost" } dd { "{money(detail.cost_minor, &detail.currency)}" } }
                div { class: "ast-field", dt { "Book value" } dd { "{money(detail.book_value_minor, &detail.currency)}" } }
                div { class: "ast-field", dt { "Accumulated depreciation" } dd { "{money(detail.accumulated_depreciation_minor, &detail.currency)}" } }
                div { class: "ast-field", dt { "Residual" } dd { "{money(detail.residual_minor, &detail.currency)}" } }
                div { class: "ast-field", dt { "Useful life" } dd { "{detail.useful_life_months} months" } }
                div { class: "ast-field", dt { "In service" } dd { "{detail.in_service_date}" } }
                div { class: "ast-field", dt { "Version" } dd { "{detail.version}" } }
            }
            for action in ["edit", "cancel", "recognize", "depreciate", "prepare-disposal"] {
                if let Some(blocker) = financial_action_blocker(view, action) {
                    p { key: "fin-block-{action}", class: "ast-muted", "{blocker}" }
                }
            }
            {rows_view("Disposals", disposal_rows(&view), "No disposals yet.")}
            div { class: "ast-rows",
                for disposal in view.disposals.clone() {
                    if let Some(blocker) = disposal_blocker(&disposal, "post") {
                        p { key: "disp-post-{disposal.id}", class: "ast-muted", "{blocker}" }
                    }
                    if let Some(blocker) = disposal_blocker(&disposal, "cancel") {
                        p { key: "disp-cancel-{disposal.id}", class: "ast-muted", "{blocker}" }
                    }
                }
            }
            {rows_view(
                "Depreciation history",
                view.depreciations.iter().map(depreciation_row).collect(),
                "No depreciation posted yet.",
            )}
            h3 { class: "ast-h3", "Linked physical records" }
            if view.physical_links.is_empty() {
                p { class: "ast-muted", "No physical asset is linked in this workspace." }
            }
            div { class: "ast-rows",
                for row in linked_register_rows(holding_slug, &view.physical_links) {
                    div { key: "{row.id}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{row.title}" }
                            span { class: "ast-row-sub", "{row.sub}" }
                        }
                        if !row.amount.is_empty() {
                            a { class: "ast-row-amount", href: "{row.amount}", "Open register record" }
                        }
                    }
                }
            }
            if prompt {
                if let Some(href) = register_href(holding_slug, None) {
                    p {
                        a { href: "{href}", "Register and select this recognized asset with original register authority" }
                        " · {money(detail.cost_minor, &detail.currency)}"
                    }
                }
            }
            {rows_view(
                "History",
                view.events.iter().map(financial_event_row).collect(),
                "No history yet.",
            )}
            if !journal_links.is_empty() {
                h3 { class: "ast-h3", "Journal evidence" }
                div { class: "ast-rows",
                    for row in journal_links.clone() {
                        div { key: "{row.id}", class: "ast-row",
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            a { class: "ast-row-amount", href: "{row.amount}", "Open journal" }
                        }
                    }
                }
            }
            {prerequisites_view(&view.prerequisites)}
        }
    }
}

#[allow(non_snake_case)]
pub fn FinancialList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! {
        FinancialListBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
        }
    }
}

#[component]
fn FinancialListBodyView(port: AssignPort, holding_slug: String) -> Element {
    FinancialListBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn FinancialListBody(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let list = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.list_financial().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut shown = use_signal(|| LIST_PAGE_SIZE);
    let mut term = use_signal(String::new);
    let mut status = use_signal(String::new);
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_financial_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    }
    let got = list.read();
    let shown_now = *shown.read();
    let term_now = term.read().clone();
    let status_now = status.read().clone();
    let (
        rows,
        total,
        filtered_total,
        available,
        list_error,
        create_blocker,
        statuses,
        can_read_physical,
    ) = match view((*got).as_ref()) {
        View::Ready(page) => (
            financial_page_rows_filtered(page, &term_now, &status_now, shown_now),
            if page.available {
                page.items.len()
            } else {
                0
            },
            matching_financial(page, &term_now, &status_now).len(),
            page.available,
            None,
            financial_create_blocker(page),
            financial_statuses(page),
            page.can_read_physical_register,
        ),
        View::Fail(error) => (
            Vec::new(),
            0,
            0,
            false,
            Some(error.clone()),
            None,
            Vec::new(),
            false,
        ),
        View::Wait => (
            Vec::new(),
            0,
            0,
            false,
            None,
            None,
            Vec::new(),
            false,
        ),
    };
    let visible = shown_count(filtered_total, shown_now);
    let waiting = (*got).is_none();
    let ready = matches!(view((*got).as_ref()), View::Ready(_));
    let got_record = record.read();
    let want = financial_pick_after_detail(
        &kept_pick(&picked.read().clone(), &rows, ready),
        (*got_record).as_ref(),
    );
    let heading = record_heading(
        "Financial asset",
        want.as_deref().unwrap_or_default(),
        selected_financial_detail(&want, (*got_record).as_ref()).is_some(),
    );
    let mut scope_denied = use_signal(|| false);
    use_effect(move || {
        let raw = picked.read().clone();
        let detail = record.read();
        let settled = financial_pick_after_detail(&raw, (*detail).as_ref());
        if raw.is_some() && settled.is_none() {
            let mut current = picked;
            if current.read().is_some() {
                current.set(None);
            }
            let mut denied = scope_denied;
            if !*denied.read() {
                denied.set(true);
            }
        } else if settled.is_some() {
            let mut denied = scope_denied;
            if *denied.read() {
                denied.set(false);
            }
        }
    });
    let detail_page = match view((*got).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_all = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let create_port = port.clone();
    let setup_port = port.clone();
    let detail_port = port.clone();
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Financial assets", &holding_slug)}
            section { class: "ast-card", aria_label: "Financial assets",
                h2 { class: "ast-h2", "Financial assets" }
                if waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {financial_fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() {
                    if let Some(blocker) = &create_blocker {
                        p { class: "ast-muted", "{blocker}" }
                    }
                    if can_read_physical {
                        if let Some(href) = register_href(&holding_slug, None) {
                            p {
                                a { class: "ast-btn ast-btn-ghost", href: "{href}", "Physical register and placement" }
                            }
                        }
                    }
                    if rows.is_empty() && total == 0 && create_blocker.is_none() {
                        div { class: "ast-empty",
                            p { class: "ast-empty-title", "No financial assets yet" }
                            p { class: "ast-muted", "Prepared financial assets will appear here as soon as they arrive." }
                        }
                    }
                    if available && total > 0 {
                        label { class: "ast-form-label", r#for: "ast-financial-search",
                            "Search financial assets"
                            input {
                                id: "ast-financial-search",
                                class: "ast-input",
                                value: "{term_now}",
                                oninput: move |event| {
                                    term.set(event.value());
                                    shown.set(LIST_PAGE_SIZE);
                                },
                            }
                        }
                        label { class: "ast-form-label", r#for: "ast-financial-status",
                            "Status"
                            select {
                                id: "ast-financial-status",
                                class: "ast-input",
                                value: "{status_now}",
                                onchange: move |event| {
                                    status.set(event.value());
                                    shown.set(LIST_PAGE_SIZE);
                                },
                                option { value: "", "All statuses" }
                                for option in statuses.clone() {
                                    option { key: "fst-{option}", value: "{option}", "{option}" }
                                }
                            }
                        }
                    }
                    if available && total > 0 && filtered_total == 0 {
                        div { class: "ast-empty",
                            p { class: "ast-empty-title", "No financial assets match these filters" }
                            p { class: "ast-muted", "Try another search or filter." }
                        }
                    }
                    div { class: "ast-rows",
                        for row in rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                                aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| picked.set(Some(row.id.clone())),
                                span {
                                    span { class: "ast-row-title", "{row.title}" }
                                    span { class: "ast-row-sub", "{row.sub}" }
                                }
                                span { class: "ast-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    if available && has_next_page(filtered_total, shown_now) {
                        div { class: "ast-more",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                onclick: move |_| {
                                    let next = next_shown(filtered_total, *shown.read());
                                    shown.set(next);
                                },
                                "Load next page"
                            }
                            p { class: "ast-muted", "Showing {visible} of {filtered_total}" }
                        }
                    }
                    match view((*got).as_ref()) {
                        View::Ready(page) => rsx! { {prerequisites_view(&page.prerequisites)} },
                        _ => rsx! {},
                    }
                }
            }
            match view((*got).as_ref()) {
                View::Ready(page) => rsx! {
                    section { class: "ast-card", aria_label: "Prepare financial asset",
                        FinancialCreatePanel {
                            port: AssignPort(create_port.clone()),
                            page: page.clone(),
                            prefix: "list",
                            on_saved: refresh_all,
                        }
                    }
                    section { class: "ast-card", aria_label: "Posting setup",
                        FinancialSetupPanel {
                            port: AssignPort(setup_port.clone()),
                            prerequisites: page.prerequisites.clone(),
                            on_saved: refresh_all,
                        }
                    }
                },
                _ => rsx! {},
            }
            if *scope_denied.read() {
                {record_unavailable_block()}
            }
            if let Some(_id) = &want {
                section { class: "ast-card", aria_label: "Financial asset record",
                    div { class: "ast-detail-head",
                        h2 { class: "ast-h2", "{heading}" }
                        button {
                            class: "ast-btn ast-btn-ghost ast-clear",
                            onclick: move |_| picked.set(None),
                            "Clear"
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => {
                            if record_unavailable(error) {
                                record_unavailable_block()
                            } else {
                                financial_fail_block(error, retry_record)
                            }
                        },
                        View::Ready(Some(detail)) if selected_financial_detail(&want, (*got_record).as_ref()).is_some() => rsx! {
                            {financial_detail_view(
                                &holding_slug,
                                register_prompt_trusted(detail_page.as_ref(), detail),
                                detail,
                            )}
                            FinancialDetailPanel {
                                key: "financial-actions-{detail.detail.id}-v{detail.detail.version}",
                                port: AssignPort(detail_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_all,
                            }
                            FinancialDisposalPanel {
                                key: "financial-disposal-{detail.detail.id}-v{detail.detail.version}",
                                port: AssignPort(detail_port.clone()),
                                view: detail.clone(),
                                prefix: "list",
                                on_saved: refresh_all,
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Ready(None) => record_unavailable_block(),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FinancialRecord(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let scope = port_scope(&holding_slug, &port, &id);
    rsx! {
        FinancialRecordBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
            id,
        }
    }
}

#[component]
fn FinancialRecordBodyView(port: AssignPort, holding_slug: String, id: String) -> Element {
    FinancialRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn FinancialRecordBody(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let want = id.clone();
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        let want = want.clone();
        async move { p.get_financial_detail(&want).await }
    });
    let page = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.list_financial().await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut r = record;
        r.restart();
        let mut p = page;
        p.restart();
    }
    let got = record.read();
    let got_page = page.read();
    let detail_page = match view((*got_page).as_ref()) {
        View::Ready(ready) => Some(ready.clone()),
        _ => None,
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut p = page;
        p.restart();
    });
    let detail_port = port.clone();
    let heading = record_heading(
        "Financial asset",
        &id,
        selected_financial_detail(&Some(id.clone()), (*got).as_ref()).is_some(),
    );
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Financial asset", &holding_slug)}
            section { class: "ast-card", aria_label: "Financial asset record",
                h2 { class: "ast-h2", "{heading}" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => {
                        if record_unavailable(error) {
                            record_unavailable_block()
                        } else {
                            financial_fail_block(error, retry)
                        }
                    },
                    View::Ready(Some(detail)) if selected_financial_detail(&Some(id.clone()), (*got).as_ref()).is_some() => rsx! {
                        {financial_detail_view(&holding_slug, detail.detail.id == id && register_prompt_trusted(detail_page.as_ref(), detail), detail)}
                        FinancialDetailPanel {
                            key: "financial-actions-{detail.detail.id}-v{detail.detail.version}",
                            port: AssignPort(detail_port.clone()),
                            view: detail.clone(),
                            on_saved: retry,
                        }
                        FinancialDisposalPanel {
                            key: "financial-disposal-{detail.detail.id}-v{detail.detail.version}",
                            port: AssignPort(detail_port.clone()),
                            view: detail.clone(),
                            prefix: "record",
                            on_saved: retry,
                        }
                    },
                    View::Ready(Some(_)) => record_unavailable_block(),
                    View::Ready(None) => record_unavailable_block(),
                }
            }
        }
    }
}
