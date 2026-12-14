import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeWorkflowFragmentSql, nativeWorkflowReadFirst } from './native-workflow-read';
export const financeSourceRevisionSql = (): Promise<string> => nativeWorkflowFragmentSql('wf_native_frag_finance_source_revision');
export async function financeSourceRevision(db: SqlDatabase, companyId: string) { return Number((await nativeWorkflowReadFirst<{revision: number}>('wf_native_finance_source_revision', [companyId], companyId, db))?.revision ?? 0); }
