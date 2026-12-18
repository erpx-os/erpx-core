import "server-only";
import { nativeProjectReadPlan, type NativeProjectActor } from './native-projects-read';

/** Closed native projections for Legal, Asset, Maintenance and Customer joins. Callers retain their original scope/authority filters and execute the composed statement in their supplied transaction. No SQL or relation name is accepted from a caller. Each fragment is planned by its native company-bound kind; the company bind is resolved by the owner from the actor context. */
export async function finalRootOwnerProjectionSources(actor?: NativeProjectActor) {
  const [members, projects] = await Promise.all([
    nativeProjectReadPlan('projects_rd_final_root_members', [''], actor),
    nativeProjectReadPlan('projects_rd_final_root_projects', [''], actor),
  ]);
  return { staff_project_members: members.sql, staff_projects: projects.sql } as const;
}
