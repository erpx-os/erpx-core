import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeWorkflowReadFirst } from './native-workflow-read';
import contract from '../workflow-read-fragments-sql.json' with { type: 'json' };
export const financeSourceRevisionSql = contract.financeSourceRevision;
export async function financeSourceRevision(db: SqlDatabase, companyId: string) { return Number((await nativeWorkflowReadFirst<{revision: number}>('wf_native_finance_source_revision', [companyId], companyId, db))?.revision ?? 0); }
