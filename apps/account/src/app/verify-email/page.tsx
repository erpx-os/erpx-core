import type { Metadata } from "next";

export const metadata: Metadata = { title: "Verify email | ERPX Account" };

// App-owned entry; shared payloads do not import another application.
export { default } from "@erpx/product-account-ui/routes/verify-email/page";
