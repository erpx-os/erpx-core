use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeSet;

pub const KINDS: [&str; 4] = ["all", "crm", "followups", "documents"];

pub const CRM_LABEL: &str = "CRM activities";
pub const FOLLOWUP_LABEL: &str = "Customer follow-ups";
pub const DOCUMENT_LABEL: &str = "Sales documents";

pub fn kind_invalid() -> BusinessError {
    BusinessError::invalid("SALES_TASK_KIND_INVALID", "Choose an available task type.")
}

pub fn access_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "SALES_TASK_ACCESS_DENIED",
        "This task type is not available in your workspace.",
    )
}

pub fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "SALES_TODAY_REQUEST_INVALID",
        "Review the sales today request.",
    )
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SalesTodayAccess {
    pub pipeline: bool,
    pub documents: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SalesTodayQuery {
    pub kind: String,
    pub owner: String,
    pub status: String,
    pub search: String,
    pub order_id: Option<String>,
}

impl Default for SalesTodayQuery {
    fn default() -> Self {
        Self {
            kind: "all".to_owned(),
            owner: String::new(),
            status: String::new(),
            search: String::new(),
            order_id: None,
        }
    }
}

pub fn validate_kind_access(
    query: &SalesTodayQuery,
    access: SalesTodayAccess,
) -> Result<(), BusinessError> {
    if !KINDS.contains(&query.kind.as_str()) {
        return Err(kind_invalid());
    }
    if matches!(query.kind.as_str(), "crm" | "followups") && !access.pipeline {
        return Err(access_denied());
    }
    if query.kind == "documents" && !access.documents {
        return Err(access_denied());
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SalesTodayWorkItem {
    pub id: String,
    pub work_type: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub queue: String,
    pub responsible_queue: Option<String>,
    pub next_action: Option<String>,
    pub due_at: Option<i64>,
    pub blocker: Option<String>,
    pub updated_at: i64,
    pub relationships: Vec<String>,
}

impl SalesTodayWorkItem {
    pub fn to_wire(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "type": self.work_type,
            "title": self.title,
            "detail": self.detail,
            "href": self.href,
            "status": self.status,
            "queue": self.queue,
            "responsibleQueue": self.responsible_queue,
            "nextAction": self.next_action,
            "dueAt": self.due_at,
            "blocker": self.blocker,
            "updatedAt": self.updated_at,
            "relationships": self.relationships,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SalesTodayView {
    pub items: Vec<SalesTodayWorkItem>,
    pub unavailable: Vec<String>,
    pub observed_at: i64,
    pub can_create_followup: bool,
    pub can_read_crm: bool,
    pub can_read_documents: bool,
}

impl SalesTodayView {
    pub fn to_wire(&self) -> Value {
        serde_json::json!({
            "items": self.items.iter().map(SalesTodayWorkItem::to_wire).collect::<Vec<_>>(),
            "unavailable": self.unavailable,
            "observedAt": self.observed_at,
            "canCreateFollowup": self.can_create_followup,
            "canReadCrm": self.can_read_crm,
            "canReadDocuments": self.can_read_documents,
        })
    }
}

pub type SalesTodaySource = (String, Result<Vec<SalesTodayWorkItem>, BusinessError>);

pub fn aggregate_today(
    access: SalesTodayAccess,
    can_sell: bool,
    query: &SalesTodayQuery,
    sources: Vec<SalesTodaySource>,
    allowed_followups: Option<&BTreeSet<String>>,
    now_ms: i64,
) -> SalesTodayView {
    let team = query.owner == "team";
    let all = query.status == "all";
    let search = query.search.trim().to_lowercase();
    let mut unavailable = Vec::new();
    let mut items = Vec::new();
    for (label, source) in sources {
        match source {
            Ok(rows) => items.extend(rows),
            Err(_) => unavailable.push(label),
        }
    }
    items.retain(|item| {
        if let Some(allowed) = allowed_followups
            && item.work_type == "customer_followup"
            && !allowed.contains(&item.id)
        {
            return false;
        }
        if !all && item.queue == "completed" {
            return false;
        }
        if !team
            && !item
                .relationships
                .iter()
                .any(|relation| matches!(relation.as_str(), "requested" | "assigned" | "approval"))
        {
            return false;
        }
        if !search.is_empty() {
            let haystack = format!(
                "{} {} {}",
                item.title,
                item.next_action.as_deref().unwrap_or("undefined"),
                item.responsible_queue.as_deref().unwrap_or("undefined")
            )
            .to_lowercase();
            if !haystack.contains(&search) {
                return false;
            }
        }
        true
    });
    items.sort_by(|left, right| {
        left.due_at
            .unwrap_or(i64::MAX)
            .cmp(&right.due_at.unwrap_or(i64::MAX))
            .then_with(|| right.updated_at.cmp(&left.updated_at))
            .then_with(|| left.id.cmp(&right.id))
    });
    SalesTodayView {
        items,
        unavailable,
        observed_at: now_ms,
        can_create_followup: access.pipeline && can_sell,
        can_read_crm: access.pipeline,
        can_read_documents: access.documents,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, work_type: &str, queue: &str) -> SalesTodayWorkItem {
        SalesTodayWorkItem {
            id: id.to_owned(),
            work_type: work_type.to_owned(),
            title: format!("Title {id}"),
            detail: "Detail".to_owned(),
            href: format!("/{id}"),
            status: "open".to_owned(),
            queue: queue.to_owned(),
            responsible_queue: Some("Sales team".to_owned()),
            next_action: Some("Call customer".to_owned()),
            due_at: None,
            blocker: None,
            updated_at: 100,
            relationships: vec!["team".to_owned()],
        }
    }

    fn query() -> SalesTodayQuery {
        SalesTodayQuery {
            kind: "all".to_owned(),
            owner: "team".to_owned(),
            status: "open".to_owned(),
            search: String::new(),
            order_id: None,
        }
    }

    #[test]
    fn kind_is_validated_before_the_access_gate() {
        let mut bad = query();
        bad.kind = "pipeline".to_owned();
        assert_eq!(
            validate_kind_access(&bad, SalesTodayAccess::default()),
            Err(kind_invalid())
        );
        let mut crm = query();
        crm.kind = "crm".to_owned();
        assert_eq!(
            validate_kind_access(&crm, SalesTodayAccess::default()),
            Err(access_denied())
        );
        let mut followups = query();
        followups.kind = "followups".to_owned();
        assert_eq!(
            validate_kind_access(
                &followups,
                SalesTodayAccess {
                    pipeline: false,
                    documents: true,
                },
            ),
            Err(access_denied())
        );
        let mut documents = query();
        documents.kind = "documents".to_owned();
        assert_eq!(
            validate_kind_access(
                &documents,
                SalesTodayAccess {
                    pipeline: true,
                    documents: false,
                },
            ),
            Err(access_denied())
        );
        assert!(validate_kind_access(&query(), SalesTodayAccess::default()).is_ok());
    }

    #[test]
    fn aggregate_filters_owner_status_order_link_and_search() {
        let mut own = item("f1", "customer_followup", "todo");
        own.relationships = vec!["assigned".to_owned()];
        own.next_action = Some("Call Northstar".to_owned());
        let team_only = item("o1", "order", "todo");
        let mut done = item("f2", "customer_followup", "completed");
        done.relationships = vec!["assigned".to_owned()];
        let mut other_followup = item("f3", "customer_followup", "waiting");
        other_followup.relationships = vec!["assigned".to_owned()];
        let allowed: BTreeSet<String> = ["f1".to_owned()].into_iter().collect();
        let view = aggregate_today(
            SalesTodayAccess {
                pipeline: true,
                documents: true,
            },
            true,
            &SalesTodayQuery {
                owner: "mine".to_owned(),
                search: " northstar ".to_owned(),
                ..query()
            },
            vec![
                (CRM_LABEL.to_owned(), Ok(vec![team_only.clone()])),
                (
                    FOLLOWUP_LABEL.to_owned(),
                    Ok(vec![own.clone(), done.clone(), other_followup]),
                ),
                (DOCUMENT_LABEL.to_owned(), Err(access_denied())),
            ],
            Some(&allowed),
            250,
        );
        assert_eq!(view.items, vec![own]);
        assert_eq!(view.unavailable, vec![DOCUMENT_LABEL.to_owned()]);
        assert_eq!(view.observed_at, 250);
        assert!(view.can_create_followup && view.can_read_crm && view.can_read_documents);
        let team_view = aggregate_today(
            SalesTodayAccess::default(),
            false,
            &SalesTodayQuery {
                status: "all".to_owned(),
                ..query()
            },
            vec![(FOLLOWUP_LABEL.to_owned(), Ok(vec![done, team_only]))],
            None,
            7,
        );
        assert_eq!(team_view.items.len(), 2);
        assert!(!team_view.can_create_followup);
        assert!(!team_view.can_read_crm && !team_view.can_read_documents);
    }

    #[test]
    fn aggregate_sorts_due_then_recency_then_id() {
        let mut late = item("b", "order", "todo");
        late.due_at = Some(200);
        late.updated_at = 1;
        let mut early_new = item("c", "order", "todo");
        early_new.due_at = Some(100);
        early_new.updated_at = 9;
        let mut early_old = item("a", "order", "todo");
        early_old.due_at = Some(100);
        early_old.updated_at = 9;
        let undated = item("d", "order", "todo");
        let view = aggregate_today(
            SalesTodayAccess::default(),
            false,
            &query(),
            vec![(
                DOCUMENT_LABEL.to_owned(),
                Ok(vec![late, undated, early_new, early_old]),
            )],
            None,
            0,
        );
        let ids: Vec<&str> = view.items.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["a", "c", "b", "d"]);
    }

    #[test]
    fn wire_shape_matches_the_today_contract() {
        let mut row = item("o1", "order", "todo");
        row.responsible_queue = None;
        row.next_action = None;
        row.blocker = Some("Waiting".to_owned());
        let view = SalesTodayView {
            items: vec![row],
            unavailable: vec![CRM_LABEL.to_owned()],
            observed_at: 250,
            can_create_followup: true,
            can_read_crm: true,
            can_read_documents: false,
        };
        let wire = view.to_wire();
        assert_eq!(wire["items"][0]["type"], "order");
        assert_eq!(wire["items"][0]["dueAt"], Value::Null);
        assert_eq!(wire["items"][0]["responsibleQueue"], Value::Null);
        assert_eq!(wire["items"][0]["nextAction"], Value::Null);
        assert_eq!(wire["items"][0]["blocker"], "Waiting");
        assert_eq!(wire["items"][0]["updatedAt"], 100);
        assert_eq!(wire["unavailable"][0], CRM_LABEL);
        assert_eq!(wire["observedAt"], 250);
        assert_eq!(wire["canCreateFollowup"], true);
        assert_eq!(wire["canReadDocuments"], false);
    }
}
