import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

// Route-gone + pair lock for retire.customer_360.next-read-family.
// HTTP-executing Rust owns the deleted Next handlers; the 69-kind
// read-plan family stays plan-only (TS executes on the caller unit)
// until a read-execute pool kind set lands in the owner crate.
const repoRoot = resolve(__dirname, '../../..');
const salesRoutes = resolve(repoRoot, 'modules/sales/ui/src/routes/api/v1/holdings/[holdingSlug]');
const retiredHandlers = ['customers', 'customer-duplicates', 'customer-notes', 'customer-identity', 'customer-access'];

describe('Customer 360 next-read-family retirement lock', () => {
  it('keeps the five retired Next handlers deleted', () => {
    for (const name of retiredHandlers) {
      expect(existsSync(resolve(salesRoutes, name, 'route.ts')), name).toBe(false);
    }
  });

  it('keeps the sales-owned followups handler until its presenter gate lands', () => {
    expect(existsSync(resolve(salesRoutes, 'customer-followups', 'route.ts'))).toBe(true);
  });

  it('locks the plan-only pair: Rust registry owns SQL text, TS bridge executes nothing itself', () => {
    const registry = readFileSync(
      resolve(repoRoot, 'modules/customer-360/server/src/adapters/native_360_read_sql.rs'),
      'utf8',
    );
    expect(registry.match(/pub const RD_/g)?.length).toBe(69);
    expect(registry.match(/pub const LK_/g)?.length).toBe(1);
    const bridge = readFileSync(
      resolve(repoRoot, 'modules/customer-360/server/src/adapters/native-customer-360-read.ts'),
      'utf8',
    );
    expect(bridge).toContain('ERPX_NATIVE_CUSTOMER_360_READ_CONFIG');
    expect(bridge).toContain('/customer-360/read-plan');
    expect(bridge).not.toContain('executeNativeAll');
    const obligations = readFileSync(
      resolve(repoRoot, 'modules/customer-360/server/src/adapters/package-obligations.ts'),
      'utf8',
    );
    // Plan-only hold: the caller unit still executes the planned statement.
    expect(obligations).toContain('executeNativeAll');
  });

  it('pins public gateway entries for the retired HTTP reads', () => {
    const gateway = JSON.parse(
      readFileSync(resolve(repoRoot, 'scripts/local/native-api-paths.json'), 'utf8'),
    ) as { holdingPaths?: Array<{ method?: string; path?: string }> };
    const pins = new Set((gateway.holdingPaths ?? []).map((e) => `${e.method} ${e.path}`));
    expect(pins.has('GET customers')).toBe(true);
    expect(pins.has('GET customer-notes')).toBe(true);
    expect(pins.has('POST customer-notes')).toBe(true);
    expect(pins.has('GET customer-duplicates')).toBe(true);
    expect(pins.has('GET customer-identity')).toBe(true);
    // Timeline subpath pinned at Train 5 (Rust route + mount landed earlier).
    // but no public pin yet. Flip this scan when the pin lands.
    const timelinePins = [...pins].filter((pin) => /^GET customers\/.+timeline$/.test(pin));
    expect(timelinePins).toEqual(["GET customers/{id}/timeline"]);
  });
});
