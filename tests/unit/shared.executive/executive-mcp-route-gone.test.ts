import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

/**
 * Executive MCP route-retirement pin (r16w05).
 *
 * `GET|POST|DELETE /api/mcp/executive` is served by the native Rust MCP
 * transport in `erpx-platform-runtime-server` (stateless Streamable HTTP,
 * JSON-RPC tools/list + tools/call, bearer principal rechecks, shared
 * per-minute rate budget, token touch and final audit on the Control
 * pool). The TS handler built on the MCP SDK and the launcher re-export
 * stay deleted; the native rate-limit authority
 * (`POST /api/v1/executive/mcp/rate-limit`) is unchanged.
 */
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const HANDLER = 'products/apps/ui/src/routes/api/mcp/executive/route.ts';
const REEXPORT = 'apps/launcher/src/app/api/mcp/executive/route.ts';
const PDA = 'platform/composition/src/private_development_api.rs';
const GATEWAY_PATHS = 'scripts/local/native-api-paths.json';

describe('executive MCP TS handler stays deleted', () => {
  it('has no Next handler or launcher re-export on disk', () => {
    expect(existsSync(resolve(root, HANDLER)), HANDLER).toBe(false);
    expect(existsSync(resolve(root, REEXPORT)), REEXPORT).toBe(false);
  });

  it('keeps no dangling package export for the deleted MCP route', () => {
    const pkg = read('products/apps/ui/package.json');
    expect(pkg).not.toContain('./routes/api/mcp/executive/route');
  });
});

describe('executive MCP is served by the native Rust transport', () => {
  it('registers the exact MCP route behind the public router', () => {
    const http = read('platform/runtime/server/src/adapters/executive_mcp.rs');
    expect(http).toContain('.route("/api/mcp/executive", routing::any(handle))');
    expect(http).toContain('pub fn executive_mcp_router(');
    expect(read('platform/runtime/server/src/public/executive_mcp.rs')).toContain(
      'executive_mcp_router',
    );
  });

  it('keeps the five retained tools and Control touch/audit statements', () => {
    const domain = read('platform/runtime/server/src/domain/executive_mcp.rs');
    for (const tool of [
      'list_dashboards',
      'get_dashboard',
      'get_dashboard_data',
      'list_metrics',
      'query_metric',
    ]) {
      expect(domain).toContain(`"${tool}"`);
    }
    const http = read('platform/runtime/server/src/adapters/executive_mcp.rs');
    expect(http).toContain('runtime_stmt_16');
    expect(http).toContain('runtime_stmt_17');
    expect(http).toContain('UPDATE executive_external_tokens SET last_used_at=$1');
    expect(http).toContain('INSERT INTO executive_mcp_audit(');
  });

  it('mounts the MCP router in the private development API', () => {
    expect(read(PDA)).toContain('executive_mcp::executive_mcp_router');
  });
});

describe('executive MCP gateway pins route to native', () => {
  it('pins GET, POST and DELETE on the registered Holding host', () => {
    const config = JSON.parse(read(GATEWAY_PATHS)) as {
      platform: Array<{ host: string; method: string; path: string }>;
    };
    expect(config.platform).toEqual(
      expect.arrayContaining([
        { host: 'acme.jesadakorn.com', method: 'GET', path: '/api/mcp/executive' },
        { host: 'acme.jesadakorn.com', method: 'POST', path: '/api/mcp/executive' },
        { host: 'acme.jesadakorn.com', method: 'DELETE', path: '/api/mcp/executive' },
      ]),
    );
  });
});
