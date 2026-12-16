import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

// Route-gone + pair lock for retire.customer_360.next-read-family(-2).
// HTTP-executing Rust owns the deleted Next handlers. Of the 69 plan
// kinds, 66 retired family-2 (zero production executors; native ports
// execute owner-side); the 3 live kinds + 1 lock stay plan-only (TS
// executes on the caller unit) until read-execute/whole-command ports land.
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
    // Family-2: 66 dead kinds deleted; 3 live RD kinds + 1 lock remain.
    expect(registry.match(/pub const RD_/g)?.length).toBe(3);
    expect(registry.match(/pub const LK_/g)?.length).toBe(1);
    expect(registry).not.toContain('pub const RD_TIMELINE_EVENTS_32');
    expect(registry).not.toContain('pub const RD_TIMELINE_DIRECTORY_1');
    expect(registry).not.toContain('pub const RD_PORTAL_ACTION_BY_KEY');
    expect(registry).not.toContain('const SQL_TIMELINE_DIRECTORY_1');
    expect(registry).toContain('"c360_rd_timeline_events_32"'); // tombstone pin
    const bridge = readFileSync(
      resolve(repoRoot, 'modules/customer-360/server/src/adapters/native-customer-360-read.ts'),
      'utf8',
    );
    expect(bridge).toContain('ERPX_NATIVE_CUSTOMER_360_READ_CONFIG');
    expect(bridge).toContain('/customer-360/read-plan');
    expect(bridge).not.toContain('executeNativeAll');
    expect(bridge).not.toContain('c360_rd_timeline_directory');
    expect(bridge).not.toContain('c360_rd_portal_action');
    expect(bridge).not.toContain('rdSeq(');
    const obligations = readFileSync(
      resolve(repoRoot, 'modules/customer-360/server/src/adapters/package-obligations.ts'),
      'utf8',
    );
    // Plan-only hold: the caller unit still executes the planned statement.
    expect(obligations).toContain('executeNativeAll');
    const commerce = readFileSync(
      resolve(repoRoot, 'modules/commerce/server/src/adapters/executive-metric-projections.ts'),
      'utf8',
    );
    // Plan-only hold: the commerce caller unit still executes the metric plan.
    expect(commerce).toContain('nativeC360TimelineMetricStatement');
    expect(commerce).toContain('executeNativeAll');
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
