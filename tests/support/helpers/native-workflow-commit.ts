import { nativeWorkflowCommit } from '@erpx/workflow-server/public/commands';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { CommandActor } from '@erpx/workflow-server/domain/commands';

type CommandScope = Pick<CommandActor, 'companyId' | 'branchId' | 'departmentId'>;

function conflict(error: unknown): BusinessRuleError {
  const mapped = new BusinessRuleError(409, 'CONFLICT', 'The record changed, a reference is unavailable, or this value already exists. Refresh and review again.');
  mapped.cause = error;
  return mapped;
}

/** Test-side commit over the Rust-backed path, preserving the retired TS
 * orchestrator's constraint-to-CONFLICT mapping for guard failures. */
export async function commitWorkflowCommand<Result>(
  db: SqlDatabase, actor: CommandActor, id: string, operation: string, input: unknown,
  recordId: string, version: number, result: Result, effects: SqlStatement[], eventScope?: CommandScope,
): Promise<Result> {
  try {
    return await nativeWorkflowCommit(db, actor, id, operation, input, recordId, version, result, effects, eventScope);
  } catch (error) {
    if (/constraint|UNIQUE/i.test(String(error))) throw conflict(error);
    throw error;
  }
}

/** Work-context variant: a 23514 guard failure under a held authority is the
 * stale-context rejection the retired TS orchestrator reported. */
export async function commitWorkContextCommand<Result>(
  db: SqlDatabase, actor: CommandActor, id: string, operation: string, input: unknown,
  recordId: string, version: number, result: Result, effects: SqlStatement[], eventScope?: CommandScope,
): Promise<Result> {
  try {
    return await nativeWorkflowCommit(db, actor, id, operation, input, recordId, version, result, effects, eventScope);
  } catch (error) {
    const code = (error as { code?: unknown })?.code;
    if (code === '23514' && actor.authority) {
      const mapped = new BusinessRuleError(409, 'WORK_CONTEXT_CHANGED', 'Your work role changed. Reload and review before submitting.');
      mapped.cause = error;
      throw mapped;
    }
    if (/constraint|UNIQUE/i.test(String(error))) throw conflict(error);
    throw error;
  }
}
