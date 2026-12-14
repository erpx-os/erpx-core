/**
 * TEST ORACLE — lane 341 retired the commerce `final-root-owner-projection-sources`
 * adapter/public pair. The customer-authority r40/r46 suites still compose
 * their STAFF/ORDERS fragments from these closed projections.
 * retire.commerce.next-read-family-22: the texts are owned by the native
 * `commerce_rd_dedupe_*` fragment kinds in `native_commerce_read_sql.rs`;
 * this oracle extracts the Rust constants verbatim so the sync shape stays.
 */
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const rust = readFileSync(
  resolve(import.meta.dirname ?? process.cwd(), '../../modules/commerce/server/src/adapters/native_commerce_read_sql.rs'),
  'utf8',
);
const text = (name: string): string => {
  const match = rust.match(new RegExp(`const SQL_DEDUPE_${name}: &str = r#"(.*?)"#;`));
  if (!match) throw new Error(`final-root oracle: SQL_DEDUPE_${name} missing from native registry`);
  return match[1];
};

export const finalRootOwnerProjectionSources = {
  commerce_fulfillments: text('FULFILLMENTS'),
  commerce_orders: text('ORDERS'),
  commerce_products: text('PRODUCTS'),
  commerce_returns: text('RETURNS'),
} as const;
