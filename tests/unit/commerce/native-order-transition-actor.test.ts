import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const root = resolve(import.meta.dirname ?? process.cwd(), '../../..');
const commerce = () => readFileSync(resolve(root, 'modules/commerce/server/src/adapters/commerce.ts'), 'utf8');

describe('commerce order command unit actor', () => {
  test('transitionOrder passes the actor into its unit so order.transition resolves the actor company', () => {
    expect(commerce()).toContain('applicationFor(database).transitionOrder(actor,id,input,key,unit(database,actor))');
  });

  test('requestCommerceReturn passes the actor into its unit so return line writes resolve the actor company', () => {
    expect(commerce()).toContain('applicationFor(database).requestCommerceReturn(actor,fulfillmentId,input,key,unit(database,actor))');
  });

  test('saveOrder keeps passing the actor into its unit', () => {
    expect(commerce()).toContain('applicationFor(database).saveOrder(actor,id,input,key,unit(database,actor,cookie))');
  });
});
