import "server-only";
import { nativeProjectReadPlan, type NativeProjectActor } from './native-projects-read';

export async function finalRootOwnerProjectionSources(actor?: NativeProjectActor) {
  const [members, projects] = await Promise.all([
    nativeProjectReadPlan('projects_rd_final_root_members', [''], actor),
    nativeProjectReadPlan('projects_rd_final_root_projects', [''], actor),
  ]);
  return { staff_project_members: members.sql, staff_projects: projects.sql } as const;
}
