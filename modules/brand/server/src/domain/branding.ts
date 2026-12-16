export type DocumentBrandMode = "holding" | "branch" | "both";

export type WorkspaceBrand = {
  scopeKind: "holding" | "branch";
  scopeId: string;
  label: string;
  initials: string;
  primaryUrl: string | null;
  inverseUrl: string | null;
  documentMode: DocumentBrandMode;
};

export type StorefrontAppBrand = {
  companyId: string;
  holdingSlug: string;
  companySlug: string;
  companyName: string;
  shortName: string;
  accentColor: string;
  logoUrl: string | null;
  identityRevision?: number;
};

export type DocumentBrand = {
  mode: DocumentBrandMode;
  companyName: string;
  branchName: string | null;
  holding: WorkspaceBrand;
  branch: WorkspaceBrand | null;
};


