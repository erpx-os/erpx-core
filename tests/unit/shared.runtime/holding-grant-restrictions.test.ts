import { expect, it } from 'vitest';
import { holdingGrantRestrictions } from '../../../scripts/local/holding-grant-restrictions';

const ws = 'public.workspace_document_activation_grants';
const crm = 'public.crm_vip_reward_grants';
const has = (s: string, p: string) => new RegExp(`\\b${p}\\b`).test(s);
const rev = (ss: string[], t: string, opt: boolean) => ss.find(s => s.startsWith('REVOKE') && s.includes(t) && s.includes('GRANT OPTION') === opt)!;
const grt = (ss: string[], t: string) => ss.find(s => s.startsWith('GRANT') && s.includes(t))!;
const grd = (ss: string[]) => ss.find(s => s.startsWith('DO'))!;
const chk = (s: string) => [...s.matchAll(/has_table_privilege\(\s*'[^']*'\s*,\s*'([^']*)'\s*,\s*'([^']*)'\s*\)/g)].map(m => `${m[1]}:${m[2]}`);

it('accepts provisioned holding, control, beta and dev-prefixed role names', () => {
  const valid = [
    ['erpx_h001_write_app', 'app'], ['erpx_h001_write_jobs', 'jobs'],
    ['erpx_h001_read_app', 'app'], ['erpx_h001_read_jobs', 'jobs'],
    ['erpx_h003_write_app', 'app'], ['erpx_h004_read_jobs', 'jobs'],
    ['erpx_control_app', 'app'], ['erpx_control_jobs', 'jobs'],
    ['erpx_beta001_write_app', 'app'], ['erpx_beta001_write_jobs', 'jobs'],
    ['erpx_beta020_read_app', 'app'], ['erpx_beta020_read_jobs', 'jobs'],
    ['erpx_dev_h001_write_app', 'app'], ['erpx_dev_h001_write_jobs', 'jobs'],
    ['erpx_dev_control_app', 'app'],
    ['erpx_app', 'app'], ['erpx_jobs', 'jobs'],
  ] as const satisfies readonly (readonly [string, 'app' | 'jobs'])[];
  for (const [role, kind] of valid) {
    const ss = holdingGrantRestrictions(role, kind);
    expect(ss).toHaveLength(6);
    expect(ss.every(s => typeof s === 'string' && s.length > 0)).toBe(true);
    expect(ss.join('\n')).toContain(`"${role}"`);
    expect(ss.join('\n')).toContain(ws);
    expect(ss.join('\n')).toContain(crm);
  }
});
it('accepts identifiers at the 63-byte PostgreSQL limit and rejects 64 bytes', () => {
  const app63 = `erpx_${'a'.repeat(54)}_app`;
  const jobs63 = `erpx_${'a'.repeat(53)}_jobs`;
  const app64 = `erpx_${'a'.repeat(55)}_app`;
  const jobs64 = `erpx_${'a'.repeat(54)}_jobs`;
  for (const role of [app63, jobs63]) expect(Buffer.byteLength(role)).toBe(63);
  for (const role of [app64, jobs64]) expect(Buffer.byteLength(role)).toBe(64);
  expect(holdingGrantRestrictions(app63, 'app')).toHaveLength(6);
  expect(holdingGrantRestrictions(jobs63, 'jobs')).toHaveLength(6);
  expect(() => holdingGrantRestrictions(app64, 'app')).toThrow('INVALID_HOLDING_GRANT_ROLE');
  expect(() => holdingGrantRestrictions(jobs64, 'jobs')).toThrow('INVALID_HOLDING_GRANT_ROLE');
});
it('rejects role and kind mismatches', () => {
  expect(() => holdingGrantRestrictions('erpx_h001_write_app', 'jobs')).toThrow('INVALID_HOLDING_GRANT_ROLE');
  expect(() => holdingGrantRestrictions('erpx_h001_write_jobs', 'app')).toThrow('INVALID_HOLDING_GRANT_ROLE');
  expect(() => holdingGrantRestrictions('erpx_beta001_write_app', 'jobs')).toThrow('INVALID_HOLDING_GRANT_ROLE');
  expect(() => holdingGrantRestrictions('erpx_app', 'jobs')).toThrow('INVALID_HOLDING_GRANT_ROLE');
  expect(() => holdingGrantRestrictions('erpx_jobs', 'app')).toThrow('INVALID_HOLDING_GRANT_ROLE');
});
it('rejects invalid grant kinds before inspecting the role', () => {
  const kinds: unknown[] = ['read', 'migration', 'APP', 'App', 'APPS', 'app ', ' jobs', '', 'app\njobs', null, undefined, 0, 1, true, {}, []];
  for (const kind of kinds) expect(() => holdingGrantRestrictions('erpx_h001_write_app', kind as 'app')).toThrow('INVALID_HOLDING_GRANT_KIND');
  expect(() => holdingGrantRestrictions('not-a-role', 'read' as 'app')).toThrow('INVALID_HOLDING_GRANT_KIND');
});
it('rejects malformed and unsafe role identifiers', () => {
  const bad = ['', ' ', 'erpx', 'erpx_', 'erpx_h001_write', 'erpx_h001_write_application', 'erpx_h001_write_app2', 'erpx_h001_write_jobsx', 'foo_h001_write_app', 'erpxx_h001_write_app', 'x_erpx_h001_write_app', '9erpx_h001_write_app', 'ERPX_H001_WRITE_APP', 'erpx_H001_write_app', 'erpx_h001_write_APP', 'erpx-h001-write-app', 'erpx.h001.write.app', 'erpx h001 write app', 'erpx__app', 'erpx_h001__write_app', 'erpx_h001_write__app', '_erpx_h001_write_app', 'erpx_h001_write_app_', ' erpx_h001_write_app', 'erpx_h001_write_app ', 'erpx_h001_write_app\t', 'erpx_h001_write_app; DROP TABLE public.crm_vip_reward_grants', 'erpx_h001_write_app"', '"erpx_h001_write_app"', "erpx_h001'_write_app", 'erpx\\_h001_write_app', 'erpx_h001_write_app\u0000', 'erpx_h001_write_app\n', 'erpx_h001_write_ápp', 'erpx_h001_write_appé', 'erpx_h001_write_app/jobs'];
  for (const role of bad) {
    expect(() => holdingGrantRestrictions(role, 'app')).toThrow('INVALID_HOLDING_GRANT_ROLE');
    expect(() => holdingGrantRestrictions(role, 'jobs')).toThrow('INVALID_HOLDING_GRANT_ROLE');
  }
});
it('rejects non-string role values without coercing them', () => {
  const bad: unknown[] = [null, undefined, 42, 0, true, Symbol('erpx_h001_write_app'), {}, [], ['erpx_h001_write_app'], new String('erpx_h001_write_app'), { toString: () => 'erpx_h001_write_app' }];
  for (const role of bad) expect(() => holdingGrantRestrictions(role as string, 'app')).toThrow('INVALID_HOLDING_GRANT_ROLE');
});
it('restricts app roles by revoking CRM writes except insert, then granting select and insert', () => {
  for (const role of ['erpx_h001_write_app', 'erpx_beta001_write_app'] as const) {
    const ss = holdingGrantRestrictions(role, 'app');
    for (const t of [ws, crm]) expect(rev(ss, t, true)).toContain('REVOKE GRANT OPTION');
    const w = rev(ss, ws, false);
    for (const p of ['INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER']) expect(has(w, p)).toBe(true);
    const c = rev(ss, crm, false);
    for (const p of ['UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER', 'MAINTAIN']) expect(has(c, p)).toBe(true);
    expect(has(c, 'INSERT')).toBe(false);
    const g = grt(ss, crm);
    expect(has(g, 'SELECT')).toBe(true);
    expect(has(g, 'INSERT')).toBe(true);
    expect(grt(ss, ws)).toBeUndefined();
    const seen = chk(grd(ss));
    for (const p of ['INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER']) expect(seen).toContain(`${ws}:${p}`);
    for (const p of ['UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER', 'MAINTAIN']) expect(seen).toContain(`${crm}:${p}`);
    expect(seen).not.toContain(`${crm}:INSERT`);
  }
});
it('restricts jobs roles by revoking CRM insert and granting select only', () => {
  for (const role of ['erpx_h001_write_jobs', 'erpx_beta001_write_jobs'] as const) {
    const ss = holdingGrantRestrictions(role, 'jobs');
    for (const t of [ws, crm]) expect(rev(ss, t, true)).toContain('REVOKE GRANT OPTION');
    const w = rev(ss, ws, false);
    for (const p of ['INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER']) expect(has(w, p)).toBe(true);
    const c = rev(ss, crm, false);
    for (const p of ['INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER', 'MAINTAIN']) expect(has(c, p)).toBe(true);
    const g = grt(ss, crm);
    expect(has(g, 'SELECT')).toBe(true);
    expect(has(g, 'INSERT')).toBe(false);
    expect(grt(ss, ws)).toBeUndefined();
    const seen = chk(grd(ss));
    for (const p of ['INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER']) expect(seen).toContain(`${ws}:${p}`);
    for (const p of ['INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER', 'MAINTAIN']) expect(seen).toContain(`${crm}:${p}`);
  }
});
it('returns a fresh statement list on every call', () => {
  const a = holdingGrantRestrictions('erpx_h001_write_app', 'app');
  expect(a).toEqual(holdingGrantRestrictions('erpx_h001_write_app', 'app'));
  a.pop();
  expect(holdingGrantRestrictions('erpx_h001_write_app', 'app')).toHaveLength(6);
});
