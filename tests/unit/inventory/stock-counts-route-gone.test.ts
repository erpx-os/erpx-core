import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

/**
 * Stock-counts route-retirement pin (landed with the idx39 deletion).
 *
 * The native generic Count command, count reads, initial-physical reads
 * and initial-physical commands are merged into the served private
 * router, the PDA boundary admits stock-counts GET/POST for configured
 * count targets, and the public dev gateway carries all 12 pins. The
 * Next catch-all and its app re-exports are deleted; the TS owner
 * functions stay only for direct RSC/oracle callers (follow-on).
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

describe('stock-counts native routes exist and are merged', () => {
  it('serves the exact native routes for create, update and transition', () => {
    const http = read(NATIVE_HTTP);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/stock-counts"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/stock-counts/{id}"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/stock-counts/{id}/{action}"');
    expect(http).toContain('post(create_count::<C>)');
    expect(http).toContain('post(update_count::<C>)');
    expect(http).toContain('post(transition_count::<C>)');
  });

  it('owns the initial-physical segment in the reads router', () => {
    const http = read('modules/inventory/server/src/adapters/native_initial_physical_reads/http.rs');
    expect(http).toContain('.route(WORKSPACE_PATH, get(workspace).post(seed))');
    const domain = read('modules/inventory/server/src/adapters/native_initial_physical_reads/domain.rs');
    expect(domain).toContain('WORKSPACE_PATH: &str = "/api/v1/holdings/{holding_slug}/stock-counts/initial-physical"');
    expect(domain).toContain('RECORD_PATH');
    expect(domain).toContain('FLOW_PATH');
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
    expect(composition).toContain('native_initial_physical_reads::router(');
    expect(composition).toContain('native_initial_physical_commands::router(');
  });

  it('admits stock-counts POSTs at the private boundary only for count targets', () => {
    const composition = read(COMPOSITION);
    expect(composition).toContain('let stock_counts = match (');
    expect(composition).toContain('stock_count_targets');
    expect(composition).toContain('"stock-counts"');
    expect(composition).toContain('|| stock_counts');
  });

  it('keeps the TS error contract on the native side', () => {
    const http = read(NATIVE_HTTP);
    expect(http).toContain('"ORIGIN_FORBIDDEN"');
    expect(http).toContain('"COMMAND_KEY_REQUIRED"');
    expect(http).toContain('Json(json!({"data": data}))');
  });

  it('keeps the native read and command domain paths intact', () => {
    const reads = read('modules/inventory/server/src/adapters/native_count_reads/domain.rs');
    expect(reads).toContain('LIST_PATH: &str = "/api/v1/holdings/{holding_slug}/stock-counts"');
    expect(reads).toContain('DETAIL_PATH: &str = "/api/v1/holdings/{holding_slug}/stock-counts/{id}"');
    expect(reads).toContain('PAGE_PATH: &str = "/api/v1/holdings/{holding_slug}/stock-counts/page"');
    const commands = read('modules/inventory/server/src/adapters/native_initial_physical_commands/domain.rs');
    expect(commands).toContain('FLOW_ASSIGN_PATH');
    expect(commands).toContain('ACTION_PATH');
  });
});

describe('stock-counts gateway pins', () => {
  it('proxies all twelve native stock-counts pins', () => {
    const config = JSON.parse(read(GATEWAY_PATHS)) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((entry) => entry.path.startsWith('stock-counts'));
    expect(pins).toHaveLength(12);
    expect(pins).toEqual(
      expect.arrayContaining([
        { method: 'GET', path: 'stock-counts/page' },
        { method: 'GET', path: 'stock-counts' },
        { method: 'GET', path: 'stock-counts/{id}' },
        { method: 'POST', path: 'stock-counts' },
        { method: 'POST', path: 'stock-counts/{id}' },
        { method: 'POST', path: 'stock-counts/{id}/{action}' },
        { method: 'GET', path: 'stock-counts/initial-physical' },
        { method: 'POST', path: 'stock-counts/initial-physical' },
        { method: 'GET', path: 'stock-counts/initial-physical/{id}' },
        { method: 'GET', path: 'stock-counts/initial-physical/{id}/flow' },
        { method: 'POST', path: 'stock-counts/initial-physical/{id}/flow' },
        { method: 'POST', path: 'stock-counts/initial-physical/{id}/{action}' },
      ]),
    );
  });
});

describe('stock-counts TS route is deleted', () => {
  it('has no Next handler and no app re-exports', () => {
    expect(existsSync(resolve(root, ROUTE)), ROUTE).toBe(false);
    for (const reexport of APP_REEXPORTS) {
      expect(existsSync(resolve(root, reexport)), reexport).toBe(false);
    }
    expect(read('platform/workplace/package.json')).not.toContain(
      'stock-counts/[[...path]]/route',
    );
  });
});
