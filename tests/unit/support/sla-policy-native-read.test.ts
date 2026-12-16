import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

describe('Support SLA policy mounted native read transport', () => {
  test('retires the plan-and-execute point/work kinds without touching the retained Support readers', () => {
    const root = resolve(__dirname, '../../../modules/support/server/src');
    const sla = readFileSync(resolve(root, 'adapters/support-sla.ts'), 'utf8');
    const bridge = readFileSync(resolve(root, 'adapters/native-support-read.ts'), 'utf8');
    const publicEntry = readFileSync(resolve(root, 'public/support-sla.ts'), 'utf8');
    expect(sla).toContain('ERPX_NATIVE_SUPPORT_READ_CONFIG');
    expect(sla).toContain('/support/sla/policies');
    expect(sla).toContain("'/work'");
    expect(sla).not.toContain('nativeSupportReadAll');
    expect(sla).not.toContain('SUPPORT_RD_SLA_POLICY_POINT');
    expect(sla).not.toContain('SUPPORT_RD_SLA_POLICY_WORK');
    expect(sla).not.toContain('export function createSlaPolicyReader');
    expect(bridge).not.toContain("SUPPORT_RD_SLA_POLICY_POINT = 'support_rd_sla_policy_point'");
    expect(bridge).not.toContain("SUPPORT_RD_SLA_POLICY_WORK = 'support_rd_sla_policy_work'");
    expect(bridge).not.toContain('SUPPORT_RD_SLA_POLICY_APPROVED');
    expect(bridge).not.toContain("'support_rd_sla_policy_approved': 1");
    expect(bridge).not.toContain("SUPPORT_RD_SLA_POLICY_WORKSPACE = 'support_rd_sla_policy_workspace'");
    expect(bridge).not.toContain('SUPPORT_RD_TICKET_BY_ID');
    expect(existsSync(resolve(root, 'application/support-sla.ts'))).toBe(false);
    expect(publicEntry).toContain('export { getSupportPolicy, supportPolicyWork } from "@erpx/support-server/adapters/support-sla";');
    expect(sla).toContain('export async function getSupportPolicy');
    expect(sla).toContain('export async function supportPolicyWork');
    expect(sla).not.toContain('createSupportSlaWorkspace');
    expect(sla).not.toContain('createSupportPolicyWork');
    expect(sla).not.toContain('createGetSupportPolicy');
  });
});
