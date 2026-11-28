/** JOIN navigation target — shared by Matching Basic/Advanced (not React). */
export type JoinNavigationTarget = {
  projectUid: string | undefined;
  hostQueryId: string;
  joinStepIndex: number;
  /** Structural input revision, not a new persisted step identifier. */
  inputRevision: string;
};
