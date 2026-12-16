//! Portable CRM work-queue row policy (leads + activities).
//!
//! Native successor of the retained TypeScript `crmWork` composition
//! (`adapters/leads.ts` over `application/leads.ts` `work()`): the
//! lead half (`crmLeadWorkItems`, `domain/leads.ts`) had no Rust port,
//! while the activity half already landed in
//! [`crate::domain::activity_workspace::work_items`]. This module adds
//! the typed lead row + lead mapper and unifies both halves into one
//! entry shape carrying the fields the Work Projection binding needs,
//! including the `canAct` presence asymmetry of the retained mapping
//! (lead items always carry it; activity items carry it only after a
//! purchase stage rewrites them).
//!
//! Purchase stages stay explicit pure functions, mirroring the
//! retained adapter order: (1) the `sales.crm` history gate hides the
//! whole source ([`purchase_visible`], applied by the application
//! before reading); (2) the settle-existing drain rewrites
//! `canAct=false` and `todo→waiting` ([`drain_crm_work_entries`]);
//! (3) the per-record current-authority/purchase filter
//! (`filterCRMPurchasedWork`, executed by the binding over the
//! registered analytics work-filter plans) drops invisible rows and
//! rewrites the rest ([`filter_crm_work_entries`]). `new_work` was
//! never consulted by the retained `crmWork` overlay.
use crate::domain::activities_native::ActivityActor;
use crate::domain::activity_workspace::{CrmActivityRow, due_date_millis, work_items};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;

pub fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_WORK_SOURCE_INVALID",
        "The CRM work source is not available.",
    )
}

/// One lead/opportunity row as projected by the registered
/// `crm_rd_lead_records[_filtered]` plans (`SELECT l.*, v.id
/// opportunity_id, v.stage, …, v.close_date, …, owner_name,
/// owner_eligible`). Only the columns the retained work mapping reads
/// are retained; `owner_eligible` is the integer CASE witness.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CrmLeadWorkRow {
    pub id: String,
    pub opportunity_id: Option<String>,
    pub title: String,
    pub brief: String,
    pub status: String,
    pub stage: Option<String>,
    pub owner_id: String,
    pub owner_name: Option<String>,
    pub owner_eligible: i64,
    pub created_by: String,
    pub updated_at: i64,
    pub close_date: Option<String>,
    pub due_date: String,
}

impl CrmLeadWorkRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        let valid = !self.id.is_empty()
            && !self.title.is_empty()
            && !self.owner_id.is_empty()
            && !self.created_by.is_empty()
            && self.updated_at >= 0
            && matches!(self.status.as_str(), "open" | "disqualified" | "qualified")
            && self.stage.as_deref().is_none_or(|stage| {
                matches!(
                    stage,
                    "discovery" | "proposal" | "negotiation" | "won" | "lost"
                )
            });
        if valid { Ok(()) } else { Err(source_invalid()) }
    }

    /// Retained `closed`: disqualified lead, or opportunity won/lost.
    pub fn closed(&self) -> bool {
        self.status == "disqualified" || matches!(self.stage.as_deref(), Some("won") | Some("lost"))
    }
}

/// One unified CRM work entry (lead or activity), carrying every fact
/// the retained mappings emitted. `can_act` mirrors the retained
/// `canAct` key presence: always present for leads, absent for
/// activities until a purchase stage rewrites the entry.
///
/// Wire shape is the retained Work Projection `WorkItem` subset:
/// `kind` serialises as `type`, absent `canAct`/`actionKind` keys are
/// omitted (never emitted as `null`), while `blocker` keeps the
/// retained explicit `null` when there is no blocker.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrmWorkEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_act: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_kind: Option<&'static str>,
    pub responsible_queue: String,
    pub next_action: String,
    pub due_at: i64,
    pub blocker: Option<String>,
    pub relationships: Vec<&'static str>,
}

/// Byte-exact Rust port of the retained `crmLeadWorkItems` mapping for
/// one row. `can_sales` is the retained `commerce.sales` fact.
pub fn crm_lead_work_entry(row: &CrmLeadWorkRow, actor: &ActivityActor) -> CrmWorkEntry {
    let closed = row.closed();
    let can_act =
        !closed && row.owner_id == actor.user_id && actor.can_sales && row.owner_eligible > 0;
    let due = row.close_date.as_deref().unwrap_or(row.due_date.as_str());
    CrmWorkEntry {
        id: row.id.clone(),
        kind: "crm_lead",
        title: format!(
            "{} · {}",
            if row.opportunity_id.is_some() {
                "Opportunity"
            } else {
                "Lead"
            },
            row.title
        ),
        detail: row.brief.clone(),
        href: format!("/crm/{}", row.id),
        status: row.stage.clone().unwrap_or_else(|| row.status.clone()),
        updated_at: row.updated_at,
        queue: if closed {
            "completed"
        } else if can_act {
            "todo"
        } else {
            "waiting"
        },
        can_act: Some(can_act),
        action_kind: None,
        responsible_queue: row
            .owner_name
            .clone()
            .unwrap_or_else(|| "Assigned salesperson".to_owned()),
        next_action: if row.opportunity_id.is_some() {
            "Review quotation and next sales action".to_owned()
        } else {
            "Qualify customer needs or record disqualification".to_owned()
        },
        due_at: due_date_millis(due),
        blocker: if !closed && row.owner_eligible <= 0 {
            Some(
                "Assigned salesperson is no longer eligible; a sales manager must reassign with a reason"
                    .to_owned(),
            )
        } else {
            None
        },
        relationships: vec![if row.owner_id == actor.user_id {
            "assigned"
        } else if row.created_by == actor.user_id {
            "requested"
        } else {
            "team"
        }],
    }
}

/// Map one activity row through the landed `crmActivityWorkItems`
/// projection, preserving its retained `canAct` absence.
pub fn crm_activity_work_entry(row: &CrmActivityRow, actor: &ActivityActor) -> CrmWorkEntry {
    let item = work_items(std::slice::from_ref(row), actor)
        .into_iter()
        .next()
        .expect("one row maps to one activity item");
    CrmWorkEntry {
        id: item.id,
        kind: item.kind,
        title: item.title,
        detail: item.detail,
        href: item.href,
        status: item.status,
        updated_at: item.updated_at,
        queue: item.queue,
        can_act: None,
        action_kind: None,
        responsible_queue: item.responsible_queue,
        next_action: item.next_action,
        due_at: item.due_at,
        blocker: item.blocker,
        relationships: item.relationships,
    }
}

/// The retained `work()` concatenation order: lead items first (plan
/// order `updated_at DESC, id`), then activity items (plan order
/// `due_date, updated_at DESC`).
pub fn crm_work_entries(
    leads: &[CrmLeadWorkRow],
    activities: &[CrmActivityRow],
    actor: &ActivityActor,
) -> Vec<CrmWorkEntry> {
    leads
        .iter()
        .map(|row| crm_lead_work_entry(row, actor))
        .chain(
            activities
                .iter()
                .map(|row| crm_activity_work_entry(row, actor)),
        )
        .collect()
}

/// The `sales.crm` purchase facts the retained `crmWork` adapter
/// consulted (`crmSourceAccess`). `None` means enforcement disabled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CrmSalesPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// Retained history gate: a purchase without history contributes no
/// items at all, before any row is read.
pub fn purchase_visible(purchase: Option<&CrmSalesPurchase>) -> bool {
    purchase.is_none_or(|purchase| purchase.history)
}

/// Retained adapter drain stage: with a purchase that cannot settle
/// existing work, every entry loses its action (`canAct=false`,
/// adding the key to activity entries) and `todo` queues wait;
/// `completed`/`waiting` queues are unchanged.
pub fn drain_crm_work_entries(entries: &mut [CrmWorkEntry], purchase: Option<&CrmSalesPurchase>) {
    if purchase.is_some_and(|purchase| !purchase.settle_existing) {
        for entry in entries.iter_mut() {
            entry.can_act = Some(false);
            if entry.queue == "todo" {
                entry.queue = "waiting";
            }
        }
    }
}

/// Retained `filterCRMPurchasedWork` rewrite stage (enforced mode
/// only; the binding executes the registered analytics work-filter
/// plan and supplies its visible rows keyed by
/// `(kind_token, id)` with kind tokens `"lead"`/`"activity"` and the
/// plan's per-record `can_act`). Entries absent from `visible` drop;
/// visible entries keep untouched only when settle-existing is
/// purchased and the plan row is actionable; every other visible
/// entry is rewritten to not-actable: `canAct=false`,
/// `actionKind="work"`, queue `completed` stays else `waiting`,
/// next action `"Review retained CRM source"`, and `assigned`/
/// `approval` relationships removed.
pub fn filter_crm_work_entries(
    entries: Vec<CrmWorkEntry>,
    visible: &BTreeMap<(String, String), bool>,
    settle_existing: bool,
) -> Vec<CrmWorkEntry> {
    entries
        .into_iter()
        .filter_map(|mut entry| {
            let token = if entry.kind == "crm_lead" {
                "lead"
            } else {
                "activity"
            };
            let row_can_act = visible.get(&(token.to_owned(), entry.id.clone()))?;
            if settle_existing && *row_can_act {
                return Some(entry);
            }
            entry.can_act = Some(false);
            entry.action_kind = Some("work");
            if entry.queue != "completed" {
                entry.queue = "waiting";
            }
            entry.next_action = "Review retained CRM source".to_owned();
            entry
                .relationships
                .retain(|value| !matches!(*value, "assigned" | "approval"));
            Some(entry)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::activity_workspace::CrmActivityRow;

    fn actor() -> ActivityActor {
        ActivityActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            can_sales: true,
            can_manage: false,
            has_read: true,
            same_person_ids: vec![],
        }
    }

    fn lead(status: &str, stage: Option<&str>, owner: &str, eligible: i64) -> CrmLeadWorkRow {
        CrmLeadWorkRow {
            id: "lead-1".into(),
            opportunity_id: stage.map(|_| "opp-1".to_owned()),
            title: "Deal".into(),
            brief: "Brief".into(),
            status: status.into(),
            stage: stage.map(str::to_owned),
            owner_id: owner.into(),
            owner_name: Some("Owner Name".into()),
            owner_eligible: eligible,
            created_by: "owner".into(),
            updated_at: 100,
            close_date: Some("2026-12-24".into()),
            due_date: "2026-12-01".into(),
        }
    }

    fn activity(status: &str, owner: &str, eligible: i64) -> CrmActivityRow {
        CrmActivityRow {
            id: "act-1".into(),
            company_id: "company".into(),
            lead_id: "lead-1".into(),
            activity_type: "call".into(),
            subject: "Call".into(),
            details: "Discuss".into(),
            owner_id: owner.into(),
            due_date: "2026-11-20".into(),
            status: status.into(),
            outcome: None,
            version: 1,
            created_by: "owner".into(),
            created_at: 1,
            updated_at: 2,
            lead_title: "Deal".into(),
            lead_status: "open".into(),
            lead_stage: None,
            branch_id: "branch".into(),
            department_id: None,
            owner_name: Some("Owner Name".into()),
            owner_eligible: eligible,
        }
    }

    #[test]
    fn lead_entry_matches_crm_lead_work_items_exactly() {
        let shown = crm_lead_work_entry(&lead("open", Some("discovery"), "owner", 1), &actor());
        assert_eq!(shown.id, "lead-1");
        assert_eq!(shown.kind, "crm_lead");
        assert_eq!(shown.title, "Opportunity · Deal");
        assert_eq!(shown.detail, "Brief");
        assert_eq!(shown.href, "/crm/lead-1");
        assert_eq!(shown.status, "discovery");
        assert_eq!(shown.updated_at, 100);
        assert_eq!(shown.queue, "todo");
        assert_eq!(shown.can_act, Some(true));
        assert_eq!(shown.action_kind, None);
        assert_eq!(shown.responsible_queue, "Owner Name");
        assert_eq!(shown.next_action, "Review quotation and next sales action");
        // Opportunity close_date wins over the lead due_date.
        assert_eq!(shown.due_at, due_date_millis("2026-12-24"));
        assert_eq!(shown.blocker, None);
        assert_eq!(shown.relationships, ["assigned"]);

        let mut plain_row = lead("open", None, "owner", 1);
        plain_row.close_date = None;
        let plain = crm_lead_work_entry(&plain_row, &actor());
        assert_eq!(plain.title, "Lead · Deal");
        assert_eq!(plain.status, "open");
        // No opportunity close date: the lead due_date is used.
        assert_eq!(plain.due_at, due_date_millis("2026-12-01"));
        assert_eq!(
            plain.next_action,
            "Qualify customer needs or record disqualification"
        );
    }

    #[test]
    fn lead_closed_ineligible_and_team_states_match() {
        let won = crm_lead_work_entry(&lead("open", Some("won"), "owner", 1), &actor());
        assert_eq!(won.queue, "completed");
        assert_eq!(won.can_act, Some(false));
        assert_eq!(won.status, "won");

        let disqualified = crm_lead_work_entry(&lead("disqualified", None, "owner", 1), &actor());
        assert_eq!(disqualified.queue, "completed");
        assert_eq!(disqualified.can_act, Some(false));

        let stuck = crm_lead_work_entry(&lead("open", None, "stranger", 0), &actor());
        assert_eq!(stuck.queue, "waiting");
        assert_eq!(stuck.can_act, Some(false));
        assert_eq!(
            stuck.blocker.as_deref(),
            Some(
                "Assigned salesperson is no longer eligible; a sales manager must reassign with a reason"
            )
        );
        assert_eq!(stuck.relationships, ["requested"]);

        let team = crm_lead_work_entry(&lead("open", None, "stranger", 1), &actor());
        assert_eq!(team.relationships, ["requested"]);
        let mut other = actor();
        other.user_id = "reviewer".into();
        let team = crm_lead_work_entry(&lead("open", None, "stranger", 1), &other);
        assert_eq!(team.relationships, ["team"]);
        assert_eq!(team.queue, "waiting");
    }

    #[test]
    fn activity_entry_preserves_the_retained_can_act_absence() {
        let shown = crm_activity_work_entry(&activity("open", "owner", 1), &actor());
        assert_eq!(shown.kind, "crm_activity");
        assert_eq!(shown.queue, "todo");
        assert_eq!(shown.can_act, None);
        assert_eq!(shown.title, "CRM activity · Call");
        assert_eq!(shown.due_at, due_date_millis("2026-11-20"));

        let done = crm_activity_work_entry(&activity("completed", "owner", 1), &actor());
        assert_eq!(done.queue, "completed");
        assert_eq!(done.next_action, "Activity outcome recorded");
    }

    #[test]
    fn drain_and_filter_stages_match_the_retained_adapter() {
        let draining = CrmSalesPurchase {
            new_work: false,
            settle_existing: false,
            history: true,
        };
        assert!(purchase_visible(None));
        assert!(purchase_visible(Some(&draining)));
        assert!(!purchase_visible(Some(&CrmSalesPurchase {
            history: false,
            ..draining
        })));

        let mut entries = crm_work_entries(
            &[lead("open", Some("discovery"), "owner", 1)],
            &[
                activity("open", "owner", 1),
                activity("completed", "owner", 1),
            ],
            &actor(),
        );
        drain_crm_work_entries(&mut entries, Some(&draining));
        assert_eq!(entries[0].can_act, Some(false));
        assert_eq!(entries[0].queue, "waiting");
        // Retained drain adds canAct=false to activity items too;
        // completed queues stay completed.
        assert_eq!(entries[1].can_act, Some(false));
        assert_eq!(entries[1].queue, "waiting");
        assert_eq!(entries[2].can_act, Some(false));
        assert_eq!(entries[2].queue, "completed");

        // Filter stage: only kind/id pairs in the visible map survive.
        let visible: BTreeMap<(String, String), bool> = [
            (("lead".to_owned(), "lead-1".to_owned()), false),
            (("activity".to_owned(), "act-1".to_owned()), true),
        ]
        .into_iter()
        .collect();
        let kept = filter_crm_work_entries(entries, &visible, true);
        // Both act-1 rows share the id: the completed twin is rewritten
        // only when not settle-actionable; here the plan row is
        // actionable and settle is purchased, so twins keep untouched
        // (still drained by the earlier stage).
        assert_eq!(kept.len(), 3);
        assert_eq!(kept[0].can_act, Some(false));
        assert_eq!(kept[0].action_kind, Some("work"));
        assert_eq!(kept[0].next_action, "Review retained CRM source");
        assert!(kept[0].relationships.is_empty());

        // Without settle-existing every visible row rewrites.
        let entries = crm_work_entries(
            &[lead("open", None, "owner", 1)],
            &[activity("completed", "owner", 1)],
            &actor(),
        );
        let kept = filter_crm_work_entries(entries.clone(), &visible, false);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[1].queue, "completed");
        assert_eq!(kept[1].action_kind, Some("work"));
        // Invisible rows drop entirely.
        let kept = filter_crm_work_entries(entries, &BTreeMap::new(), true);
        assert!(kept.is_empty());
    }

    #[test]
    fn lead_source_validation_rejects_malformed_rows() {
        assert!(
            lead("open", Some("discovery"), "owner", 1)
                .validate_source()
                .is_ok()
        );
        for bad in [
            lead("closed", None, "owner", 1),
            lead("open", Some("closed"), "owner", 1),
            CrmLeadWorkRow {
                id: String::new(),
                ..lead("open", None, "owner", 1)
            },
            CrmLeadWorkRow {
                updated_at: -1,
                ..lead("open", None, "owner", 1)
            },
            CrmLeadWorkRow {
                title: String::new(),
                ..lead("open", None, "owner", 1)
            },
            CrmLeadWorkRow {
                owner_id: String::new(),
                ..lead("open", None, "owner", 1)
            },
            CrmLeadWorkRow {
                created_by: String::new(),
                ..lead("open", None, "owner", 1)
            },
        ] {
            assert_eq!(bad.validate_source(), Err(source_invalid()), "{bad:?}");
        }
    }

    #[test]
    fn lead_presenter_error_states_match_the_retained_mapping() {
        // Negative eligibility is ineligible (`Number(owner_eligible) > 0`
        // in the retained mapper): waiting queue with the blocker.
        let stuck = crm_lead_work_entry(&lead("open", None, "owner", -1), &actor());
        assert_eq!(stuck.queue, "waiting");
        assert_eq!(stuck.can_act, Some(false));
        assert!(stuck.blocker.is_some());
        // A lost opportunity is closed even when the lead status stays open.
        let lost = crm_lead_work_entry(&lead("open", Some("lost"), "owner", 1), &actor());
        assert_eq!(lost.queue, "completed");
        assert_eq!(lost.status, "lost");
        assert_eq!(lost.blocker, None);
        // Employment gate: without commerce.sales the owner cannot act,
        // but no eligibility blocker is raised for an eligible owner.
        let mut no_sales = actor();
        no_sales.can_sales = false;
        let gated = crm_lead_work_entry(&lead("open", None, "owner", 1), &no_sales);
        assert_eq!(gated.queue, "waiting");
        assert_eq!(gated.can_act, Some(false));
        assert_eq!(gated.blocker, None);
        assert_eq!(gated.relationships, ["assigned"]);
        // Malformed stored dates present as epoch 0 (write path validates).
        let mut malformed = lead("open", None, "owner", 1);
        malformed.close_date = None;
        malformed.due_date = "not-a-date".into();
        assert_eq!(crm_lead_work_entry(&malformed, &actor()).due_at, 0);
    }

    #[test]
    fn entry_wire_shape_matches_the_retained_work_item_keys() {
        let lead = crm_lead_work_entry(&lead("open", Some("discovery"), "owner", 1), &actor());
        let value = serde_json::to_value(&lead).expect("lead entry serialises");
        assert_eq!(value["type"], "crm_lead");
        assert_eq!(value["canAct"], true);
        assert!(value.get("actionKind").is_none());
        assert_eq!(value["updatedAt"], 100);
        assert_eq!(value["responsibleQueue"], "Owner Name");
        assert_eq!(value["nextAction"], "Review quotation and next sales action");
        assert_eq!(value["blocker"], serde_json::Value::Null);
        assert_eq!(value["relationships"], serde_json::json!(["assigned"]));

        let activity = crm_activity_work_entry(&activity("open", "owner", 1), &actor());
        let value = serde_json::to_value(&activity).expect("activity entry serialises");
        assert_eq!(value["type"], "crm_activity");
        // Retained asymmetry: activity items carry no canAct key until a
        // purchase stage rewrites them.
        assert!(value.get("canAct").is_none());
        assert!(value.get("actionKind").is_none());
    }
}
