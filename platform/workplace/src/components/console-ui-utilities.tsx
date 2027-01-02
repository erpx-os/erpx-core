"use client";
import { useWorkspacePathname } from "./product-link-context";
import type { ComponentProps } from "react";
import { AccountSwitcher } from "@erpx/platform-workplace/routes/holdings/[holdingSlug]/account-switcher";
import { CurrencySelector } from "@erpx/finance-ui/components/money/currency-provider";
import { WorkplaceNavigation, CommandSearch } from "@erpx/platform-workplace/components/workplace-controls";
import type { UiAppearance } from "@erpx/platform-ui/components/appearance";

/** Explicit caller policy: specialized workspaces keep the original utility UI. */
function useConsoleAppearance(): UiAppearance {
  const pathname = useWorkspacePathname();
  const specialized = /\/(?:pms|pos|hospitality|calendar|executive|planning)(?:\/|$)|\/people(?:$|\/(?:organization|move|roster)(?:\/|$))|\/technology(?:\/|$)/.test(pathname);
  return specialized ? "legacy" : "standard";
}
export function ConsoleAccountSwitcher(props: ComponentProps<typeof AccountSwitcher>) {
  return <AccountSwitcher {...props} appearance={useConsoleAppearance()} />;
}
export function ConsoleCurrencySelector() {
  return <CurrencySelector appearance={useConsoleAppearance()} />;
}

export function ConsoleWorkplaceNavigation(props: ComponentProps<typeof WorkplaceNavigation>) {
 return <WorkplaceNavigation {...props} appearance={useConsoleAppearance()} />;
}
export function ConsoleCommandSearch(props: ComponentProps<typeof CommandSearch>) {
 return <CommandSearch {...props} appearance={useConsoleAppearance()} />;
}
