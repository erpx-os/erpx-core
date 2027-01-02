export function holdingGrantRestrictions(role: string, kind: 'app' | 'jobs'): string[] {
  if (kind !== 'app' && kind !== 'jobs') throw new Error('INVALID_HOLDING_GRANT_KIND');
  const match = typeof role === 'string' && Buffer.byteLength(role) <= 63
    ? /^erpx(?:_[a-z0-9]+)*_(app|jobs)$/.exec(role)
    : null;
  if (!match || match[1] !== kind) throw new Error('INVALID_HOLDING_GRANT_ROLE');
  const quoted = `"${role}"`;
  const workspace = 'public.workspace_document_activation_grants';
  const crm = 'public.crm_vip_reward_grants';
  const workspaceWrites = 'INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER';
  const crmMutations = 'UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER, MAINTAIN';
  const crmWrites = kind === 'app' ? crmMutations : `INSERT, ${crmMutations}`;
  const guard = (table: string, writes: string) =>
    `IF to_regclass('${table}') IS NOT NULL AND (${writes.split(', ').map(privilege => `has_table_privilege('${role}', '${table}', '${privilege}')`).join(' OR ')}) THEN RAISE EXCEPTION 'HOLDING_GRANT_RESTRICTION_FAILED: excessive privilege on ${table} persists for ${role}'; END IF;`;
  return [
    `REVOKE GRANT OPTION FOR ALL PRIVILEGES ON TABLE ${workspace} FROM ${quoted}`,
    `REVOKE ${workspaceWrites} ON TABLE ${workspace} FROM ${quoted}`,
    `REVOKE GRANT OPTION FOR ALL PRIVILEGES ON TABLE ${crm} FROM ${quoted}`,
    `REVOKE ${crmWrites} ON TABLE ${crm} FROM ${quoted}`,
    kind === 'app'
      ? `GRANT SELECT, INSERT ON TABLE ${crm} TO ${quoted}`
      : `GRANT SELECT ON TABLE ${crm} TO ${quoted}`,
    `DO $$ BEGIN ${guard(workspace, workspaceWrites)} ${guard(crm, crmWrites)} END $$`,
  ];
}
