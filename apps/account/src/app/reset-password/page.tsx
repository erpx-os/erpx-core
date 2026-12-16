import type { Metadata } from "next";

export const metadata: Metadata = { title: "Reset password | ERPX Account" };

// App-owned entry; shared payloads do not import another application.
export { default } from "@erpx/product-account-ui/routes/reset-password/page";
