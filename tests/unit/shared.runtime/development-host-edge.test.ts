import { expect, it } from 'vitest';
import { appProcessAccepted } from '../../../scripts/testing/development-host-edge';

it('admits only the exact entry app on 200, 503 and 404', () => {
  for (const status of [200, 503, 404]) {
    expect(appProcessAccepted(status, 'finance', 'finance'), `${status} exact`).toBe(true);
    expect(appProcessAccepted(status, 'sales', 'sales'), `${status} other entry`).toBe(true);
  }
});
it('rejects 500 and every non-admitted status even with the exact entry header', () => {
  for (const status of [undefined, 0, 100, 201, 204, 301, 302, 400, 401, 403, 500, 502]) {
    expect(appProcessAccepted(status, 'finance', 'finance'), `${status}`).toBe(false);
  }
});
it('rejects wrong-app, empty and lookalike headers on 200, 503 and 404, including wrong-app 404', () => {
  for (const status of [200, 503, 404]) {
    for (const app of ['sales', '', 'Finance', ' finance', 'finance ', 'finance/x']) {
      expect(appProcessAccepted(status, app, 'finance'), `${status} ${JSON.stringify(app)}`).toBe(false);
    }
    expect(appProcessAccepted(status, 'finance', 'sales'), `${status} swapped entry`).toBe(false);
  }
});
it('rejects a missing header on 200, 503 and 404', () => {
  for (const status of [200, 503, 404]) {
    expect(appProcessAccepted(status, undefined, 'finance'), `${status} missing`).toBe(false);
  }
});
it('rejects duplicate header values on 200, 503 and 404', () => {
  for (const status of [200, 503, 404]) {
    for (const app of [['finance'], ['finance', 'finance'], ['finance', 'sales'], ['sales', 'finance']]) {
      expect(appProcessAccepted(status, app, 'finance'), `${status} ${JSON.stringify(app)}`).toBe(false);
    }
  }
});
