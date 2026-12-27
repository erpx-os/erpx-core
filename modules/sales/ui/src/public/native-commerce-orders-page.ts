import 'server-only';
import { oasisDemoStagingEnabled } from '@erpx/platform-contracts/holding-hosts';
import { currentSession, type WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { SalesEditorOptions } from '@erpx/commerce-server/public/sales-editor';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { holdingResources } from '@erpx/platform-runtime-server/public/runtime';
import { commerceEntrypointFacts } from '@erpx/commerce-server/public/entrypoint-facts';
import {
  createNativeCommerceOrdersClient,
  nativeCommerceOrdersAvailable,
  nativeCommerceOrdersConfiguration,
  nativeCommerceOrdersFailure,
  NativeCommerceOrdersError,
  type NativeCommerceOrderDocument,
  type NativeCommerceOrderReceipt,
  type NativeCommerceOrderSaveInput,
  type NativeCommerceOrderSaveReceipt,
  type NativeCommerceFulfillmentReceipt,
  type NativeCommerceGoodsReceiptInput,
  type NativeCommerceSalesDeliveryInput,
  type NativeCommerceServiceCompletionInput,
  type NativeCommerceOrderTransitionInput,
  type NativeCommerceOrdersPageContext,
  type NativeCommerceOrdersReadInput,
} from '@erpx/commerce-ui/public/native-commerce-orders';
import { nativeSalesDocumentTransitionEligible } from './native-sales-documents';

export { nativeCommerceOrdersAvailable };
export type {
  NativeCommerceOrderDocument,
  NativeCommerceOrderLineRow,
  NativeCommerceOrderReceipt,
  NativeCommerceOrderRow,
  NativeCommerceOrderSaveInput,
  NativeCommerceOrderSaveReceipt,
  NativeCommerceFulfillmentReceipt,
  NativeCommerceSalesAllocationInput,
  NativeCommerceSalesDeliveryInput,
  NativeCommerceServiceCompletionInput,
  NativeCommerceOrderTransitionInput,
} from '@erpx/commerce-ui/public/native-commerce-orders';

export function nativeCommerceOrdersPageContext(
  actor: WorkContext,
): NativeCommerceOrdersPageContext {
  if (!actor.authority || !actor.iam)
    throw new NativeCommerceOrdersError('NATIVE_COMMERCE_ORDER_CONTEXT_CHANGED');
  return {
    userId: actor.userId,
    holdingId: actor.holdingId,
    holdingSlug: actor.holdingSlug,
    companyId: actor.companyId,
    branchId: actor.branchId,
    departmentId: actor.departmentId,
    assignmentId: actor.assignmentId,
    role: actor.role,
    assignmentScope: actor.assignmentScope,
    scope: actor.scope,
    authority: actor.authority,
    modules: actor.modules,
    iam: actor.iam,
  };
}

function expected(context: NativeCommerceOrdersPageContext) {
  if (!context.authority || !context.iam)
    throw new NativeCommerceOrdersError('NATIVE_COMMERCE_ORDER_CONTEXT_CHANGED');
  return {
    companyId: context.companyId,
    assignmentId: context.assignmentId,
    revision: context.authority.revision,
    assignmentVersion: context.authority.assignmentVersion,
  } as const;
}

function scope(context: NativeCommerceOrdersPageContext) {
  return {
    branchSlug: context.scope.kind === 'holding' ? undefined : context.scope.branchSlug,
    departmentSlug:
      context.scope.kind === 'department' ? context.scope.departmentSlug : undefined,
  };
}

function readInput(context: NativeCommerceOrdersPageContext): NativeCommerceOrdersReadInput {
  return {
    holdingSlug: context.holdingSlug,
    ...scope(context),
    expected: expected(context),
  };
}

function client() {
  const raw = process.env.ERPX_NATIVE_COMMERCE_ORDER_CONFIG;
  if (raw === undefined) return undefined;
  try {
    return createNativeCommerceOrdersClient(nativeCommerceOrdersConfiguration(raw));
  } catch (error) {
    const failure = nativeCommerceOrdersFailure(error);
    if (failure) throw new ApiError(failure.status, failure.code, failure.message);
    throw error;
  }
}

function fail(error: unknown): never {
  const failure = nativeCommerceOrdersFailure(error);
  if (failure) throw new ApiError(failure.status, failure.code, failure.message);
  throw error;
}

/**
 * Native Commerce order document read. An unset configuration retains the
 * TypeScript reader; once configured, an invalid or failed native read is
 * surfaced and never silently replaced.
 */
export async function nativeCommerceOrderPage(
  actor: WorkContext,
  id: string,
): Promise<NativeCommerceOrderDocument | undefined> {
  const native = client();
  if (!native) {
    if (oasisDemoStagingEnabled(process.env)) {
      throw new ApiError(
        503,
        'NATIVE_COMMERCE_ORDER_UNAVAILABLE',
        'The native Commerce order service is unavailable.',
      );
    }
    return undefined;
  }
  try {
    const context = nativeCommerceOrdersPageContext(actor);
    return await native.detail((await currentSession()).requestHeaders, context, id, readInput(context));
  } catch (error) {
    return fail(error);
  }
}

export async function nativeSalesEditorOptions(actor: WorkContext): Promise<SalesEditorOptions> {
  const native = client();
  if (!native) throw new ApiError(503, 'NATIVE_COMMERCE_ORDER_UNAVAILABLE', 'The native Commerce order service is unavailable.');
  try {
    const context = nativeCommerceOrdersPageContext(actor);
    return await native.editorOptions((await currentSession()).requestHeaders, context, readInput(context));
  } catch (error) {
    return fail(error);
  }
}

/**
 * Quotation and sales-order writes are owned by Commerce when the native
 * service is selected. The native owner enforces the kind lock, the
 * draft-only update and not-found on the locked row, so no TypeScript
 * facts preflight selects the save path. An unset configuration fails a
 * quote save closed here, mirroring the transition gate below; a sales
 * save still returns undefined and the retained route fails closed
 * instead of falling back to the TypeScript writer.
 */
export async function nativeCommerceOrderSave(
  actor: WorkContext,
  id: string | null,
  input: NativeCommerceOrderSaveInput,
  key: string,
): Promise<NativeCommerceOrderSaveReceipt | undefined> {
  const native = client();
  if (!native) {
    if (input.kind === 'quote')
      throw new ApiError(503, 'NATIVE_COMMERCE_ORDER_UNAVAILABLE', 'The native quotation service is unavailable.');
    return undefined;
  }
  if (input.kind !== 'quote' && input.kind !== 'sales') return undefined;
  try {
    const context = nativeCommerceOrdersPageContext(actor);
    return await native.save((await currentSession()).requestHeaders, context, id, input, key, readInput(context));
  } catch (error) {
    return fail(error);
  }
}

/** Native service-completion gate for the retained fulfill route. */
export async function nativeCommerceOrderFulfill(
  actor: WorkContext,
  id: string,
  input: NativeCommerceServiceCompletionInput,
  key: string,
): Promise<NativeCommerceFulfillmentReceipt | undefined> {
  const native = client();
  if (!native) return undefined;
  let context: NativeCommerceOrdersPageContext;
  let facts: { kind: string; state: string } | null;
  try {
    context = nativeCommerceOrdersPageContext(actor);
    const write = (await holdingResources(actor.holdingId)).write;
    facts = await commerceEntrypointFacts(write).orderFacts(id, actor.companyId);
  } catch {
    throw new ApiError(
      503,
      'NATIVE_COMMERCE_ORDER_UNAVAILABLE',
      'The native Commerce order service is unavailable.',
    );
  }
  if (!facts || facts.kind !== 'sales' || !['confirmed', 'partially_fulfilled'].includes(facts.state))
    return undefined;
  try {
    return await native.fulfill((await currentSession()).requestHeaders, context, id, input, key, readInput(context));
  } catch (error) {
    return fail(error);
  }
}

/**
 * Native sales goods/mixed delivery reachable from the retained fulfill route.
 * Unlike the bounded read/save gates this path is native-only: an unset,
 * unavailable or non-sales order fails closed with 503 and is never silently
 * replaced by the TypeScript writer.
 */
export async function nativeCommerceSalesDelivery(
  actor: WorkContext,
  id: string,
  input: NativeCommerceSalesDeliveryInput,
  key: string,
): Promise<NativeCommerceFulfillmentReceipt> {
  const unavailable = () =>
    new ApiError(
      503,
      'NATIVE_COMMERCE_ORDER_UNAVAILABLE',
      'The native Commerce sales delivery is unavailable.',
    );
  const native = client();
  if (!native) throw unavailable();
  let context: NativeCommerceOrdersPageContext;
  let facts: { kind: string; state: string } | null;
  try {
    context = nativeCommerceOrdersPageContext(actor);
    const write = (await holdingResources(actor.holdingId)).write;
    facts = await commerceEntrypointFacts(write).orderFacts(id, actor.companyId);
  } catch {
    throw unavailable();
  }
  if (
    !facts ||
    facts.kind !== 'sales' ||
    !['confirmed', 'partially_fulfilled'].includes(facts.state)
  )
    throw unavailable();
  try {
    return await native.deliverSales((await currentSession()).requestHeaders, context, id, input, key, readInput(context));
  } catch (error) {
    return fail(error);
  }
}

/** Native purchase goods-receipt gate for the retained fulfill route. */
export async function nativeCommerceGoodsReceipt(
  actor: WorkContext,
  id: string,
  input: NativeCommerceGoodsReceiptInput,
  key: string,
): Promise<NativeCommerceFulfillmentReceipt | undefined> {
  const native = client();
  if (!native) return undefined;
  let context: NativeCommerceOrdersPageContext;
  let facts: { kind: string; state: string } | null;
  try {
    context = nativeCommerceOrdersPageContext(actor);
    const write = (await holdingResources(actor.holdingId)).write;
    facts = await commerceEntrypointFacts(write).orderFacts(id, actor.companyId);
  } catch {
    throw new ApiError(
      503,
      'NATIVE_COMMERCE_ORDER_UNAVAILABLE',
      'The native Commerce order service is unavailable.',
    );
  }
  if (!facts || facts.kind !== 'purchase' || !['confirmed', 'partially_fulfilled'].includes(facts.state))
    return undefined;
  try {
    return await native.goodsReceipt((await currentSession()).requestHeaders, context, id, input, key, readInput(context));
  } catch (error) {
    return fail(error);
  }
}

/**
 * Native transition gate for the retained route. Unset configuration or an
 * order/action outside this bounded slice returns undefined so the retained
 * path remains authoritative. Once an order/action is native-eligible, a
 * configured native failure is surfaced and never replaced by the retained
 * command.
 */
export async function nativeCommerceOrderTransition(
  actor: WorkContext,
  id: string,
  input: NativeCommerceOrderTransitionInput,
  key: string,
): Promise<NativeCommerceOrderReceipt | undefined> {
  const native = client();
  let facts: { kind: string; state: string } | null;
  try {
    const write = (await holdingResources(actor.holdingId)).write;
    facts = await commerceEntrypointFacts(write).orderFacts(id, actor.companyId);
  } catch {
    // The preflight is part of the configured native path; a failure must not
    // fall back to the retained command.
    throw new ApiError(
      503,
      'NATIVE_COMMERCE_ORDER_UNAVAILABLE',
      'The native Commerce order service is unavailable.',
    );
  }
  if (!facts) return undefined;
  if (!nativeSalesDocumentTransitionEligible(facts.kind, facts.state, input.action))
    return undefined;
  if (!native) {
    if (facts.kind === 'quote')
      throw new ApiError(503, 'NATIVE_COMMERCE_ORDER_UNAVAILABLE', 'The native quotation service is unavailable.');
    return undefined;
  }
  try {
    const context = nativeCommerceOrdersPageContext(actor);
    return await native.transition((await currentSession()).requestHeaders, context, id, input, key, readInput(context));
  } catch (error) {
    return fail(error);
  }
}
