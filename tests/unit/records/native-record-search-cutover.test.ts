import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const code = (path: string) =>
  read(path)
    .split('\n')
    .filter((line) => !line.trimStart().startsWith('//') && !line.includes('assert!'))
    .join('\n');

describe('native Records search owner execution and payload parity', () => {
  it('executes real owner SQL in the Rust adapter, parameterised and finite', () => {
    const sql = code('modules/records/server/src/adapters/record_search.rs');
    for (const needle of [
      'SELECT module_id,id,title,status,version FROM workspace_records',
      'archived_at IS NULL',
      'company_id=$1',
      'module_id=ANY(',
      "module_id||'/'||id ILIKE",
      'title ILIKE',
      'ORDER BY updated_at DESC',
      'LIMIT $',
      'fetch_all(&mut *connection)',
    ]) {
      expect(sql).toContain(needle);
    }
    expect(sql).not.toContain('include_str!');
    expect(sql).not.toContain('SHOW ');
    expect(sql).not.toContain('prepare(');
    expect(sql).toContain('branch_id=$2');
    expect(sql).toContain('department_id=$2');
  });

  it('pins the exact legacy wire fields and envelope', () => {
    const domain = code('modules/records/server/src/domain/record_search.rs');
    for (const field of ['kind', 'module_id', 'id', 'title', 'status', 'version'])
      expect(domain).toContain(`"${field}"`);
    expect(domain).toContain('"target_id"');
    expect(domain).toContain('"label"');
    expect(domain).toContain('"person"');
    expect(domain).toContain('serde_json::json!({"data": self.hits})');
    expect(domain).not.toMatch(/"(?:href|\w*Href|\w*_href)"/);
    expect(domain).toContain('MAX_HITS: usize = 12');
  });

  it('resolves the session-backed search through one exact axum route and owner ports', () => {
    const http = read('modules/records/server/src/adapters/record_search_http.rs');
    expect(http).toContain('/api/v1/holdings/{holding_slug}/records/native-search');
    expect(http).toContain('router_for_holdings');
    expect(http).toContain('Vec<(SearchTarget, Arc<dyn RecordSearchBackend>)>');
    expect(http).toContain('backend.search(&host, &headers, &query)');
    expect(read('modules/records/server/src/public/record_search_http.rs')).toContain(
      'RecordSearchBackend, router_for_holdings, validate_targets',
    );
    for (const [file, needle] of [
      ['domain/mod.rs', 'pub(crate) mod record_search;'],
      ['application/mod.rs', 'pub(crate) mod record_search;'],
      ['adapters/mod.rs', 'pub(crate) mod record_search_http;'],
      ['public/mod.rs', 'pub mod record_search_http;'],
    ] as const) {
      expect(read(`modules/records/server/src/${file}`)).toContain(needle);
    }
  });

  it('mounts the session-backed owner router in the private API', () => {
    const mount = read('platform/composition/src/private_development_api.rs');
    expect(mount).toContain('record_search::SearchTarget');
    expect(mount).toContain('record_search_http::RecordSearchBackend');
    expect(mount).toContain('RecordsSearchBackend::new');
    expect(mount).toContain('record_search_http::router_for_holdings');
    expect(mount).toContain('PRIVATE_API_RECORDS_SEARCH_INVALID');
    expect(mount).not.toContain('include_str!');
    const backend = read('platform/composition/src/records_search.rs');
    expect(backend).toContain('parse_inbound_account_request');
    expect(backend).toContain('CapturedHoldingMutation::capture');
    expect(backend).toContain('x-erpx-workspace-branch');
    expect(backend).toContain('x-erpx-workspace-department');
  });

});

describe('native Records search TS transport retired', () => {
  it('has no TS transport; the gateway rewrites /records/search to the Rust native-search route', () => {
    expect(existsSync(resolve(root, 'modules/records/server/src/public/native-record-search.ts'))).toBe(false);
    const paths = JSON.parse(read('scripts/local/native-api-paths.json')) as { rewrites?: string[] };
    expect(paths.rewrites).toContain('/records/search=/records/native-search');
    expect(read('modules/records/server/src/adapters/record_search_http.rs')).toContain(
      '/api/v1/holdings/{holding_slug}/records/native-search',
    );
  });
});
