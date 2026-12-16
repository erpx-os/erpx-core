import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(process.cwd(), 'modules/operations/server/src');
const collab = resolve(process.cwd(), 'modules/collaboration/server/src/adapters');
const src = (f: string) => readFileSync(resolve(root, f), 'utf8');
const domain = src('domain/native_r3_handover_view.rs');
const application = src('application/native_r3_handover_view.rs');
const http = src('adapters/native_r3_handover_view/http.rs');
const postgres = src('adapters/native_r3_handover_view/postgres.rs');
const planner = readFileSync(resolve(collab, 'notification_statement.rs'), 'utf8');
const retainedApp = src('application/handover.ts');
const retainedDomain = src('domain/handover.ts');

describe('native handover GET (W11)', () => {
  it('mounts the exact retained GET route with the signed-context guards', () => {
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/handover"');
    expect(http).toContain('routing::get, serde_json');
    expect(http).toContain('x-erpx-context-company');
    expect(http).toContain('x-erpx-context-user');
    expect(http).toContain('target.company_id != company');
    expect(http).toContain('"private, no-store"');
    expect(http).toContain('{"data": view}');
    // Company mismatch and missing context are the retained invalid
    // envelope, never a cross-company read.
    expect(http).toContain('OPERATIONS_HANDOVER_VIEW_INVALID');
    expect(http).toContain('OPERATIONS_HANDOVER_VIEW_CONFIG_INVALID');
  });

  it('keeps the retired view-versions SQL byte for byte', () => {
    expect(domain).toContain(
      'pub const TASK_ORIGIN_ABSENT: &str =\n    "AND NOT EXISTS(SELECT 1 FROM social_task_origins o WHERE o.task_id=t.id)"',
    );
    expect(planner).toContain('const OPERATIONS_HANDOVER_VIEW_T_FROM: &str = "FROM (SELECT \\"id\\", \\"company_id\\"');
    expect(planner).toContain('const SOCIAL_HANDOVER_TASK_ORIGIN_ABSENT: &str = "AND NOT EXISTS(SELECT 1 FROM social_task_origins o WHERE o.task_id=t.id)"');
    expect(domain).toContain('FROM staff_tasks) t');
    expect(domain).toContain('WHERE t.company_id=? AND t.id IN (');
    expect(postgres).toContain('render_versions_sql(ids.len())');
    expect(postgres).toContain('.bind(company.as_str())');
  });

  it('mirrors the retained projection rules exactly', () => {
    // Bangkok day shift/slice and midnight.
    expect(retainedApp).toContain('const midnight = Date.parse(`${date}T00:00:00Z`) - 7 * 60 * 60000;');
    expect(domain).toContain('days * 86_400_000 - 7 * 3_600_000');
    expect(domain).toContain('+ 7 * 3600');
    // Snapshot filter: staff_task/pms, not cancelled/draft.
    expect(retainedApp).toContain('["staff_task", "pms"].includes(item.type) && item.status !== "cancelled" && item.status !== "draft"');
    expect(domain).toContain('item.status == "cancelled" || item.status == "draft"');
    // Kind priority: blocker, completed, pending.
    expect(domain).toContain('if blocker.is_some_and(|value| !value.trim().is_empty())');
    expect(domain).toContain('queue == "completed" && status == "completed"');
    // Completed-before-midnight exclusion unless planned.
    expect(domain).toContain('if kind == "completed" && item.updated_at < midnight && !planned');
    // Sort: planned, blocked, newest; cap 30.
    expect(domain).toContain('b.planned');
    expect(domain).toContain('projected.truncate(30)');
    expect(retainedApp).toContain('.slice(0, 30)');
    // defaultIds: suggested (planned/blocked/completed) else first 3, cap 5.
    expect(domain).toContain('item.planned || item.kind == "blocked" || item.kind == "completed"');
    expect(retainedApp).toContain('suggested.length ? suggested : items.slice(0, 3)');
    // Reasons.
    expect(domain).toContain('Tasks are temporarily unavailable. Try again when they return.');
    expect(domain).toContain('No readable task work is available for a handover yet.');
    expect(retainedApp).toContain('"Tasks are temporarily unavailable. Try again when they return."');
    // peopleInScope: exclude actor, dept/branch narrowing, first-wins merge.
    expect(domain).toContain('pub fn people_in_scope');
    expect(domain).toContain('person.user_id == actor_user');
    expect(retainedDomain).toContain('person.user_id !== actor.userId');
    // ownerKey is JSON [companyId, userId].
    expect(domain).toContain('serde_json::json!([company, actor_user])');
  });

  it('keeps the retained port sequencing (snapshot, plan, people, versions, PMS 404 skip)', () => {
    expect(application).toContain('planned_task_ids');
    expect(application).toContain('staff_people');
    expect(application).toContain('pms_recipients');
    expect(application).toContain('pms_source_version');
    expect(application).toContain('Err(error) if error.kind == FailureKind::NotFound => {}');
    expect(retainedApp).toContain('ports.readDailyPlan(actor, date, snapshot), ports.staffPeople(actor.companyId), ports.pmsSourceRecipients(actor)');
    expect(retainedApp).toContain('if (!(cause instanceof BusinessRuleError && cause.status === 404))');
  });

  it('serializes the seven-field view with camelCase and omits absent optionals', () => {
    expect(domain).toContain('#[serde(rename_all = "camelCase")]');
    expect(domain).toContain('pub owner_key: String');
    expect(domain).toContain('pub default_ids: Vec<String>');
    expect(domain).toContain('#[serde(skip_serializing_if = "Option::is_none")]');
    expect(domain).toContain('pub source_kind: String');
  });
});
