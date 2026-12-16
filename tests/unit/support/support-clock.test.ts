import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/support/server/src');

describe('Support clock TS surface retired to the Rust owner', () => {
  it('removes startSupportClock and advanceSupportClock from the TS domain', () => {
    const domain = readFileSync(resolve(srcRoot, 'domain/support-clock.ts'), 'utf8');
    expect(domain).not.toContain('startSupportClock');
    expect(domain).not.toContain('advanceSupportClock');
    expect(domain).toContain('export type SupportClock');
  });

  it('removes the public rules support-clock barrel', () => {
    expect(existsSync(resolve(srcRoot, 'public/rules/support-clock.ts'))).toBe(false);
  });

  it('pins the Rust start_clock and advance_clock owners in domain sla', () => {
    const rust = readFileSync(resolve(srcRoot, 'domain/sla.rs'), 'utf8');
    expect(rust).toContain('pub fn start_clock(');
    expect(rust).toContain('pub fn advance_clock(');
  });
});
