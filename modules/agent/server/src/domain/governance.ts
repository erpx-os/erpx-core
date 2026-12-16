export type AssistantGovernance = {
  sessionId: string;
  assignmentId: string | null;
  assignmentVersion: number | null;
  agentVersionId: string | null;
  agentVersionRevision: number | null;
  catalogVersion: number | null;
  poolId: string | null;
  poolVersion: number | null;
  prompt: string | null;
  allowedSources: string[];
};
