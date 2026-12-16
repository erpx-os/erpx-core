//! First step of Records requestAccess. This evaluates no authorization.
use erpx_workflow_server::public::source_ordered_json::SourceOrderedJson;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RfqPriorReviewer {
    Yes,
    No,
    JsonSyntax,
    PropertyTypeError,
}

/// The last requestAccess fallback after own/owner/member/approver are false.
/// Preserve `decisions?.some` short circuit, including null element errors.
pub(crate) fn rfq_prior_reviewer(
    approval_json: &str,
    same_person: impl Fn(&str) -> bool,
) -> RfqPriorReviewer {
    use RfqPriorReviewer::*;
    let approval = match SourceOrderedJson::parse(approval_json) {
        Ok(value) => value,
        Err(_) => return JsonSyntax,
    };
    let saved = approval.root();
    if saved.kind() == "null" {
        return PropertyTypeError;
    }
    if let Some(decisions) = saved.property("decisions").filter(|v| v.kind() != "null") {
        let Some(len) = decisions.array_len() else {
            return PropertyTypeError;
        };
        for index in 0..len {
            let entry = decisions.element(index).expect("array index");
            if entry.kind() == "null" {
                return PropertyTypeError;
            }
            if let Some(user) = entry.property("userId").and_then(|v| v.utf16())
                && String::from_utf16(user)
                    .ok()
                    .is_some_and(|id| same_person(&id))
                {
                    return Yes;
                }
        }
    }
    if saved
        .property("decidedBy")
        .and_then(|v| v.utf16())
        .and_then(|s| String::from_utf16(s).ok())
        .is_some_and(|id| same_person(&id))
    {
        Yes
    } else {
        No
    }
}
