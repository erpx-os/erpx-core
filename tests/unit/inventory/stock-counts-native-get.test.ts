import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const domain = 'modules/inventory/server/src/adapters/native_count_reads/domain.rs';
const application = 'modules/inventory/server/src/adapters/native_count_reads/application.rs';
const http = 'modules/inventory/server/src/adapters/native_count_reads/http.rs';
const pubmod = 'modules/inventory/server/src/public/native_count_reads.rs';

describe('stock-counts native GET owner slice (W03)', () => {
  it('registers the exact retained GET paths', () => {
    const source = read(domain);
    expect(source).toContain('"/api/v1/holdings/{holding_slug}/stock-counts"');
    expect(source).toContain('"/api/v1/holdings/{holding_slug}/stock-counts/{id}"');
    expect(read(http)).toContain('.route(LIST_PATH, get(list))');
    expect(read(http)).toContain('.route(DETAIL_PATH, get(detail))');
  });

  it('keeps the retained scope, package and not-found errors exact', () => {
    const source = read(domain);
    for (const code of ['INVENTORY_SCOPE_REQUIRED', 'PACKAGE_REQUIRED', 'COUNT_NOT_FOUND']) {
      expect(source).toContain(code);
    }
    expect(source).toContain('Use a branch or holding inventory or finance assignment.');
    expect(source).toContain('Stock counts require the Supply purchase or retained history.');
    expect(source).toContain('Stock count not found in your workspace.');
    expect(source).toContain('"supply.counts"');
  });

  it('selects the retained history list and probe variants', () => {
    const source = read(application);
    expect(source).toContain('read_count_list_pg');
    expect(source).toContain('probe_kind(authority_current, enforced)');
    const domainSource = read(domain);
    for (const kind of [
      'inventory_rd_count_history_list_enforced_current',
      'inventory_rd_count_history_list_plain_stale',
      'inventory_rd_count_history_probe_enforced_current',
      'inventory_rd_count_history_probe_plain_stale',
    ]) {
      expect(domainSource).toContain(kind);
    }
  });

  it('reads detail through the flow guard, scoped row and retained children', () => {
    const source = read(application);
    expect(source).toContain('require_count_flow_read');
    expect(source).toContain('RD_COUNT_SCOPED');
    expect(source).toContain('RD_COUNT_LINES');
    expect(source).toContain('LaneReadKind::CountLotLines');
    expect(source).toContain('RD_COUNT_DECISIONS');
    expect(source).toContain('"lotLines"');
    expect(source).toContain('CountHistoryReadPort');
  });

  it('keeps options readable-only with fail-closed unbound ports', () => {
    const source = read(application);
    expect(source).toContain('read_count_options_pg');
    expect(source).toContain('CountOptionsReadPort');
    expect(source).toContain('UnavailableCountHistoryReadPort');
    expect(source).toContain('UnavailableCountOptionsReadPort');
    expect(source).toContain('INVENTORY_COUNT_READ_UNAVAILABLE');
    expect(read(http)).toContain('private, no-store');
    expect(read(http)).toContain('{"counts": counts, "options": options.into_value()}');
  });

  it('exports the public slice without a TypeScript fallback', () => {
    expect(read(pubmod)).toContain('read_count_detail_pg');
    expect(read('modules/inventory/server/src/public/mod.rs')).toContain('pub mod native_count_reads;');
    expect(read('modules/inventory/server/src/adapters/mod.rs')).toContain('mod native_count_reads;');
  });
});
