import "server-only";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativeProcurementFragment } from "./native-procurement-read";

/** Resolve the original consolidated Purchase receipt owner predicate. The
 * exact owner bytes (primary receipt witness plus the receipt binding and
 * foreign-receipt witnesses) are planned in Rust per alias; no SQL is
 * composed here. Only the production aliases are registered — any other
 * alias fails closed like the native read bridge. */
const OWNER_FRAGMENTS: Readonly<Record<string, string>> = {
  r: "procurement_frag_supplier_bill_owner_r",
  procurement_bill_source: "procurement_frag_supplier_bill_owner_bill_source",
};
export async function supplierBillOwnerPredicate(alias: string): Promise<string> {
  const kind = OWNER_FRAGMENTS[alias];
  if (!kind) {
    throw new ApiError(503, "PROCUREMENT_NATIVE_READ_UNAVAILABLE", "The native Procurement read service is unavailable.");
  }
  return nativeProcurementFragment(kind);
}
