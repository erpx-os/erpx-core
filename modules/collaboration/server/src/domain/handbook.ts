export type Article = {
  id: string;
  company_id: string;
  version: number;
  draft_revision: number;
  published_revision: number | null;
  archived: number;
  created_by: string;
  updated_at: number;
};
export type HandbookRevision = {
  revision: number;
  title: string;
  category: string;
  body: string;
  created_by: string;
  created_at: number;
  published_by: string | null;
  published_at: number | null;
};
export type HandbookListRow={id:string;page_key:string;version:number;archived:number;revision:number;title:string;category:string;excerpt:string;published_at:number|null};
