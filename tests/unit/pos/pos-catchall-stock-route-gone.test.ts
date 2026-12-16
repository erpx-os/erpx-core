import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Lane r16w15 parity guard for the two POS catch-all families:
//   /api/v1/holdings/{holdingSlug}/pos/{...path}
//   /api/v1/holdings/{holdingSlug}/pos/initial-physical-stock/{...path}
// While the TS handlers remain, this pins every subpath they serve to a
// native owner route. After the lead deletes the TS handlers and app
// re-exports, the same test passes on the gone side and keeps pinning the
// native constants that replaced them.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const exists = (path: string) => existsSync(resolve(root, path));

const posCatchall =
  'modules/pos/ui/src/routes/api/v1/holdings/[holdingSlug]/pos/[...path]/route.ts';
const posCatchallApp =
  'apps/pos/src/app/api/v1/holdings/[holdingSlug]/pos/[...path]/route.ts';
const stockCatchall =
  'modules/pos/ui/src/routes/api/v1/holdings/[holdingSlug]/pos/initial-physical-stock/[[...path]]/route.ts';
const stockCatchallApp =
  'apps/pos/src/app/api/v1/holdings/[holdingSlug]/pos/initial-physical-stock/[[...path]]/route.ts';

const oauthHttp = () => read('modules/pos/server/src/adapters/stripe_oauth_http.rs');
const readHttp = () => read('modules/pos/server/src/adapters/read_http.rs');
const imagesHttp = () => read('modules/pos/server/src/adapters/images_http.rs');
const stockHttp = () =>
  read('modules/pos/server/src/adapters/initial_physical_stock_http.rs');
const commandsDomain = () => read('modules/pos/server/src/domain/commands.rs');

describe('pos catch-all subpaths have native owners', () => {
  it('pins the TS catch-all dispatch while it remains', () => {
    if (!exists(posCatchall)) return;
    const route = read(posCatchall);
    // POST: exactly two segments; images/upload special case, otherwise
    // the dotted operation goes to posCommand.
    expect(route).toContain("path.join('/')==='images/upload'");
    expect(route).toContain("path.join(\".\")");
    expect(route).toContain('connection.oauth');
    expect(route).toContain('oauthUrl(');
    // GET: images/{id}, day/report, connect/callback only.
    expect(route).toContain("path[0]==='images'");
    expect(route).toContain("path.join('/')==='day/report'");
    expect(route).toContain('connect/callback');
    expect(route).toContain('finishPosOAuth(');
  });

  it('serves images/upload and images/{id} from the owner images router', () => {
    expect(imagesHttp()).toContain('/pos/images/upload');
    expect(imagesHttp()).toContain('/pos/images/{image_id}');
    expect(read('modules/pos/server/src/public/images_http.rs')).toContain(
      'pos_images_router',
    );
  });

  it('serves connection.oauth and connect/callback from the owner oauth router', () => {
    const http = oauthHttp();
    expect(http).toContain('/pos/connection/oauth');
    expect(http).toContain('/pos/connect/callback');
    expect(http).toContain('POS_NATIVE_PROVIDER_REQUIRED');
    expect(http).toContain('parse_connect_callback');
    const domain = read('modules/pos/server/src/domain/stripe.rs');
    expect(domain).toContain('STRIPE_CONNECT_CANCELLED');
    expect(domain).toContain('OAUTH_STATE_TTL_MS');
    expect(domain).toContain('connect.stripe.com/oauth/authorize');
    expect(read('modules/pos/server/src/public/stripe_oauth_http.rs')).toContain(
      'pos_stripe_oauth_router',
    );
    // The state mint reuses the registered owner insert statement.
    expect(read('modules/pos/server/src/adapters/stripe.rs')).toContain(
      'INSERT INTO pos_oauth_states(id,company_id,user_id,expires_at,livemode)',
    );
  });

  it('serves day/report as an alias of the native day-report read', () => {
    const http = readHttp();
    expect(http).toContain('/pos/day/report');
    expect(http).toContain('/pos/day-report');
    expect(http).toContain('read_day_report_alias');
    expect(read('modules/pos/server/src/public/read_http.rs')).toContain(
      'DAY_REPORT_ALIAS_PATH',
    );
  });

  it('covers every TS posCommand operation in the Rust operation enum', () => {
    // Operations the retained TS perform() branch handles plus the native
    // command set; connection.oauth is the one deliberate exception, owned
    // by the dedicated oauth router above.
    const domain = commandsDomain();
    for (const op of [
      'connection.create',
      'connection.refresh',
      'payment.retry',
      'payment.cancel',
      'kitchen.send',
      'sale.complete',
      'sale.charge_to_room',
      'sale.reverse_room_charge',
      'settlement.refresh',
      'settlement.map_external',
      'settlement.match',
      'exception.attach_provider',
      'exception.retry',
      'room_charge_reversal.request',
      'room_charge_reversal.approve_pms',
      'customer.create',
      'catalog.image',
      'catalog.save',
      'register.save',
      'settings.bootstrap',
      'settings.save',
      'accounting.prepare',
    ]) {
      expect(domain, op).toContain(`"${op}"`);
    }
    expect(domain).not.toContain('"connection.oauth"');
  });

  it('pins the initial-physical-stock dispatch while it remains', () => {
    if (!exists(stockCatchall)) return;
    const route = read(stockCatchall);
    expect(route).toContain('posInitialPhysicalStockCountWorkspace');
    expect(route).toContain('posInitialPhysicalStockCountFlow');
    expect(route).toContain('posInitialPhysicalStockSeed');
    expect(route).toContain('assignPosInitialPhysicalStockCountFlow');
    expect(route).toContain("'submit','approve','post','reject','cancel'");
    expect(route).toContain('masters');
  });

  it('serves the whole initial-physical-stock subtree from the owner router', () => {
    const http = stockHttp();
    expect(http).toContain('/pos/initial-physical-stock/{*path}');
    expect(http).toContain('/pos/initial-physical-stock');
    expect(read('modules/pos/server/src/public/initial_physical_stock_http.rs')).toContain(
      'pos_initial_stock_router',
    );
    const domain = read('modules/pos/server/src/domain/initial_physical_stock.rs');
    for (const action of ['submit', 'approve', 'post', 'reject', 'cancel']) {
      expect(domain, action).toContain(action);
    }
  });

  it('is route-gone compatible: deleted TS handlers stay deleted', () => {
    if (!exists(posCatchall)) {
      expect(exists(posCatchallApp)).toBe(false);
    }
    if (!exists(stockCatchall)) {
      expect(exists(stockCatchallApp)).toBe(false);
    }
  });
});
