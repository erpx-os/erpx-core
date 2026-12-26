import 'server-only';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { CommandActor } from '@erpx/workflow-server/public/commands-contract';

/** Run prepared effects in order, awaiting thenables and executing SQL-less
 * owner statements on their own route before flushing plain SQL in one batch. */
export async function runPpEffects(database: SqlDatabase, actor: Pick<CommandActor, 'companyId'> & Partial<Pick<CommandActor, 'userId' | 'assignmentId'>>, effects: readonly unknown[], key?: string): Promise<SqlResult[]> {
  const results: SqlResult[] = [];
  const pending: SqlStatement[] = [];
  const rebind = (statement: SqlStatement): SqlStatement => {
    const candidate = statement as SqlStatement & { database?: unknown; sql?: unknown; args?: unknown };
    if (candidate.database !== undefined && candidate.database !== database && typeof candidate.sql === 'string' && Array.isArray(candidate.args))
      return database.prepare(candidate.sql).bind(...candidate.args);
    return statement;
  };
  const flush = async () => {
    if (!pending.length) return;
    const batch = pending.splice(0).map(rebind);
    results.push(...await database.batch(batch));
  };
  for (const item of effects) {
    const effect = (item && typeof (item as { then?: unknown }).then === 'function' ? await item : item) as SqlStatement;
    if (!effect) continue;
    const candidate = effect as SqlStatement & {
      sql?: unknown;
      __nativeWrite?: boolean;
      __nativeGuard?: boolean;
      withContext?: (context: { now: number; db: SqlDatabase; companyId: string; userId?: string; assignmentId?: string; key?: string }) => SqlStatement;
    };
    if ((candidate.__nativeWrite === true || candidate.__nativeGuard === true) && typeof candidate.withContext === 'function') {
      await flush();
      await candidate.withContext({ now: Date.now(), db: database, companyId: actor.companyId, userId: actor.userId, assignmentId: actor.assignmentId, ...(key === undefined ? {} : { key }) }).run();
      continue;
    }
    if (typeof candidate.run === 'function' && typeof candidate.sql !== 'string') {
      await flush();
      await candidate.run();
      continue;
    }
    pending.push(effect);
  }
  await flush();
  return results;
}
