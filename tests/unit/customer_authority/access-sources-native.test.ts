import { describe, expect, it } from 'vitest';
import {
  directHoldingResourceAppAllowed,
  directHoldingResourceRoute,
} from '../../../scripts/local/native-cutover-routes';

describe('Customer Access public source routing', () => {
  const root = '/api/v1/holdings/acme/customer-access';

  it('forwards the original query to the native browser owner', () => {
    const query = '?view=sources&unknown=1';
    expect(directHoldingResourceRoute(root + query)).toMatchObject({
      holdingSlug: 'acme',
      resource: 'customer-access',
      url: root + '/browser-ingress/root' + query,
    });
  });

  it('limits public routing to Sales and marks private paths for denial', () => {
    expect(directHoldingResourceAppAllowed('customer-access', 'sales')).toBe(true);
    expect(directHoldingResourceAppAllowed('customer-access', 'compat')).toBe(false);
    expect(directHoldingResourceAppAllowed('customer-access', 'finance')).toBe(false);
    for (const path of ['/browser-ingress/root', '/binding-1/detail-history']) {
      expect(directHoldingResourceRoute(root + path)?.resource).toBe('customer-access-private');
    }
  });
});
