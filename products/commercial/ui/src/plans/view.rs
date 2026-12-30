use crate::port::CatalogError;

use super::revise::ReviseInput;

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
