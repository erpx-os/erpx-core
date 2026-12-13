import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeOperationsFragment, OPERATIONS_FRAGMENT_EXISTS_HEAD, OPERATIONS_FRAGMENT_EXISTS_HEAD_OPEN_NL4 } from './native-operations-plan';
/** Owner EXISTS head, planned by the native caller-unit fragment contract.
 *  The closed separator set is exactly the shapes production callers render:
 *  no gap, or the newline-plus-four-spaces gap after `EXISTS(`. Every other
 *  separator fails closed instead of composing caller SQL. */
export const OPERATIONS_EXISTS_HEAD = (openSep = '') => {
  if (openSep === '') return nativeOperationsFragment(OPERATIONS_FRAGMENT_EXISTS_HEAD);
  if (openSep === '\n    ') return nativeOperationsFragment(OPERATIONS_FRAGMENT_EXISTS_HEAD_OPEN_NL4);
  throw new ApiError(503, 'OPERATIONS_NATIVE_PLAN_UNAVAILABLE', 'The native Operations plan is unavailable.');
};
