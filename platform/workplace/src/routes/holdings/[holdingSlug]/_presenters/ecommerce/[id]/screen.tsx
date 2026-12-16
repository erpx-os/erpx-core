import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";

import { ActionLink as UiActionLink } from "@erpx/platform-ui/components/foundation";
import { RecordLink as Link } from "@erpx/records-ui/components/record-link";
import { requireWorkContext, publicScope } from "@erpx/identity-access-server/public/authorization";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { pageError } from "@erpx/work-projection-server/public/page-error";
import { ecommerceCheckoutParts } from "@erpx/ecommerce-server/public/ecommerce";
import { nativeEcommerceCheckoutDetailPage } from "@erpx/sales-ui/public/native-ecommerce-checkout-page";
import { EcommerceCheckoutControls } from "@erpx/records-ui/components/loaders/modules--ecommerce-checkout-controls";
import { PageContent, Card } from "@erpx/platform-ui/components/foundation";
export const dynamic = "force-dynamic";
export default async function Page({
  params,
}: {
  params: Promise<{ holdingSlug: string; id: string }>;
}) {
  const { holdingSlug, id } = await params,
    actor = await requireWorkContext(holdingSlug),
    base = workspaceBase(publicScope(actor));
  // Checkout core comes from the native `{checkout}` reply only (503
  // when unset, no TS fallback); order/links/purchase come from
  // `ecommerceCheckoutParts` merged under the native checkout.
  const native = await nativeEcommerceCheckoutDetailPage(actor, id).catch((error) =>
    pageError(error, holdingSlug),
  );
  const ownerParts = await ecommerceCheckoutParts(actor, id).catch((error) =>
    pageError(error, holdingSlug),
  );
  const data = { checkout: native.checkout, ...ownerParts };
  return (
    <PageContent as="div" className="ui-page-content">
      <Link href={canonicalUiHref(`${base}/ecommerce`)}>E-commerce</Link>
      <h1>{String(data.order.order.number)}</h1>
      <Card as="section" appearance="standard" className="ui-panel">
        <h2>Checkout</h2>
        <p>Status: {String(data.checkout.status)}</p>
        <p>Sales owner status: {String(data.order.order.state)}</p>
        <p>Checkout version: {String(data.checkout.version)}</p>
      </Card>
      <EcommerceCheckoutControls base={base} data={data} />
      <Card as="section" appearance="standard" className="ui-panel">
        <h2>Fulfillment links</h2>
        {data.fulfillmentLinks.map((x) => (
          <p key={String(x.id)}>
            {String(x.fulfillment_id)} · {String(x.status)}
          </p>
        ))}
      </Card>
      <Card as="section" appearance="standard" className="ui-panel">
        <h2>Return links</h2>
        {data.returnLinks.map((x) => (
          <p key={String(x.id)}>
            {String(x.commerce_return_id)} · {String(x.current_return_status)}
          </p>
        ))}
      </Card>
      <UiActionLink appearance="standard" variant="primary"

        href={canonicalUiHref(`${base}/commerce/orders/${data.checkout.sales_order_id}`)}
      >
        Open Sales order
      </UiActionLink>
    </PageContent>
  );
}
