"use client";

import { createContext, useContext, type ReactNode } from "react";
import { useDestinationSelection } from "@erpx/platform-shared-ui/lib/destination-search";
import type { NavigationContext } from "@erpx/work-projection-ui/lib/workplace-navigation";
import { productionPageCut, type PageCutEntry } from "@erpx/platform-shared-ui/lib/hospitality-page-cut";
import { ComingSoonPage } from "@erpx/platform-workplace/components/coming-soon-page";

export const FeatureNavigationContext = createContext<NavigationContext>({
  workspaceBase: "/account",
  scopeKind: "platform",
});
export function useFeatureNavigation() {
  return useContext(FeatureNavigationContext);
}
export function FeatureEnvironment({
  navigation,
  children,
  productionCatalogue,
}: {
  navigation: NavigationContext;
  children: ReactNode;
  productionCatalogue?: readonly PageCutEntry[];
}) {
  const { pathname, search } = useDestinationSelection();
  const cut =
    productionCatalogue &&
    productionPageCut(pathname, navigation.workspaceBase, search, productionCatalogue);
  return (
    <FeatureNavigationContext value={navigation}>
      {cut ? <ComingSoonPage entry={cut} base={navigation.workspaceBase} /> : children}
    </FeatureNavigationContext>
  );
}
