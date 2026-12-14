import 'server-only';
import contract from '../workflow-read-fragments-sql.json' with { type: 'json' };
/** Native-owned bare head shared by the closed projection renderers; callers keep their exact column, separator and tail pieces. */
export const selectHeadSql = contract.selectHead;
/** Native-owned table-scoped EXISTS head shared by the approval and flow version guards; callers keep their exact WHERE tail and bind order. */
export const tableExistsGuardSql = (table: string, tail: string): string =>
  contract.tableExistsGuard.split('{table}').join(table).split('{tail}').join(tail);
