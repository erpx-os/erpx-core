import 'server-only';
import {nativeFinanceReadScalarFirst} from './native-finance-read';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
/** Absence means no terminal proof, never a permissive zero. The original
 * old schema remains usable before the additive migration is reviewed. */
export async function serviceNoChargeSchemaAvailable(database:SqlDatabase){return !!await nativeFinanceReadScalarFirst<boolean>('finance_rd_service_no_charge_schema', [], database, 'present');}
// A valid new decision cannot commit without updating its exact Invoice.
// Callers already hold finance_invoices SHARE before reading the view; that
// fences decision insertion and migration DDL without a catalogue SELECT in
// the query-free source-lease phase. (The completed-sources statement lives
// in the native owner; the unused TypeScript copy was deleted.)
