// App-owned entry; shared payloads do not import another application.
// Every guest booking action dispatches to native producers in the
// product route re-exported below; do not duplicate that partition here.
export { GET, POST } from "@erpx/product-booking-ui/routes/api/public/booking/[holdingSlug]/[action]/route";
export const dynamic = "force-dynamic";
