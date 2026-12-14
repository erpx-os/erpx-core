import "server-only";
import contract from '../workflow-read-fragments-sql.json' with { type: 'json' };
/** Byte-identical closed projection fragments shared by owner join modules. Values are fixed SQL; callers retain their own scope/authority filters and supply no SQL or relation name. */
export const auditEventsSql = contract.auditEvents;
