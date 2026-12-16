import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

/**
 * Stock-counts route-retirement pin (current truth, family NOT yet deletable).
 *
 * The native generic Count command is merged into the served private router
 * (POST create/update/transition plus the fail-closed initial-physical seed
 * segment), and the public dev gateway carries GET x3 + POST x3 pins. The
 * Next catch-all still owns the initial-physical workspace/seed/flow and the
 * Service-owned split, so the route file and its app re-exports must stay
 * until the initial-physical router is mounted with seed chaining and the
 * Service owner gets Rust-side routing. Flip the retained-branch assertions
 * when those land, then delete the route files this pin names.
 */
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const ROUTE = 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/stock-counts/[[...path]]/route.ts';
const APP_REEXPORTS = [
  'apps/sales/src/app/api/v1/holdings/[holdingSlug]/stock-counts/[[...path]]/route.ts',
  'apps/supply/src/app/api/v1/holdings/[holdingSlug]/stock-counts/[[...path]]/route.ts',
];
const NATIVE_HTTP = 'platform/composition/src/inventory_count_http.rs';
const NATIVE_COMMANDS = 'platform/composition/src/inventory_count_commands.rs';
const COMPOSITION = 'platform/composition/src/private_development_api.rs';
const GATEWAY_PATHS = 'scripts/local/native-api-paths.json';

describe('stock-counts native POST command exists and is merged', () => {
  it('serves the exact native routes for create, update and transition', () => {
    const http = read(NATIVE_HTTP);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/stock-counts"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/stock-counts/{id}"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/stock-counts/{id}/{action}"');
    expect(http).toContain('post(create_count::<C>)');
    expect(http).toContain('post(update_count::<C>)');
    expect(http).toContain('post(transition_count::<C>)');
  });

  it('owns the initial-physical segment instead of falling through to update', () => {
    const http = read(NATIVE_HTTP);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/stock-counts/initial-physical"');
    expect(http).toContain('post(seed_count::<C>)');
    expect(http).toContain('id == "initial-physical"');
  });

  it('routes Service-owned counts to the native service branch', () => {
    const commands = read(NATIVE_COMMANDS);
    const reads = read('platform/composition/src/inventory_count_reads.rs');
    expect(commands).toContain('classify_service_count_writer_pg');
    expect(reads).toContain('classify_service_count_writer_pg');
    expect(commands).not.toContain('service_count_marked');
    expect(commands).toContain('"COUNT_NOT_FOUND"');
  });

  it('is merged into the served router when count targets are configured', () => {
    const composition = read(COMPOSITION);
    expect(composition).toContain('inventory_count_http_router(');
    expect(composition).toContain('if !count_targets.is_empty()');
    expect(composition).toContain('InventoryCountHttpTarget {');
  });

  it('keeps the TS error contract on the native side', () => {
    const http = read(NATIVE_HTTP);
    expect(http).toContain('"ORIGIN_FORBIDDEN"');
    expect(http).toContain('"COMMAND_KEY_REQUIRED"');
    expect(http).toContain('Json(json!({"data": data}))');
  });
});

describe('stock-counts gateway pins', () => {
  it('proxies GET list/detail/page and POST create/update/transition', () => {
    const config = JSON.parse(read(GATEWAY_PATHS)) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((entry) => entry.path.startsWith('stock-counts'));
    expect(pins).toHaveLength(6);
    expect(pins).toEqual(
      expect.arrayContaining([
        { method: 'GET', path: 'stock-counts/page' },
        { method: 'GET', path: 'stock-counts' },
        { method: 'GET', path: 'stock-counts/{id}' },
        { method: 'POST', path: 'stock-counts' },
        { method: 'POST', path: 'stock-counts/{id}' },
        { method: 'POST', path: 'stock-counts/{id}/{action}' },
      ]),
    );
  });
});

describe('stock-counts deletion blockers (route must stay today)', () => {
  it('still owns the TS GET, initial-physical and Service branches', () => {
    expect(existsSync(resolve(root, ROUTE)), ROUTE).toBe(true);
    for (const reexport of APP_REEXPORTS) {
      expect(existsSync(resolve(root, reexport)), reexport).toBe(true);
    }
    const route = read(ROUTE);
    for (const retained of [
      'nativeCountList',
      'nativeCountDetail',
      'initialPhysicalStockCountWorkspace',
      'initialPhysicalStockCountFlow',
      'transitionInitialPhysicalStockCount',
      'assignInitialPhysicalStockCountFlow',
      'nativeStockCountSave',
      'nativeStockCountTransition',
    ]) {
      expect(route).toContain(retained);
    }
    // No native GET handler exists in the POST ingress router: the native
    // count reads live in their own router (`native_count_reads`).
    expect(read(NATIVE_HTTP)).not.toContain('routing::get');
  });
});
