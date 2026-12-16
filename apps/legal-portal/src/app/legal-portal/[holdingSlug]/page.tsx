// App-owned entry; native Legal + Files ports own this surface via the
// product page. Owner-port classification lives in native-port.
import ProductPage from "@erpx/product-legal-portal-ui/routes/legal-portal/[holdingSlug]/page";
import { portFailure } from "../../../native-port";
export const dynamic = "force-dynamic";
export default async function Page(props: Parameters<typeof ProductPage>[0]) {
  try {
    return await ProductPage(props);
  } catch (e) {
    const x = e as { digest?: unknown };
    if (typeof x?.digest === "string" && x.digest.startsWith("NEXT_")) throw e;
    // Business denials (404/409) keep product handling; see portFailure.
    if (portFailure(e))
      return (
        <main>
          <h1>Shared documents unavailable</h1>
          <p>The native Legal portal service is unavailable. Please try again later.</p>
        </main>
      );
    throw e;
  }
}
