import "server-only";
import {assignmentsProjectionSql} from './read-tail-family-r48';
/** Closed owner projections for hospitality, Files and Runtime native joins. Callers retain original guards, filters and binds in one supplied statement/transaction. No SQL or table input is accepted. */
export const hospitalityOwnerProjectionSources = {
  assignments: assignmentsProjectionSql,
} as const;
