import 'server-only';
import { currentSession } from '@erpx/identity-access-server/public/authorization';
import type {
  NativePayrollRun,
  NativePayrollRunDetail,
  NativePayrollSummaryRow,
  NativePayrollWorkRow,
  NativePeoplePayrollReadInput,
} from '../../public/native-payroll-summary';

export function createNextNativePeoplePayrollSummaryReader(
  read: (
    incoming: Pick<Headers, 'get'>,
    input: NativePeoplePayrollReadInput,
    signal?: AbortSignal,
  ) => Promise<NativePayrollSummaryRow[]>,
) {
  return async (input: NativePeoplePayrollReadInput, signal?: AbortSignal) =>
    read((await currentSession()).requestHeaders, input, signal);
}

export function createNextNativePeoplePayrollRunsReader(
  runs: (
    incoming: Pick<Headers, 'get'>,
    input: NativePeoplePayrollReadInput,
    signal?: AbortSignal,
  ) => Promise<NativePayrollRun[]>,
) {
  return async (input: NativePeoplePayrollReadInput, signal?: AbortSignal) =>
    runs((await currentSession()).requestHeaders, input, signal);
}

export function createNextNativePeoplePayrollDetailReader(
  detail: (
    incoming: Pick<Headers, 'get'>,
    input: NativePeoplePayrollReadInput,
    signal?: AbortSignal,
  ) => Promise<NativePayrollRunDetail>,
) {
  return async (input: NativePeoplePayrollReadInput, signal?: AbortSignal) =>
    detail((await currentSession()).requestHeaders, input, signal);
}

export function createNextNativePeoplePayrollWorkRowsReader(
  workRows: (
    incoming: Pick<Headers, 'get'>,
    input: NativePeoplePayrollReadInput,
    signal?: AbortSignal,
  ) => Promise<NativePayrollWorkRow[]>,
) {
  return async (input: NativePeoplePayrollReadInput, signal?: AbortSignal) =>
    workRows((await currentSession()).requestHeaders, input, signal);
}
