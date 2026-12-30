use crate::port::{Config, FormError, Receipt, Submission};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub config: Config,
    pub form_version: i64,
    pub submission: Submission,
    pub key: String,
    pub edits: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    Ready,
    Sending,
    Uncertain(FormError),
    Failed(FormError),
    Recorded(Receipt, bool),
}

pub fn view_for(
    attempt: Option<&Attempt>,
    result: Option<&Result<Option<Receipt>, FormError>>,
    edits: u64,
) -> View {
    let Some(attempt) = attempt else {
        return View::Ready;
    };
    match result {
        None | Some(Ok(None)) => View::Sending,
        Some(Ok(Some(receipt))) => View::Recorded(receipt.clone(), edits == attempt.edits),
        Some(Err(error)) if error.retryable() => View::Uncertain(error.clone()),
        Some(Err(error)) => View::Failed(error.clone()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptPlan {
    Replay,
    Mint,
    Blocked,
}

pub fn attempt_plan(view: &View, same: bool) -> AttemptPlan {
    match view {
        View::Uncertain(_) if same => AttemptPlan::Replay,
        View::Uncertain(_) => AttemptPlan::Blocked,
        View::Recorded(_, _) if same => AttemptPlan::Replay,
        View::Sending => AttemptPlan::Blocked,
        _ => AttemptPlan::Mint,
    }
}

pub fn version_altered(attempt: Option<&Attempt>, version_now: i64) -> bool {
    attempt.is_some_and(|current| current.form_version != version_now)
}

pub fn uncertain_text(view: &View, altered: bool) -> Option<&'static str> {
    match view {
        View::Uncertain(_) if altered => Some(
            "The result is uncertain. Retry sends the exact submitted request. This form has changed since that request was sent, so a new request cannot be sent yet. Retry the submitted request to get a definite result first; your newer details are still here.",
        ),
        View::Uncertain(_) => {
            Some("The result is uncertain. Retry sends the exact submitted request.")
        }
        _ => None,
    }
}

pub fn blocked_text(view: &View, altered: bool) -> &'static str {
    match view {
        View::Uncertain(_) if altered => {
            "Retry the submitted request first. This form has changed since it was sent, and its result is still unconfirmed. Your newer details are still here."
        }
        _ => "Retry the submitted request first. Your newer details are still here.",
    }
}

pub fn same_form(left: &Config, right: &Config) -> bool {
    left.base_url == right.base_url
        && left.holding_slug == right.holding_slug
        && left.form_id == right.form_id
}

pub fn held_attempt(view: &View, attempt: Option<&Attempt>) -> Option<Attempt> {
    match view {
        View::Sending | View::Uncertain(_) => attempt.cloned(),
        _ => None,
    }
}

pub fn stash_held(list: &mut Vec<Attempt>, attempt: Attempt) {
    list.retain(|other| !same_form(&other.config, &attempt.config));
    list.push(attempt);
}

pub fn unstash_held(list: &mut Vec<Attempt>, config: &Config) -> Option<Attempt> {
    let found = list
        .iter()
        .position(|other| same_form(&other.config, config))?;
    Some(list.remove(found))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub config: Config,
    pub contact_name: String,
    pub contact_detail: String,
    pub brief: String,
    pub consent: bool,
    pub edits: u64,
}

pub fn held_draft(view: &View, draft: &Draft) -> Option<Draft> {
    match view {
        View::Sending | View::Uncertain(_) => None,
        View::Recorded(_, true) => None,
        _ if draft.edits > 0 => Some(draft.clone()),
        _ => None,
    }
}

pub fn held_draft_for(view: &View, draft: &Draft, held: Option<&Attempt>) -> Option<Draft> {
    match held {
        Some(attempt) if draft.edits > attempt.edits => Some(draft.clone()),
        Some(_) => None,
        None => held_draft(view, draft),
    }
}

pub fn stash_draft(list: &mut Vec<Draft>, draft: Draft) {
    list.retain(|other| !same_form(&other.config, &draft.config));
    list.push(draft);
}

pub fn unstash_draft(list: &mut Vec<Draft>, config: &Config) -> Option<Draft> {
    let found = list
        .iter()
        .position(|other| same_form(&other.config, config))?;
    Some(list.remove(found))
}

pub fn effective_view(
    attempt: Option<&Attempt>,
    result: Option<&Result<Option<Receipt>, FormError>>,
    edits: u64,
    held: Option<&FormError>,
) -> View {
    let view = view_for(attempt, result, edits);
    let Some(error) = held else {
        return view;
    };
    if attempt.is_none() {
        return view;
    }
    match view {
        View::Sending => View::Uncertain(error.clone()),
        View::Failed(latest)
            if matches!(
                latest,
                FormError::Gone(_) | FormError::NotReady(_) | FormError::PresentationInvalid(_)
            ) =>
        {
            View::Uncertain(latest)
        }
        other => other,
    }
}

pub fn fail_reload(error: &FormError) -> bool {
    matches!(
        error,
        FormError::Conflict(_)
            | FormError::Gone(_)
            | FormError::NotReady(_)
            | FormError::PresentationInvalid(_)
    )
}

pub fn fail_hint(error: &FormError) -> Option<&'static str> {
    match error {
        FormError::RateLimited(_) => Some(
            "Too many submissions. Wait a moment, then try again. Your details are still here.",
        ),
        FormError::Campaign(_) => {
            Some("This link's campaign is no longer available. Your details are still here.")
        }
        FormError::NoBranch(_) => {
            Some("This form is not accepting requests right now. Your details are still here.")
        }
        FormError::Gone(_) => {
            Some("This form is no longer available. Your details are still here.")
        }
        FormError::NotReady(_) => Some(
            "This form is not ready to receive requests right now. Your details are still here.",
        ),
        FormError::PresentationInvalid(_) => {
            Some("This form is unavailable right now. Your details are still here.")
        }
        _ => None,
    }
}

pub fn fail_campaign(error: &FormError) -> bool {
    matches!(error, FormError::Campaign(_))
}

pub fn can_send_another(view: &View) -> bool {
    matches!(view, View::Recorded(_, true))
}
