import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const root = new URL('../../../', import.meta.url);
const src = (p: string) => readFile(new URL(p, root), 'utf8');

describe('native Billing evidence scan-drain limit contract', () => {
  it('keeps every reconcile drain batch within the Rust MAX_DRAIN_LIMIT', async () => {
    const domain = await src('modules/billing/server/src/domain/evidence_scan.rs');
    const max = /pub const MAX_DRAIN_LIMIT: u32 = (\d+);/.exec(domain);
    expect(max).not.toBeNull();
    const cap = Number(max![1]);
    expect(cap).toBe(100);

    const reconcile = await src('scripts/local/reconcile-attachments.ts');
    const calls = [...reconcile.matchAll(/nativeDrainBillingEvidenceScans\(new Headers\(\),slug,host,\{limit:(\d+),offlineMigration:true\}\)/g)];
    expect(calls).toHaveLength(1);
    expect(reconcile.match(/nativeDrainBillingEvidenceScans\(/g)).toHaveLength(1);
    for (const call of calls) {
      const limit = Number(call[1]);
      expect(limit).toBeGreaterThanOrEqual(1);
      expect(limit).toBe(100);
      expect(limit).toBeLessThanOrEqual(cap);
    }
    expect(reconcile).toContain('while(batch>0)');
  });
});
