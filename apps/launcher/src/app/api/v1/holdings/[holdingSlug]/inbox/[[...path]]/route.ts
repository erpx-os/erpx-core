// App-owned entry; shared payloads do not import another application.
export { POST } from "@erpx/product-apps-ui/routes/api/v1/holdings/[holdingSlug]/inbox/[[...path]]/route";
export const dynamic = "force-dynamic";
