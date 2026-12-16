import 'server-only';
import { nativeWorkflowFragmentSql } from './native-workflow-read';
/** Native-owned bare head shared by the closed projection renderers; planned by its zero-input fragment kind. */
export const selectHeadSql = (): Promise<string> => nativeWorkflowFragmentSql('wf_native_frag_select_head');
/** Native-owned table-scoped EXISTS head shared by the guard fragment callers; planned by its fragment kind. */
export const tableExistsGuardSql = (table: string, tail: string): Promise<string> =>
  nativeWorkflowFragmentSql('wf_native_frag_table_exists_guard', [table, tail]);
