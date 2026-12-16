import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import type { benefitWork } from '@erpx/benefits-server/public/benefits-native-read';

type BenefitWork = typeof benefitWork;

const src = (path: string) => readFileSync(
  resolve(__dirname, '../../../modules/benefits/server/src', path),
  'utf8',
);
const srcPath = (path: string) =>
  resolve(__dirname, '../../../modules/benefits/server/src', path);
const packageJson = JSON.parse(readFileSync(
  resolve(__dirname, '../../../modules/benefits/server/package.json'),
  'utf8',
)) as { exports: Record<string, string> };

describe('Benefits native work projection', () => {
  it('keeps only active elections and derives the actor Person from dependents', () => {
    // W287 retired the TS adapter and domain projection; the native
    // benefit_work domain now owns the released/cancelled pre-filter and
    // the dependents-leg actor Person derivation.
    expect(existsSync(srcPath('adapters/benefits-native-read.ts'))).toBe(false);
    expect(existsSync(srcPath('domain/benefits.ts'))).toBe(false);
    const domain = src('domain/benefit_work.rs');
    expect(domain).toContain('pub fn dependent_actor_person_id');
    expect(domain).toContain('status != "released" && status != "cancelled"');
    expect(domain).toContain('.filter(|row| is_work_status(&row.election.status))');
    expect(src('application/benefit_work.rs')).toContain('pub async fn benefit_work');
    expect(src('public/benefit_work.rs')).toContain('benefit_work, BenefitsDependentWorkRepository');
  });

  it('exposes only the type-only work read through the public port', async () => {
    const barrel = src('public/benefits-native-read.ts');
    expect(barrel).toContain('export declare const benefitWork');
    expect(barrel).not.toContain('benefitsWorkspace');
    expect(barrel).not.toContain('benefitDetail');
    expect(barrel.match(/export\s+declare\s+const/g) ?? []).toHaveLength(1);
    const port = await import('@erpx/benefits-server/public/benefits-native-read');
    expect(port.benefitWork).toBeUndefined();
    expect(Object.keys(port)).toEqual([]);
    expect(packageJson.exports).toHaveProperty('./public/benefits-native-read');
    expect(packageJson.exports).not.toHaveProperty('./adapters/benefits-native-read');
    expect(packageJson.exports).not.toHaveProperty('./domain/benefits');
  });

  it('pins the declare signature to the native work-queue contract', async () => {
    const surface: BenefitWork = async () => [];
    await expect(surface({ userId: 'user' } as never)).resolves.toEqual([]);
  });

  it('carries no TypeScript SQL, database handle or fallback in the public barrel', () => {
    const barrel = src('public/benefits-native-read.ts');
    expect(barrel).not.toMatch(/\bSELECT\s|\bINSERT\s+INTO\b|\bDELETE\s+FROM\b|\bUPDATE\s+\w+\s+SET\b/i);
    expect(barrel).not.toMatch(/\bdatabase\b|\bprepare\s*\(/);
    expect(barrel).not.toMatch(/catch\s*\(\s*\(\)\s*=>/);
  });
});
