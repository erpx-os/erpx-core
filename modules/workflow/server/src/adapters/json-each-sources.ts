import { nativeWorkflowFragmentSql } from './native-workflow-read';
/** Byte-identical approver-union projection family: the closed variant selects
 * only the alias/pool expression shape, planned by its fragment kind.
 * Read-only: this is a pure read fragment with no writes or row locks. */
export const approverUnionProjectionSql = (variant: 'step' | 'plain'): Promise<string> =>
  nativeWorkflowFragmentSql('wf_native_frag_approver_union', [variant]);
