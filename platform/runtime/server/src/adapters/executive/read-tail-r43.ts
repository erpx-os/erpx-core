/** Frozen Projects read-projection fragments owned by the native contract
 * (`read-tail-sources.json`, bound in Rust by `adapters/read_tail.rs`). Only
 * closed aliases and binds vary; nothing is executed here. */
import contract from "../read-tail-sources.json" with { type: "json" };

type Sources = Readonly<{
  projectDependencyRowsHead: string;
  projectOwnerOrMember: string;
  projectOwnerOrMemberColumn: string;
}>;

const sources = contract as Sources;

const fill = (template: string, values: Readonly<Record<string, string>>) =>
  template.replace(/\{(\w+)\}/g, (match: string, key: string) => values[key] ?? match);

export const projectDependencyRowsHead = sources.projectDependencyRowsHead;

export const projectOwnerOrMemberSql = (alias: string) =>
  fill(sources.projectOwnerOrMember, { alias });

export const projectOwnerOrMemberColumnSql = (project: string, user: string, member: string, id = 'id') =>
  fill(sources.projectOwnerOrMemberColumn, { project, user, member, id });
