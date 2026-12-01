import type {
  KeyMapAuthoringContext,
  MappingCreateApplyResult,
  MappingCreateDraft,
  MappingCreatePlan,
  QueryConsumer,
  QueryFieldsPatch,
  SchemaEvidence,
} from "@dwhforge/contracts";
import type { TransformationStep } from "../../models/pipeline";

/** Rust-generated wire models (ADR-0056 / zero manual mapping); no TypeScript copies. */
export type {
  KeyMapAuthoringContext,
  MappingCreateApplyResult,
  MappingCreateDraft,
  MappingCreatePlan,
  QueryConsumer,
  QueryFieldsPatch,
  SchemaEvidence,
};

export type StepFingerprint = string;

/** presentation: step JSON for the wizard drift trigger. */
export function fingerprintSteps(steps: TransformationStep[]): StepFingerprint {
  return JSON.stringify(steps);
}
