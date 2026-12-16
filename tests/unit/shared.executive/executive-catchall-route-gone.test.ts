import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

/**
 * Executive catch-all route-retirement pin (r16w05).
 *
 * Every subpath of the retained TS catch-all
 * `GET|POST /api/v1/holdings/{holdingSlug}/executive/{...path}` is served
 * by a mounted Rust router behind gateway pins; the TS handler and the
 * launcher re-export stay deleted. Evidence search/read uses the live
 * canvas report-scoped shape only (`/{reportId}/evidence...`, f34 L1);
 * the literal TS `/executive/evidence...` shape has no live caller.
 * Internal server-to-server reads (ezze-demo metrics/narrative/documents,
 * metric-sources, evidence-access) call the private PDA base directly
 * and need no Holding-host gateway pin.
 */
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const HANDLER =
  'products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/executive/[[...path]]/route.ts';
const REEXPORT =
  'apps/launcher/src/app/api/v1/holdings/[holdingSlug]/executive/[[...path]]/route.ts';
const PDA = 'platform/composition/src/private_development_api.rs';
const GATEWAY_PATHS = 'scripts/local/native-api-paths.json';

describe('executive catch-all TS handler stays deleted', () => {
  it('has no Next handler or launcher re-export on disk', () => {
    expect(existsSync(resolve(root, HANDLER)), HANDLER).toBe(false);
    expect(existsSync(resolve(root, REEXPORT)), REEXPORT).toBe(false);
  });

  it('keeps no dangling package export for the deleted catch-all route', () => {
    const pkg = read('products/apps/ui/package.json');
    expect(pkg).not.toContain(
      './routes/api/v1/holdings/[holdingSlug]/executive/[[...path]]/route',
    );
  });
});

describe('executive catch-all subpaths are served by native routers', () => {
  it('serves library/view/data/context/recipient reads from collaboration', () => {
    const http = read('modules/collaboration/server/src/adapters/executive_report_http.rs');
    for (const route of [
      '"/api/v1/holdings/{holding_slug}/executive"',
      '"/api/v1/holdings/{holding_slug}/executive/{report_id}"',
      '"/api/v1/holdings/{holding_slug}/executive/{report_id}/data"',
      '"/api/v1/holdings/{holding_slug}/executive/{report_id}/context"',
      '"/api/v1/holdings/{holding_slug}/executive/{report_id}/recipients"',
      '"/api/v1/holdings/{holding_slug}/executive/{report_id}/preview-contexts"',
      '"/api/v1/holdings/{holding_slug}/executive/{report_id}/transfer-candidates"',
    ]) {
      expect(http).toContain(route);
    }
  });

  it('serves report commands and generation from composition routers', () => {
    const reports = read('platform/composition/src/executive_reports.rs');
    for (const action of ['save', 'share', 'preview', 'transfer', 'revoke', 'restore']) {
      expect(reports).toContain(`executive/{report_id}/${action}`);
    }
    const generation = read('platform/composition/src/executive_generation.rs');
    expect(generation).toContain('executive/{report_id}/generate');
    expect(generation).toContain('executive/{report_id}/cancel');
    expect(generation).toContain('executive/{report_id}/jobs');
  });

  it('serves events, ezze-demo and evidence-access from runtime routers', () => {
    expect(read('platform/runtime/server/src/adapters/executive_events_http.rs')).toContain(
      '"/api/v1/holdings/{holding_slug}/executive/{report_id}/events"',
    );
    expect(read('platform/runtime/server/src/adapters/executive_ezze_http.rs')).toContain(
      '"/api/v1/holdings/{holding_slug}/executive/ezze-demo"',
    );
    expect(read('platform/runtime/server/src/adapters/executive_evidence_http.rs')).toContain(
      '"/api/v1/holdings/{holding_slug}/executive/evidence-access"',
    );
  });

  it('serves report-scoped evidence search/read from the runtime router', () => {
    const http = read('platform/runtime/server/src/adapters/executive_evidence_read_http.rs');
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/executive/{report_id}/evidence"',
    );
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/executive/{report_id}/evidence/{metric}/{record_id}"',
    );
    expect(read('platform/runtime/server/src/public/executive_evidence.rs')).toContain(
      'executive_evidence_read_http_router',
    );
  });

  it('mounts every executive router in the private development API', () => {
    const pda = read(PDA);
    for (const mount of [
      'executive_reads::executive_reads_router',
      'executive_ezze::executive_ezze_router',
      'executive_generation::executive_generation_router',
      'executive_reports::executive_reports_router',
      'executive_report_http::executive_report_router',
      'executive_events::executive_events_router',
      'executive_evidence::executive_evidence_http_router',
      'executive_evidence::executive_evidence_read_http_router',
    ]) {
      expect(pda).toContain(mount);
    }
  });
});

describe('executive catch-all gateway pins route to native on Holding hosts', () => {
  it('pins every browser-facing executive method and subpath', () => {
    const config = JSON.parse(read(GATEWAY_PATHS)) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    expect(config.holdingPaths).toEqual(
      expect.arrayContaining([
        { method: 'GET', path: 'executive' },
        { method: 'POST', path: 'executive' },
        { method: 'GET', path: 'executive/{id}' },
        { method: 'POST', path: 'executive/{id}' },
        { method: 'GET', path: 'executive/{id}/data' },
        { method: 'GET', path: 'executive/{id}/context' },
        { method: 'GET', path: 'executive/{id}/recipients' },
        { method: 'GET', path: 'executive/{id}/preview-contexts' },
        { method: 'GET', path: 'executive/{id}/transfer-candidates' },
        { method: 'GET', path: 'executive/{id}/events' },
        { method: 'GET', path: 'executive/{id}/jobs' },
        { method: 'GET', path: 'executive/{id}/evidence' },
        { method: 'GET', path: 'executive/{id}/evidence/{metric}/{recordId}' },
        { method: 'POST', path: 'executive/{id}/generate' },
        { method: 'POST', path: 'executive/{id}/cancel' },
        { method: 'POST', path: 'executive/{id}/save' },
        { method: 'POST', path: 'executive/{id}/share' },
        { method: 'POST', path: 'executive/{id}/preview' },
        { method: 'POST', path: 'executive/{id}/transfer' },
        { method: 'POST', path: 'executive/{id}/revoke' },
        { method: 'POST', path: 'executive/{id}/restore' },
        { method: 'POST', path: 'executive/ezze-demo' },
        { method: 'GET', path: 'executive/connections' },
        { method: 'POST', path: 'executive/connections' },
      ]),
    );
  });
});
