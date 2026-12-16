import "server-only";
import { nativeWorkflowFragmentSql } from './native-workflow-read';
/** Byte-identical closed projection fragments shared by owner join modules. Each value is planned by the zero-bind projection fragment kind; callers retain their own scope/authority filters and supply no SQL or relation name. */
export const approvalDecisionsSql = (): Promise<string> => nativeWorkflowFragmentSql('wf_native_frag_projection', ['approval_decisions']);
export const approvalInstancesSql = (): Promise<string> => nativeWorkflowFragmentSql('wf_native_frag_projection', ['approval_instances']);
export const approvalStepsSql = (): Promise<string> => nativeWorkflowFragmentSql('wf_native_frag_projection', ['approval_steps']);
export const auditEventsSql = (): Promise<string> => nativeWorkflowFragmentSql('wf_native_frag_projection', ['audit_events']);
