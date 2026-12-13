import 'server-only';
/** Canonical task approver-access clause. Alias, approver column and value
 *  placeholder are the only varying bytes; every rendering is byte-identical.
 *  The fixed `t`/`?` cohort shapes are planned by the native caller-unit
 *  fragment contract; this parameterized renderer serves the handover
 *  policy, whose alias and user expression stay caller-composed. */
export const approverJsonExistsSql = (alias:string,column:'start'|'completion',value:string) => `EXISTS(SELECT 1 FROM erpx_json_each(${alias}.${column}_approvers_json) WHERE value=${value})`;
