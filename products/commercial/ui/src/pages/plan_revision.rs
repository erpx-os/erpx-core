use crate::port::{CatalogError, CatalogWorkspace, ReviseInput, latest_revision, revise_error};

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
}
