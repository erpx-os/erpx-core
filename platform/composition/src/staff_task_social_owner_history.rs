//! Included Project/PMS and Operations handover history for Social posts.
//!
//! History-purpose (`CapabilityPurpose::History`) composition of the three
//! owner gates the TS Social read policy applies to included sources in
//! `modules/collaboration/server/src/adapters/work-social-read-policy.ts`:
//! `projectRead` (line 42), `pmsRead` (line 53) and, for typed operational
//! handover posts, `operationalRead('history')` (lines 43-51), assembled
//! with the mode/author branches of `socialReadScope` (lines 56-63).
//! Included text additionally needs its actual source owner; naming a
//! business record cannot make it free general Social (TS lines 60-62).
//!
//! The caller owns the Holding transaction and its source leases
//! (`lock_staff_task_social_post_sources` in
//! `staff_task_social_post_authority`), and separately applies: post
//! audience/handover/PMS-readable authority (that module), the paid-Social
//! classifier gate for non-included posts
//! (`work_task_requires_paid_social` via the Staff Task record Work policy),
//! and the nested origin-post audience recheck inside the TS operational
//! fragment beyond `preview_participant`. The TS in-flight handover
//! unit-state extension (work-social-read-policy.ts line 59) is not covered:
//! only the persisted operational receipt predicate is recognised.
//! Per-purpose presentation decisions (new-work / settle-existing) remain
//! with the TS presentation read; this port is history only.
//!
//! Company isolation is enforced by binding the selected Company on the
//! post, every source query and every purchase read. A missing or foreign
//! Company post simply returns `false`; denial is never an error here.

use crate::messaging_attachment_history::scheduled_pilot_module_released;
use erpx_commercial_server::public::{
    capability_decision::{PgCapabilityDecisionReader, PurchasedAccess},
    purchases::{CommercialCatalogue, PackageEnforcementMode, bind_purchase_read_sources},
};
use erpx_identity_access_server::public::{
    effective_authority::AuthorizedWorkContext,
    selected_command_authority::require_selected_actor_current,
};
use erpx_operations_server::public::record_source::read_social_task_source;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, RecordId, TimestampMillis, UserId,
};
use erpx_pms_server::public::record_source::read_pms_social_linked_sources;
use erpx_projects_server::public::staff_facts::{SocialProjectAccess, social_project_reference};
use sqlx::{Connection, PgConnection};
use std::collections::BTreeMap;
use std::io::Write;

type Error = PgTransactionError<BusinessError>;

/// Owner enforcement modes for the three included-history owners. The
/// caller resolves them from its own environment switches, exactly as the
/// TS `socialOwnerModes` (work-social-read-policy.ts line 54) does.
#[derive(Clone, Copy)]
pub struct StaffTaskSocialOwnerHistoryModes {
    pub work: PackageEnforcementMode,
    pub projects: PackageEnforcementMode,
    pub pms: PackageEnforcementMode,
}

/// PMS capabilities consulted for linked-source history, in the TS order
/// (`social-source-purchases.ts` lines 11 and 27), plus the financial
/// history fallback pair (line 17).
const PMS_CAPABILITIES: &[&str] = &[
    "pms.reservations",
    "pms.front-desk",
    "pms.rooms",
    "pms.housekeeping",
    "pms.guest-accounts",
    "pms.night-audit",
    "finance.hotel-posting",
    "finance.accounting",
];

/// Inner PMS kind to history capability, the closed TS map
/// (`social-source-purchases.ts` line 12). Unknown kinds have no hotel
/// capability; a financial history fallback may still apply to
/// `guest_account`/`transfer` (line 17).
pub fn pms_capability_for_kind(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "reservation" => "pms.reservations",
        "stay" => "pms.front-desk",
        "room" | "block" => "pms.rooms",
        "task" => "pms.housekeeping",
        "guest_account" | "refund" | "correction" | "transfer" | "shift" => "pms.guest-accounts",
        "night" => "pms.night-audit",
        _ => return None,
    })
}

/// Facts captured once per linked source on the caller's transaction.
struct SourceFacts {
    kind: String,
    id: String,
    /// The source row exists in the selected Company (`staff_project` row,
    /// `staff_task` row, or any same-Company PMS candidate).
    exists: bool,
    /// Included per TS `workSocialNativePostPredicate`
    /// (work-social-source.ts line 15) and the Rust classifier: a project
    /// row, a project task row joined to an existing same-Company project
    /// row, or a PMS row in this Company.
    included: bool,
    task_project_id: Option<String>,
    task_has_template: bool,
    task_preview_participant: bool,
    /// Inner kinds of every same-Company PMS candidate for this source.
    pms_kinds: Vec<String>,
}

fn history(access: &BTreeMap<String, PurchasedAccess>, capability: &str) -> bool {
    access.get(capability).is_some_and(|value| value.history)
}

async fn accesses(
    connection: &mut PgConnection,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    capabilities: &[&str],
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<BTreeMap<String, PurchasedAccess>, Error> {
    let keys: Vec<String> = capabilities
        .iter()
        .map(|value| (*value).to_owned())
        .collect();
    let access = PgCapabilityDecisionReader::new(company.clone(), connection, catalogue)
        .accesses(&keys, mode, now)
        .await?;
    if mode == PackageEnforcementMode::Shadow {
        let mut output = std::io::stdout().lock();
        for capability in capabilities {
            let purchase = &access[*capability];
            for (purpose, code) in [
                ("new-work", purchase.codes.new_work),
                ("settle-existing", purchase.codes.settle_existing),
                ("history", purchase.codes.history),
            ] {
                let event = serde_json::json!({
                    "event": "commercial.purchase.shadow",
                    "phase": "read",
                    "companyId": company.as_str(),
                    "capability": capability,
                    "purpose": purpose,
                    "code": code.as_code(),
                    "purchaseRevision": purchase.revision,
                });
                if serde_json::to_writer(&mut output, &event).is_ok() {
                    let _ = output.write_all(b"\n");
                }
            }
        }
    }
    Ok(access)
}

/// The persisted operational handover receipt predicate
/// (work-social-source.ts line 10), bound to one post: a `handover`
/// participants post whose `work.handover.publish` receipt by its author
/// under this Company records exactly the post's ordered source bindings.
async fn operational_handover(
    connection: &mut PgConnection,
    company: &CompanyId,
    post: &RecordId,
) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM social_posts p WHERE p.id=$1 AND p.company_id=$2 \
           AND p.purpose='handover' AND p.audience_kind='participants' \
           AND EXISTS(SELECT 1 FROM command_receipts r \
             WHERE r.operation='work.handover.publish' AND r.record_id=p.id \
               AND r.actor_id=p.author_id \
               AND r.authority_json::jsonb->>'companyId'=p.company_id \
               AND r.result_json::jsonb->>'id'=p.id \
               AND r.result_json::jsonb->'sourceBindings'=( \
                 SELECT COALESCE(jsonb_agg(jsonb_build_object('kind',s.source_kind,'id',s.source_id) ORDER BY s.ordinal),'[]'::jsonb) \
                 FROM social_post_sources s WHERE s.post_id=p.id)))",
    )
    .bind(post.as_str())
    .bind(company.as_str())
    .fetch_one(&mut *connection)
    .await
    .map_err(Error::from)
}

/// Project-task reader policy of `operations_rd_project_social_source_read_policy`
/// for a `staff_task` source (native_operations_read_sql.rs lines
/// 268649-268662): creator, assignee, any active delegate, project owner,
/// project member, start/completion approvers, or approval-step
/// participant, all same-Company. Unlike the Operations handover fact this
/// is not restricted to tasks without a Social origin.
async fn project_task_reader(
    connection: &mut PgConnection,
    company: &CompanyId,
    user: &UserId,
    task: &str,
) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM staff_tasks t WHERE t.id=$1 AND t.company_id=$2 AND ( \
           iam_same_person(t.creator_user_id,$3,t.company_id) \
           OR iam_same_person(t.assignee_user_id,$3,t.company_id) \
           OR EXISTS(SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=t.id \
             AND hd.company_id=t.company_id AND hd.status='active' \
             AND hd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
             AND hd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
             AND iam_same_person(hd.delegate_user_id,$3,t.company_id)) \
           OR EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=t.project_id \
             AND hp.company_id=t.company_id AND iam_same_person(hp.owner_user_id,$3,t.company_id)) \
           OR EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id \
             WHERE hpm.id=t.project_id AND hpm.company_id=t.company_id AND hm.user_id=$3) \
           OR EXISTS(SELECT 1 FROM erpx_json_each(t.start_approvers_json) WHERE value=$3) \
           OR EXISTS(SELECT 1 FROM erpx_json_each(t.completion_approvers_json) WHERE value=$3) \
           OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id \
             WHERE ai.record_type='task' AND ai.record_id=t.id AND ai.company_id=t.company_id \
             AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id \
               UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant \
               WHERE iam_same_person(participant.user_id,$3,ai.company_id)))))",
    )
    .bind(task)
    .bind(company.as_str())
    .bind(user.as_str())
    .fetch_one(&mut *connection)
    .await
    .map_err(Error::from)
}

/// Whether the included Project/PMS and Operations handover history admits
/// the selected actor to this post's history (TS `socialReadScope` with
/// purpose `history`, lines 56-63). See the module docs for the caller
/// gates this intentionally does not repeat.
pub async fn staff_task_social_owner_history_allows(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    modes: StaffTaskSocialOwnerHistoryModes,
    scheduled_release: bool,
    post: &RecordId,
    now: TimestampMillis,
) -> Result<bool, Error> {
    if !connection.is_in_transaction() {
        return Err(
            PersistenceError::new("STAFF_TASK_SOCIAL_OWNER_HISTORY_TRANSACTION_REQUIRED").into(),
        );
    }
    let company = current.selection().workspace().company_id.clone();
    let user = current.user_id().clone();
    let assignment = current.selection().assignment().id.clone();

    let post_row: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT p.kind,p.audience_kind,p.audience_id FROM social_posts p \
         WHERE p.id=$1 AND p.company_id=$2",
    )
    .bind(post.as_str())
    .bind(company.as_str())
    .fetch_optional(&mut *connection)
    .await?;
    let Some((post_kind, audience_kind, audience_id)) = post_row else {
        return Ok(false);
    };

    let work_enforced = modes.work == PackageEnforcementMode::Enforced;
    let project_enforced = modes.projects == PackageEnforcementMode::Enforced;
    let pms_enforced = modes.pms == PackageEnforcementMode::Enforced;
    if !work_enforced && !project_enforced && !pms_enforced {
        // TS line 57: no owner enforced reads TRUE with no actor scope.
        // Line 58 still records the shadow purchase read for a shadow
        // owner before that return, so emit the shadow events here too.
        if modes.work == PackageEnforcementMode::Shadow {
            accesses(
                connection,
                &company,
                catalogue,
                &["work.social", "work.actions", "work.advanced-routines"],
                modes.work,
                now,
            )
            .await?;
        }
        if modes.projects == PackageEnforcementMode::Shadow {
            accesses(
                connection,
                &company,
                catalogue,
                &["projects.wbs", "projects.tasks"],
                modes.projects,
                now,
            )
            .await?;
        }
        if modes.pms == PackageEnforcementMode::Shadow {
            accesses(
                connection,
                &company,
                catalogue,
                PMS_CAPABILITIES,
                modes.pms,
                now,
            )
            .await?;
        }
        return Ok(true);
    }
    require_selected_actor_current(connection, current, now.get()).await?;
    bind_purchase_read_sources(connection).await?;

    let work_access = accesses(
        connection,
        &company,
        catalogue,
        &["work.social", "work.actions", "work.advanced-routines"],
        modes.work,
        now,
    )
    .await?;
    let project_access = accesses(
        connection,
        &company,
        catalogue,
        &["projects.wbs", "projects.tasks"],
        modes.projects,
        now,
    )
    .await?;
    let pms_access = accesses(
        connection,
        &company,
        catalogue,
        PMS_CAPABILITIES,
        modes.pms,
        now,
    )
    .await?;

    let source_rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT s.source_kind,s.source_id FROM social_post_sources s \
         JOIN social_posts p ON p.id=s.post_id \
         WHERE s.post_id=$1 AND p.company_id=$2 ORDER BY s.ordinal",
    )
    .bind(post.as_str())
    .bind(company.as_str())
    .fetch_all(&mut *connection)
    .await?;

    let mut sources = Vec::with_capacity(source_rows.len());
    for (kind, id) in source_rows {
        let mut facts = SourceFacts {
            kind: kind.clone(),
            id: id.clone(),
            exists: false,
            included: false,
            task_project_id: None,
            task_has_template: false,
            task_preview_participant: false,
            pms_kinds: Vec::new(),
        };
        match kind.as_str() {
            "staff_project" => {
                facts.exists = erpx_projects_server::public::staff_facts::staff_project(
                    connection,
                    company.as_str(),
                    &id,
                )
                .await
                .map_err(Error::from)?
                .is_some();
                facts.included = facts.exists;
            }
            "staff_task" => {
                if let Some(task) =
                    read_social_task_source(connection, &company, &id, user.as_str(), now.get())
                        .await?
                {
                    facts.exists = true;
                    facts.task_project_id = task.project_id.clone();
                    // TS included arm joins the task to its same-Company
                    // project purchase source; a dangling project_id is
                    // not included and cannot use the owner fallback.
                    facts.included = match &task.project_id {
                        Some(project_id) => {
                            erpx_projects_server::public::staff_facts::staff_project(
                                connection,
                                company.as_str(),
                                project_id,
                            )
                            .await
                            .map_err(Error::from)?
                            .is_some()
                        }
                        None => false,
                    };
                    facts.task_has_template = task.template_id.is_some();
                    facts.task_preview_participant = task.preview_participant;
                }
            }
            "pms_record" => {
                let source_id = RecordId::new(id.clone()).map_err(Error::from)?;
                let rows = read_pms_social_linked_sources(
                    connection,
                    &company,
                    &source_id,
                    &user,
                    &assignment,
                )
                .await?;
                facts.exists = !rows.is_empty();
                facts.included = facts.exists;
                facts.pms_kinds = rows.into_iter().map(|row| row.kind).collect();
            }
            _ => {}
        }
        sources.push(facts);
    }

    let typed = operational_handover(connection, &company, post).await?;
    // TS line 50 alternative branch and work-social-source.ts lines 13-20:
    // a non-system, non-handover post with no sources or any non-included
    // source needs paid Social; a source resolving to no same-Company
    // owner row is unresolved and cannot use the included fallback.
    let native_post = post_kind != "system"
        && !typed
        && (sources.is_empty() || sources.iter().any(|source| !source.included));
    let unresolved = sources.iter().any(|source| !source.exists);

    // TS line 42 `projectRead(purpose, enforced)`: every included project
    // source (project rows, and task rows joined to their project row)
    // must satisfy the reader policy. When enforced it additionally needs
    // the scheduled Project release (and Operations release for tasks),
    // `records.read`, and the `projects.wbs` history purchase (plus
    // `projects.tasks` for tasks). Sources outside that join are not
    // gated here, exactly as the TS absent-source guard leaves them.
    let records_read = current.has_permission("records.read");
    let scheduled_projects = !scheduled_release
        || scheduled_pilot_module_released(connection, &company, "projects", now).await?;
    let scheduled_operations = !scheduled_release
        || scheduled_pilot_module_released(connection, &company, "operations", now).await?;
    let mut project_ok = true;
    for source in &sources {
        let reader = match source.kind.as_str() {
            "staff_project" if source.exists => social_project_reference(
                connection,
                company.as_str(),
                user.as_str(),
                &source.id,
                SocialProjectAccess::AudienceOrPreview,
            )
            .await
            .map_err(Error::from)?
            .is_some(),
            "staff_task" => {
                let Some(project_id) = &source.task_project_id else {
                    continue;
                };
                if erpx_projects_server::public::staff_facts::staff_project(
                    connection,
                    company.as_str(),
                    project_id,
                )
                .await
                .map_err(Error::from)?
                .is_none()
                {
                    continue;
                }
                project_task_reader(connection, &company, &user, &source.id).await?
            }
            _ => continue,
        };
        if !reader {
            project_ok = false;
            break;
        }
        if project_enforced
            && !(scheduled_projects
                && records_read
                && history(&project_access, "projects.wbs")
                && (source.kind != "staff_task"
                    || (scheduled_operations && history(&project_access, "projects.tasks"))))
        {
            project_ok = false;
            break;
        }
    }
    if project_ok && project_enforced && audience_kind.as_deref() == Some("project") {
        // TS `socialProjectAudienceReadPredicate`
        // (collaboration-home-sources.ts lines 83-89), history purpose.
        project_ok = match &audience_id {
            Some(id) => {
                social_project_reference(
                    connection,
                    company.as_str(),
                    user.as_str(),
                    id,
                    SocialProjectAccess::AudienceOrPreview,
                )
                .await
                .map_err(Error::from)?
                .is_some()
                    && records_read
                    && scheduled_projects
                    && history(&project_access, "projects.wbs")
            }
            None => false,
        };
    }

    // TS line 53 `pmsRead('history')` with the purchase predicate of
    // social-source-purchases.ts lines 15-20: a same-Company PMS source
    // whose kind capability history is purchased under the scheduled PMS
    // release, or the history-only financial fallback for actual guest
    // accounts/transfers under the scheduled Finance release.
    let pms_ok = if !pms_enforced {
        true
    } else {
        let scheduled_pms = !scheduled_release
            || scheduled_pilot_module_released(connection, &company, "pms", now).await?;
        let scheduled_finance = !scheduled_release
            || scheduled_pilot_module_released(connection, &company, "finance", now).await?;
        let finance_read = current.has_permission("finance.read");
        let mut ok = true;
        for source in &sources {
            if source.kind != "pms_record" {
                continue;
            }
            let admitted = source.pms_kinds.iter().any(|kind| {
                let hotel = scheduled_pms
                    && pms_capability_for_kind(kind)
                        .is_some_and(|capability| history(&pms_access, capability));
                let financial = matches!(kind.as_str(), "guest_account" | "transfer")
                    && finance_read
                    && scheduled_finance
                    && (history(&pms_access, "finance.hotel-posting")
                        || history(&pms_access, "finance.accounting"));
                hotel || financial
            });
            if !admitted {
                ok = false;
                break;
            }
        }
        ok
    };

    if !work_enforced {
        // TS line 57: with Work not enforced, only the enforced included
        // owners gate the history read.
        return Ok((!project_enforced || project_ok) && pms_ok);
    }

    // TS line 50 `purchasedReadWhere(..., 'history')` for a non-story post.
    if scheduled_release
        && !scheduled_pilot_module_released(connection, &company, "collaboration", now).await?
    {
        return Ok(false);
    }
    let owned = if typed {
        // Operational handover: non-project tasks need the Operations
        // preview participant and the `work.actions` history purchase
        // (plus `work.advanced-routines` for templates), per the TS
        // `operations_rd_work_social_operational_read_history` fragment;
        // project tasks are gated by `project_ok` below.
        let operational_ok = sources.iter().all(|source| {
            source.kind != "staff_task"
                || source.task_project_id.is_some()
                || source.task_preview_participant
                    && history(&work_access, "work.actions")
                    && (!source.task_has_template
                        || history(&work_access, "work.advanced-routines"))
        });
        operational_ok && project_ok
    } else {
        history(&work_access, "work.social") || (!native_post && !unresolved && project_ok)
    };
    // TS line 63: the enforced Project and PMS included gates apply on
    // top of the purchased/operational decision in every case. When
    // Project is not enforced `project_ok` is the weak reader-policy
    // guard already used inside the fallback above.
    Ok(owned && (!project_enforced || project_ok) && pms_ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pms_kind_capabilities_match_the_ts_closed_map() {
        assert_eq!(
            pms_capability_for_kind("reservation"),
            Some("pms.reservations")
        );
        assert_eq!(pms_capability_for_kind("stay"), Some("pms.front-desk"));
        assert_eq!(pms_capability_for_kind("room"), Some("pms.rooms"));
        assert_eq!(pms_capability_for_kind("block"), Some("pms.rooms"));
        assert_eq!(pms_capability_for_kind("task"), Some("pms.housekeeping"));
        for kind in ["guest_account", "refund", "correction", "transfer", "shift"] {
            assert_eq!(
                pms_capability_for_kind(kind),
                Some("pms.guest-accounts"),
                "{kind}"
            );
        }
        assert_eq!(pms_capability_for_kind("night"), Some("pms.night-audit"));
        assert_eq!(pms_capability_for_kind("unknown"), None);
        assert_eq!(pms_capability_for_kind(""), None);
    }

    #[test]
    fn every_mapped_pms_capability_is_consulted() {
        for kind in [
            "reservation",
            "stay",
            "room",
            "block",
            "task",
            "guest_account",
            "refund",
            "correction",
            "transfer",
            "shift",
            "night",
        ] {
            let capability = pms_capability_for_kind(kind).unwrap();
            assert!(PMS_CAPABILITIES.contains(&capability), "{capability}");
        }
        assert!(PMS_CAPABILITIES.contains(&"finance.hotel-posting"));
        assert!(PMS_CAPABILITIES.contains(&"finance.accounting"));
    }
}
