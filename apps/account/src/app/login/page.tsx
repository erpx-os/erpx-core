import type { Metadata } from "next";

export const metadata: Metadata = { title: "Sign in | ERPX Account" };

// App-owned entry; shared payloads do not import another application.
export { default } from "@erpx/platform-workplace/routes/login/page";
