use erpx_client::wire::command_key;

use crate::port::{CatalogError, CatalogPlan, CatalogWorkspace, PLAN_IDS};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviseIntent {
    pub input: ReviseInput,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviseView {
    Hidden,
    NoAccount,
    Ready,
    Sending,
    Recorded,
    Failed(CatalogError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviseInput {
    pub expected_version: i64,
    pub reason: String,
    pub plan_id: String,
    pub support_satang: i64,
    pub plan_revision: i64,
}

pub fn latest_revision(plans: &[CatalogPlan], plan_id: &str) -> Option<i64> {
    plans
        .iter()
        .filter(|plan| plan.id == plan_id)
        .map(|plan| plan.revision)
        .max()
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(|character: char| {
        matches!(character, '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
    })
}

pub fn revise_error(input: &ReviseInput) -> Option<CatalogError> {
    let invalid = |message: &str| Some(CatalogError::Invalid(message.to_owned()));
    if input.expected_version < 0 {
        return invalid("Refresh the billing workspace, then try again.");
    }
    let reason = js_trim(&input.reason);
    if reason.chars().count() < 3 || reason.chars().count() > 1000 {
        return invalid("Enter a reason with at least 3 characters before saving.");
    }
    if reason
        .chars()
        .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        return invalid("Enter a reason with at least 3 characters before saving.");
    }
    if !PLAN_IDS.contains(&input.plan_id.as_str()) {
        return invalid("Choose the plan and new Support price.");
    }
    if !(0..=100_000_000).contains(&input.support_satang) {
        return invalid("Enter a Support price between 0 and 100000000 satang.");
    }
    if input.plan_id == "infrastructure" && input.support_satang != 0 {
        return Some(CatalogError::Conflict(
            "Infrastructure Only must have zero Support.".to_owned(),
        ));
    }
    if input.plan_revision < 1 {
        return invalid("Refresh the catalog plans, then review the latest price.");
    }
    None
}

pub fn revise_body(input: &ReviseInput) -> Result<String, CatalogError> {
    if let Some(error) = revise_error(input) {
        return Err(error);
    }
    Ok(serde_json::json!({
        "version": input.expected_version,
        "reason": js_trim(&input.reason),
        "planId": input.plan_id,
        "supportSatang": input.support_satang,
        "planRevision": input.plan_revision,
    })
    .to_string())
}

pub fn revise_key(input: &ReviseInput) -> String {
    command_key(
        "commercial-catalog-plan-revise",
        &[
            input.plan_id.as_str(),
            &input.plan_revision.to_string(),
            &input.support_satang.to_string(),
            &input.expected_version.to_string(),
            js_trim(&input.reason),
        ],
    )
}

pub fn revise_view(
    can_manage: bool,
    account_version: Option<i64>,
    intent: Option<&ReviseIntent>,
    local: Option<&CatalogError>,
    result: Option<&Result<Option<String>, CatalogError>>,
) -> ReviseView {
    if let Some(error) = local {
        return ReviseView::Failed(error.clone());
    }
    if let Some(intent) = intent {
        return match result {
            None => ReviseView::Sending,
            Some(Ok(Some(key))) if key == &intent.key => ReviseView::Recorded,
            Some(Ok(_)) => ReviseView::Failed(CatalogError::Unavailable(
                "The catalog plan revision was not recorded. Refresh and try again.".into(),
            )),
            Some(Err(error)) => ReviseView::Failed(error.clone()),
        };
    }
    if !can_manage {
        return ReviseView::Hidden;
    }
    if account_version.is_none() {
        return ReviseView::NoAccount;
    }
    ReviseView::Ready
}

pub fn amount_satang(text: &str) -> Option<i64> {
    let parsed: i64 = text.trim().parse().ok()?;
    (0..=100_000_000).contains(&parsed).then_some(parsed)
}

pub(crate) fn revise_input_for(
    workspace: &CatalogWorkspace,
    plan_id: &str,
    amount: &str,
    reason: &str,
) -> Result<ReviseInput, CatalogError> {
    let support_satang = amount_satang(amount).ok_or_else(|| {
        CatalogError::Invalid("Enter the Support price in satang as a whole number.".into())
    })?;
    let plan_revision = latest_revision(&workspace.plans, plan_id).ok_or_else(|| {
        CatalogError::Invalid("Refresh the catalog plans, then try again.".into())
    })?;
    let expected_version = workspace.account_version.ok_or_else(|| {
        CatalogError::Invalid(
            "No billing account is available for this workspace, so a plan revision cannot be published."
                .into(),
        )
    })?;
    let input = ReviseInput {
        expected_version,
        reason: reason.to_owned(),
        plan_id: plan_id.to_owned(),
        support_satang,
        plan_revision,
    };
    match revise_error(&input) {
        Some(error) => Err(error),
        None => Ok(input),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::CatalogPlan;

    #[test]
    fn revise_input_rejects_workspace_without_account_version() {
        let workspace = CatalogWorkspace {
            plans: vec![CatalogPlan {
                id: "priority".into(),
                revision: 2,
                name: "Priority".into(),
                support_satang: 180_000,
                effective_month: "2026-02".into(),
            }],
            account_version: None,
            can_manage: true,
        };
        let outcome = revise_input_for(
            &workspace,
            "priority",
            "180000",
            "Independent reviewed plan revision",
        );
        assert!(matches!(
            outcome,
            Err(CatalogError::Invalid(ref message))
                if message.as_str() == "No billing account is available for this workspace, so a plan revision cannot be published."
        ));
    }

    #[test]
    fn revise_reason_rejects_disallowed_controls_but_allows_newline_tab_and_carriage_return() {
        fn input(reason: &str) -> ReviseInput {
            ReviseInput {
                expected_version: 3,
                reason: reason.to_owned(),
                plan_id: "priority".to_owned(),
                support_satang: 180_000,
                plan_revision: 2,
            }
        }
        assert_eq!(revise_error(&input("abc\ndef\rghi\tjkl")), None);
        let rejected = Some(CatalogError::Invalid(
            "Enter a reason with at least 3 characters before saving.".to_owned(),
        ));
        for reason in ["abc\u{0007}def", "abc\u{001b}[31mdef", "abc\u{007f}def"] {
            assert_eq!(revise_error(&input(reason)), rejected);
        }
    }
}
