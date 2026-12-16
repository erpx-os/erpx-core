import 'server-only';

/** r39 additions: byte-identical read-tail SQL sources. Each helper renders
 * exactly the literal(s) it replaces; callers keep their own binds, scope and
 * supplied statements. No r17-r38 helper, FOR SHARE/FOR UPDATE lock or spaced
 * JOIN constant is changed. */

/** Scope-node branch-exists guard. The branch reference (bind placeholder or
 * alias column) is caller-supplied; each call renders exactly the replaced
 * literal. */
export const scopeNodeBranchExists = (branchRef: string) =>
  `EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=${branchRef})`;
