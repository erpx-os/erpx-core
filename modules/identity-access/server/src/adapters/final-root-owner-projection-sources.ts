import "server-only";
import {assignmentsProjectionSql} from './read-tail-family-r48';
/** Closed native projections for Legal, Asset, Maintenance and Customer joins. Callers retain their original scope/authority filters and execute the composed statement in their supplied transaction. No SQL or relation name is accepted from a caller. */
export const finalRootOwnerProjectionSources = {
  assignments: assignmentsProjectionSql,
} as const;
