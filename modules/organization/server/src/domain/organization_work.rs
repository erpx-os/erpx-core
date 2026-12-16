//! Organization-change work projection rules.
//!
//! Byte-exact Rust port of the retained TypeScript domain
//! (`domain/organization-work.ts`): the Holding-scope read gate and the
//! work-item mapper. The module performs no I/O; the application layer
//! supplies the fresh-assignment fact and the change rows.
use crate::domain::organization_nodes::{
    NodeChangeAction, NodeChangeState, NodeLifecycleKind,
};
use serde::Serialize;

/// One retained `organization_node_changes` row the work read projects,
/// plus the SQL-computed `same_requester` fact (`iam_same_person`).
#[derive(Clone, Debug, PartialEq)]
pub struct OrganizationChangeWorkRow {
    pub id: String,
    pub company_id: String,
    pub action: NodeChangeAction,
    pub node_kind: NodeLifecycleKind,
    pub display_name: String,
    pub state: NodeChangeState,
    pub requested_by: String,
    pub reason: String,
    pub review_reason: Option<String>,
    pub updated_at: i64,
    pub same_requester: bool,
}

/// Retained queue vocabulary (`completed`/`todo`/`waiting`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OrganizationChangeWorkQueue {
    Completed,
    Todo,
    Waiting,
}

impl OrganizationChangeWorkQueue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Todo => "todo",
            Self::Waiting => "waiting",
        }
    }
}

/// The exact presentation row of the retained work mapper.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OrganizationChangeWorkItem {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: &'static str,
    pub updated_at: i64,
    pub queue: &'static str,
    pub can_act: bool,
    pub responsible_queue: &'static str,
    pub next_action: &'static str,
    pub blocker: Option<&'static str>,
    pub relationships: Vec<&'static str>,
}

/// Retained `canReadOrganizationChangeScope`: the reader holds
/// `organization.manage` on a Holding assignment in a Holding scope.
pub fn can_read_organization_change_scope(
    can_manage: bool,
    assignment_scope: &str,
    scope_kind: &str,
) -> bool {
    can_manage && assignment_scope == "holding" && scope_kind == "holding"
}

/// Retained `organizationChangeHref`: a `URLSearchParams` query plus an
/// `encodeURIComponent` fragment anchor.
pub fn organization_change_href(id: &str, company_id: &str) -> String {
    format!(
        "/people/organization?view=legacy&company={}&tab=changes&changeId={}#organization-change-{}",
        form_encode(company_id),
        form_encode(id),
        component_encode(id),
    )
}

/// `URLSearchParams` serialization: space becomes `+`; alphanumerics and
/// `* - . _` stay literal; every other byte is percent-encoded.
fn form_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b' ' => out.push('+'),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// `encodeURIComponent`: alphanumerics and `- _ . ! ~ * ' ( )` stay
/// literal; every other byte is percent-encoded.
fn component_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Byte-exact Rust port of the retained `organizationChangeWorkItems`.
/// `same_person` is the retained `authority.samePerson` predicate.
pub fn organization_change_work_items(
    rows: &[OrganizationChangeWorkRow],
    user_id: &str,
    same_person: &dyn Fn(&str) -> bool,
) -> Vec<OrganizationChangeWorkItem> {
    rows.iter()
        .map(|change| {
            let own = change.requested_by == user_id;
            let review = change.state == NodeChangeState::Submitted
                && !change.same_requester
                && !same_person(&change.requested_by);
            let correct =
                own && matches!(change.state, NodeChangeState::Draft | NodeChangeState::Rejected);
            let completed = matches!(
                change.state,
                NodeChangeState::Applied | NodeChangeState::Cancelled
            );
            let (queue, responsible_queue, next_action) = if completed {
                (
                    OrganizationChangeWorkQueue::Completed,
                    "Company HR",
                    "Read the retained decision history",
                )
            } else if review {
                (
                    OrganizationChangeWorkQueue::Todo,
                    "Independent Company HR administrator",
                    "Review the proposed organization change",
                )
            } else if correct {
                (
                    OrganizationChangeWorkQueue::Todo,
                    "Requester",
                    "Correct and submit the organization change",
                )
            } else {
                (
                    OrganizationChangeWorkQueue::Waiting,
                    if change.state == NodeChangeState::Submitted {
                        "Independent Company HR administrator"
                    } else {
                        "Requester"
                    },
                    "Wait for independent Company HR review",
                )
            };
            OrganizationChangeWorkItem {
                id: change.id.clone(),
                kind: "organization_change",
                title: format!(
                    "{} {}: {}",
                    change.action.as_str(),
                    change.node_kind.as_str(),
                    change.display_name
                ),
                detail: change
                    .review_reason
                    .clone()
                    .unwrap_or_else(|| change.reason.clone()),
                href: organization_change_href(&change.id, &change.company_id),
                status: change.state.as_str(),
                updated_at: change.updated_at,
                queue: queue.as_str(),
                can_act: review || correct,
                responsible_queue,
                next_action,
                blocker: (change.state == NodeChangeState::Submitted && !review).then_some(
                    "An independent Company HR administrator must review this request.",
                ),
                relationships: if own {
                    vec!["requested"]
                } else if review {
                    vec!["approval"]
                } else {
                    vec!["team"]
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(state: NodeChangeState, requested_by: &str) -> OrganizationChangeWorkRow {
        OrganizationChangeWorkRow {
            id: "change-1".into(),
            company_id: "company-1".into(),
            action: NodeChangeAction::Create,
            node_kind: NodeLifecycleKind::Branch,
            display_name: "North".into(),
            state,
            requested_by: requested_by.into(),
            reason: "Open a northern branch.".into(),
            review_reason: None,
            updated_at: 2,
            same_requester: false,
        }
    }

    #[test]
    fn scope_requires_manage_and_holding_on_both_facts() {
        assert!(can_read_organization_change_scope(true, "holding", "holding"));
        assert!(!can_read_organization_change_scope(false, "holding", "holding"));
        assert!(!can_read_organization_change_scope(true, "branch", "holding"));
        assert!(!can_read_organization_change_scope(true, "holding", "branch"));
    }

    #[test]
    fn href_routes_to_the_company_change_section() {
        assert_eq!(
            organization_change_href("change-1", "company-1"),
            "/people/organization?view=legacy&company=company-1&tab=changes&changeId=change-1#organization-change-change-1"
        );
        assert_eq!(
            organization_change_href("a/b c", "co&x"),
            "/people/organization?view=legacy&company=co%26x&tab=changes&changeId=a%2Fb+c#organization-change-a%2Fb%20c"
        );
    }

    #[test]
    fn submitted_change_reviews_for_an_independent_reader() {
        let items = organization_change_work_items(
            &[row(NodeChangeState::Submitted, "requester")],
            "reviewer",
            &|_| false,
        );
        let item = &items[0];
        assert_eq!(item.kind, "organization_change");
        assert_eq!(item.title, "create branch: North");
        assert_eq!(item.detail, "Open a northern branch.");
        assert_eq!(item.queue, "todo");
        assert!(item.can_act);
        assert_eq!(item.responsible_queue, "Independent Company HR administrator");
        assert_eq!(item.next_action, "Review the proposed organization change");
        assert_eq!(item.blocker, None);
        assert_eq!(item.relationships, ["approval"]);
    }

    #[test]
    fn own_draft_corrects_and_completed_change_leaves_the_queue() {
        let draft = organization_change_work_items(
            &[row(NodeChangeState::Draft, "me")],
            "me",
            &|_| false,
        );
        assert_eq!(draft[0].queue, "todo");
        assert!(draft[0].can_act);
        assert_eq!(draft[0].responsible_queue, "Requester");
        assert_eq!(
            draft[0].next_action,
            "Correct and submit the organization change"
        );
        assert_eq!(draft[0].relationships, ["requested"]);

        let applied = organization_change_work_items(
            &[row(NodeChangeState::Applied, "me")],
            "me",
            &|_| false,
        );
        assert_eq!(applied[0].queue, "completed");
        assert!(!applied[0].can_act);
        assert_eq!(applied[0].responsible_queue, "Company HR");
        assert_eq!(
            applied[0].next_action,
            "Read the retained decision history"
        );
    }

    #[test]
    fn same_requester_blocks_review_and_keeps_the_reason_fallback() {
        let mut change = row(NodeChangeState::Submitted, "requester");
        change.same_requester = true;
        change.review_reason = Some(String::new());
        let items = organization_change_work_items(&[change], "reviewer", &|_| false);
        let item = &items[0];
        assert_eq!(item.queue, "waiting");
        assert!(!item.can_act);
        assert_eq!(item.detail, "");
        assert_eq!(
            item.blocker,
            Some("An independent Company HR administrator must review this request.")
        );
        assert_eq!(item.relationships, ["team"]);
    }
}
