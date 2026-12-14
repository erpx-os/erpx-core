import "server-only";
import { nativeProjectFragment } from './native-projects-read';

/** Closed native projections for Legal, Asset, Maintenance and Customer joins. Callers retain their original scope/authority filters and execute the composed statement in their supplied transaction. No SQL or relation name is accepted from a caller. Each fragment is planned by its native zero-bind kind. */
export async function finalRootOwnerProjectionSources() {
  const [staff_project_members, staff_projects] = await Promise.all([
    nativeProjectFragment('projects_rd_final_root_members'),
    nativeProjectFragment('projects_rd_final_root_projects'),
  ]);
  return { staff_project_members, staff_projects } as const;
}
