/* eslint-disable */
/**
 * Generated from Rust via `scripts/export-ts-types.sh` (ADR-0029 / ADR-0056).
 * Do not edit by hand — regenerate instead.
 */
export {
  PROJECT_FORMAT_VERSION,
  DEFAULT_FROM_COLUMN,
  DEFAULT_FILE_PATH_KIND,
  DEFAULT_EXECUTION_ENGINE,
  DEFAULT_QUERY_EXECUTION,
  DEFAULT_MATERIALIZATION,
  DEFAULT_DBT_TARGET,
  DEFAULT_DERIVE_MODE,
  DEFAULT_KEY_MAP_STORAGE,
  DEFAULT_DESTINATION,
  DEFAULT_S3_PARAMS,
  DEFAULT_KEY_MAP_SKELETON,
  MATCHING_CAPS,
} from "./constants";
export type { AppSettings } from "./AppSettings";
export type { ApplyCommitResult } from "./ApplyCommitResult";
export type { ApplyKeyMapOutputBinding } from "./ApplyKeyMapOutputBinding";
export type { ApplyPlan } from "./ApplyPlan";
export type { ApplySide } from "./ApplySide";
export type { ApplyUserChoice } from "./ApplyUserChoice";
export type { BindingStatus } from "./BindingStatus";
export type { BlameKeyArgs } from "./BlameKeyArgs";
export type { BlameUnmatchedKeyResult } from "./BlameUnmatchedKeyResult";
export type { CanvasLayout } from "./CanvasLayout";
export type { CanvasPosition } from "./CanvasPosition";
export type { CheckAggregateCell } from "./CheckAggregateCell";
export type { CheckComparability } from "./CheckComparability";
export type { CheckDeltaAttribution } from "./CheckDeltaAttribution";
export type { CheckInputRevision } from "./CheckInputRevision";
export type { CheckRun } from "./CheckRun";
export type { CheckRunDraft } from "./CheckRunDraft";
export type { ColumnMetadata } from "./ColumnMetadata";
export type { ConfirmRemapCommit } from "./ConfirmRemapCommit";
export type { ConfirmRemapCommitResult } from "./ConfirmRemapCommitResult";
export type { ConfirmRemapPlan } from "./ConfirmRemapPlan";
export type { ConfirmedBinding } from "./ConfirmedBinding";
export type { ConnStrArgs } from "./ConnStrArgs";
export type { ConnectionBinding } from "./ConnectionBinding";
export type { ConnectionDef } from "./ConnectionDef";
export type { ConnectionKind } from "./ConnectionKind";
export type { CopiedObject } from "./CopiedObject";
export type { CopyReferencedArgs } from "./CopyReferencedArgs";
export type { DatasetApprovedMappingPage } from "./DatasetApprovedMappingPage";
export type { DatasetApprovedMappingRow } from "./DatasetApprovedMappingRow";
export type { DatasetMatchRow } from "./DatasetMatchRow";
export type { DatasetMatchingComparison } from "./DatasetMatchingComparison";
export type { DatasetMatchingEstimate } from "./DatasetMatchingEstimate";
export type { DatasetMatchingPage } from "./DatasetMatchingPage";
export type { DatasetMatchingProgress } from "./DatasetMatchingProgress";
export type { DatasetMatchingRequest } from "./DatasetMatchingRequest";
export type { DatasetMatchingRun } from "./DatasetMatchingRun";
export type { DatasetReviewRequest } from "./DatasetReviewRequest";
export type { DatasetReviewStats } from "./DatasetReviewStats";
export type { DbtCommandOutcome } from "./DbtCommandOutcome";
export type { DbtInstallResult } from "./DbtInstallResult";
export type { DbtInstallScript } from "./DbtInstallScript";
export type { DbtSetupStatus } from "./DbtSetupStatus";
export type { DbtTarget } from "./DbtTarget";
export type { DemoArgs } from "./DemoArgs";
export type { DeriveMode } from "./DeriveMode";
export type { DeriveOp } from "./DeriveOp";
export type { DeriveOpId } from "./DeriveOpId";
export type { DescribeArgs } from "./DescribeArgs";
export type { Destination } from "./Destination";
export type { DestinationKind } from "./DestinationKind";
export type { DuckdbParams } from "./DuckdbParams";
export type { EmptyArgs } from "./EmptyArgs";
export type { ExecutionEngine } from "./ExecutionEngine";
export type { ExplainArgs } from "./ExplainArgs";
export type { ExplainJoinKeyResult } from "./ExplainJoinKeyResult";
export type { ExplainJoinRowsResult } from "./ExplainJoinRowsResult";
export type { ExplainKeyArgs } from "./ExplainKeyArgs";
export type { ExportArgs } from "./ExportArgs";
export type { ExportResult } from "./ExportResult";
export type { FilePathKind } from "./FilePathKind";
export type { FkSuggestion } from "./FkSuggestion";
export type { FrozenRemapChange } from "./FrozenRemapChange";
export type { FrozenRemapPreview } from "./FrozenRemapPreview";
export type { FuzzyAliasExample } from "./FuzzyAliasExample";
export type { FuzzyChatContext } from "./FuzzyChatContext";
export type { FuzzyFieldSample } from "./FuzzyFieldSample";
export type { FuzzyKeySample } from "./FuzzyKeySample";
export type { FuzzyPair } from "./FuzzyPair";
export type { GlobalConnectionsArgs } from "./GlobalConnectionsArgs";
export type { GraphBasisEvidence } from "./GraphBasisEvidence";
export type { GraphBasisResult } from "./GraphBasisResult";
export type { GraphEdge } from "./GraphEdge";
export type { GraphEdgeKind } from "./GraphEdgeKind";
export type { GraphNode } from "./GraphNode";
export type { GraphProjectArgs } from "./GraphProjectArgs";
export type { GraphProjection } from "./GraphProjection";
export type { HelpLabCard } from "./HelpLabCard";
export type { HostApiInfo } from "./HostApiInfo";
export type { HostError } from "./HostError";
export type { ImportColumn } from "./ImportColumn";
export type { ImportTimeMode } from "./ImportTimeMode";
export type { ImportedRelation } from "./ImportedRelation";
export type { JoinBindingProbe } from "./JoinBindingProbe";
export type { JoinDiagArgs } from "./JoinDiagArgs";
export type { JoinDiagSample } from "./JoinDiagSample";
export type { JoinDiagnostics } from "./JoinDiagnostics";
export type { JoinEquality } from "./JoinEquality";
export type { JoinKeyFuzzySuggest } from "./JoinKeyFuzzySuggest";
export type { JoinKeyFuzzySuggestResult } from "./JoinKeyFuzzySuggestResult";
export type { JoinKeyNearMiss } from "./JoinKeyNearMiss";
export type { JoinKeyPair } from "./JoinKeyPair";
export type { JoinKeySide } from "./JoinKeySide";
export type { JoinKeyTuple } from "./JoinKeyTuple";
export type { JoinMapBinding } from "./JoinMapBinding";
export type { JoinPrepareProgress } from "./JoinPrepareProgress";
export type { JoinPrepareResult } from "./JoinPrepareResult";
export type { JoinPrepareStatus } from "./JoinPrepareStatus";
export type { JoinRewrite } from "./JoinRewrite";
export type { JoinRowExplanation } from "./JoinRowExplanation";
export type { JoinTupleCandidate } from "./JoinTupleCandidate";
export type { JoinTupleReport } from "./JoinTupleReport";
export type { JoinTupleRequest } from "./JoinTupleRequest";
export type { JoinTupleSource } from "./JoinTupleSource";
export type { JoinTupleValue } from "./JoinTupleValue";
export type { JoinTupleVerification } from "./JoinTupleVerification";
export type { JoinTupleVerifyDecision } from "./JoinTupleVerifyDecision";
export type { JoinType } from "./JoinType";
export type { KeyMapAuthoringContext } from "./KeyMapAuthoringContext";
export type { KeyMapDef } from "./KeyMapDef";
export type { KeyMapDirtyBaseline } from "./KeyMapDirtyBaseline";
export type { KeyMapDirtyDelta } from "./KeyMapDirtyDelta";
export type { KeyMapEntry } from "./KeyMapEntry";
export type { KeyMapFuzzyArgs } from "./KeyMapFuzzyArgs";
export type { KeyMapFuzzySuggest } from "./KeyMapFuzzySuggest";
export type { KeyMapJoinCtx } from "./KeyMapJoinCtx";
export type { KeyMapMatchSource } from "./KeyMapMatchSource";
export type { KeyMapReadResult } from "./KeyMapReadResult";
export type { KeyMapRowId } from "./KeyMapRowId";
export type { KeyMapSeedPushResult } from "./KeyMapSeedPushResult";
export type { KeyMapSeedRemoveResult } from "./KeyMapSeedRemoveResult";
export type { KeyMapStorage } from "./KeyMapStorage";
export type { KeyMapSyncResult } from "./KeyMapSyncResult";
export type { KeyMapTimeMode } from "./KeyMapTimeMode";
export type { KeyMapWhArgs } from "./KeyMapWhArgs";
export type { KeyMapWriteResult } from "./KeyMapWriteResult";
export type { KeyMatchOptions } from "./KeyMatchOptions";
export type { LlmChatArgs } from "./LlmChatArgs";
export type { LlmChatResult } from "./LlmChatResult";
export type { LlmIntakeRequest } from "./LlmIntakeRequest";
export type { LlmPublicConfig } from "./LlmPublicConfig";
export type { LlmSettings } from "./LlmSettings";
export type { LoadProjectArgs } from "./LoadProjectArgs";
export type { MakeReferenceArgs } from "./MakeReferenceArgs";
export type { MappingAllowDecision } from "./MappingAllowDecision";
export type { MappingApplyArgs } from "./MappingApplyArgs";
export type { MappingApplyOp } from "./MappingApplyOp";
export type { MappingApplyResponse } from "./MappingApplyResponse";
export type { MappingCheck } from "./MappingCheck";
export type { MappingCheckGateArgs } from "./MappingCheckGateArgs";
export type { MappingCheckGateResponse } from "./MappingCheckGateResponse";
export type { MappingCheckOp } from "./MappingCheckOp";
export type { MappingCheckProjection } from "./MappingCheckProjection";
export type { MappingCreateApplyResult } from "./MappingCreateApplyResult";
export type { MappingCreateArgs } from "./MappingCreateArgs";
export type { MappingCreateDraft } from "./MappingCreateDraft";
export type { MappingCreateOp } from "./MappingCreateOp";
export type { MappingCreatePlan } from "./MappingCreatePlan";
export type { MappingCreateResponse } from "./MappingCreateResponse";
export type { MappingDecision } from "./MappingDecision";
export type { MappingKeyDiagnosis } from "./MappingKeyDiagnosis";
export type { MappingTuplePlanArgs } from "./MappingTuplePlanArgs";
export type { MappingTuplePlanOp } from "./MappingTuplePlanOp";
export type { MappingTuplePlanResponse } from "./MappingTuplePlanResponse";
export type { MatchingAcquireJoinArgs } from "./MatchingAcquireJoinArgs";
export type { MatchingAmbiguityPolicy } from "./MatchingAmbiguityPolicy";
export type { MatchingAuthorizeBasicSaveArgs } from "./MatchingAuthorizeBasicSaveArgs";
export type { MatchingAuthorizeDecision } from "./MatchingAuthorizeDecision";
export type { MatchingAuthorizeJoinSaveArgs } from "./MatchingAuthorizeJoinSaveArgs";
export type { MatchingAuthorizeJoinSaveResult } from "./MatchingAuthorizeJoinSaveResult";
export type { MatchingAutoEligibleArgs } from "./MatchingAutoEligibleArgs";
export type { MatchingAutoEligibleResult } from "./MatchingAutoEligibleResult";
export type { MatchingBasicAutoEligibleArgs } from "./MatchingBasicAutoEligibleArgs";
export type { MatchingCandidate } from "./MatchingCandidate";
export type { MatchingCandidateObservation } from "./MatchingCandidateObservation";
export type { MatchingCandidateScore } from "./MatchingCandidateScore";
export type { MatchingCapsDto } from "./MatchingCapsDto";
export type { MatchingCheckpoint } from "./MatchingCheckpoint";
export type { MatchingCheckpointPlan } from "./MatchingCheckpointPlan";
export type { MatchingConfirmMode } from "./MatchingConfirmMode";
export type { MatchingDatasetArgs } from "./MatchingDatasetArgs";
export type { MatchingDatasetPageArgs } from "./MatchingDatasetPageArgs";
export type { MatchingDatasetReleased } from "./MatchingDatasetReleased";
export type { MatchingDecision } from "./MatchingDecision";
export type { MatchingDecisionKind } from "./MatchingDecisionKind";
export type { MatchingDraftAcceptArgs } from "./MatchingDraftAcceptArgs";
export type { MatchingDraftAcceptResult } from "./MatchingDraftAcceptResult";
export type { MatchingFieldRole } from "./MatchingFieldRole";
export type { MatchingFinalDiffKind } from "./MatchingFinalDiffKind";
export type { MatchingFinalDiffRow } from "./MatchingFinalDiffRow";
export type { MatchingFinalDiffSummary } from "./MatchingFinalDiffSummary";
export type { MatchingJoinAcquisition } from "./MatchingJoinAcquisition";
export type { MatchingJoinLookup } from "./MatchingJoinLookup";
export type { MatchingJoinLookupCandidate } from "./MatchingJoinLookupCandidate";
export type { MatchingJoinLookupResult } from "./MatchingJoinLookupResult";
export type { MatchingJoinMaterialized } from "./MatchingJoinMaterialized";
export type { MatchingJoinScope } from "./MatchingJoinScope";
export type { MatchingJoinSnapshot } from "./MatchingJoinSnapshot";
export type { MatchingJoinTarget } from "./MatchingJoinTarget";
export type { MatchingJoinTupleMaterialized } from "./MatchingJoinTupleMaterialized";
export type { MatchingJoinTuplesVerified } from "./MatchingJoinTuplesVerified";
export type { MatchingJoinVerification } from "./MatchingJoinVerification";
export type { MatchingJoinVerified } from "./MatchingJoinVerified";
export type { MatchingJoinVerifyDecision } from "./MatchingJoinVerifyDecision";
export type { MatchingLlmIntakeArgs } from "./MatchingLlmIntakeArgs";
export type { MatchingLookupPage } from "./MatchingLookupPage";
export type { MatchingMapRowSnapshot } from "./MatchingMapRowSnapshot";
export type { MatchingMergeItem } from "./MatchingMergeItem";
export type { MatchingMergeOutcome } from "./MatchingMergeOutcome";
export type { MatchingPausedRestore } from "./MatchingPausedRestore";
export type { MatchingPersistPlanReceipt } from "./MatchingPersistPlanReceipt";
export type { MatchingPlan } from "./MatchingPlan";
export type { MatchingPlanCommitArgs } from "./MatchingPlanCommitArgs";
export type { MatchingPlanCommitResult } from "./MatchingPlanCommitResult";
export type { MatchingPlanComparison } from "./MatchingPlanComparison";
export type { MatchingProgressArgs } from "./MatchingProgressArgs";
export type { MatchingProgressListArgs } from "./MatchingProgressListArgs";
export type { MatchingProgressSummary } from "./MatchingProgressSummary";
export type { MatchingProposal } from "./MatchingProposal";
export type { MatchingProposalState } from "./MatchingProposalState";
export type { MatchingProvenance } from "./MatchingProvenance";
export type { MatchingPublicationHistoryRow } from "./MatchingPublicationHistoryRow";
export type { MatchingPublicationReceipt } from "./MatchingPublicationReceipt";
export type { MatchingPublishSourceArgs } from "./MatchingPublishSourceArgs";
export type { MatchingRegisterBinding } from "./MatchingRegisterBinding";
export type { MatchingRegisterRunCandidatesArgs } from "./MatchingRegisterRunCandidatesArgs";
export type { MatchingRegisterRunCandidatesResult } from "./MatchingRegisterRunCandidatesResult";
export type { MatchingRetrieveRequest } from "./MatchingRetrieveRequest";
export type { MatchingRetrieveResult } from "./MatchingRetrieveResult";
export type { MatchingRunCacheEvictArgs } from "./MatchingRunCacheEvictArgs";
export type { MatchingRunCacheEvictResult } from "./MatchingRunCacheEvictResult";
export type { MatchingRunMetrics } from "./MatchingRunMetrics";
export type { MatchingRunMode } from "./MatchingRunMode";
export type { MatchingScopeKind } from "./MatchingScopeKind";
export type { MatchingScoreEdge } from "./MatchingScoreEdge";
export type { MatchingSourceRow } from "./MatchingSourceRow";
export type { MatchingTargetRow } from "./MatchingTargetRow";
export type { Materialization } from "./Materialization";
export type { MaterializedDecision } from "./MaterializedDecision";
export type { NearMissHypothesis } from "./NearMissHypothesis";
export type { NearMissSide } from "./NearMissSide";
export type { NewCheckInput } from "./NewCheckInput";
export type { NewCheckResult } from "./NewCheckResult";
export type { NormalizeOp } from "./NormalizeOp";
export type { ObjectKind } from "./ObjectKind";
export type { ObjectTarget } from "./ObjectTarget";
export type { OpenTabDraft } from "./OpenTabDraft";
export type { PathArg } from "./PathArg";
export type { PgImportCommitArgs } from "./PgImportCommitArgs";
export type { PgImportDiagnoseArgs } from "./PgImportDiagnoseArgs";
export type { PgImportFingerprintArgs } from "./PgImportFingerprintArgs";
export type { PgImportFingerprintResult } from "./PgImportFingerprintResult";
export type { PgImportOutcome } from "./PgImportOutcome";
export type { PgImportPlan } from "./PgImportPlan";
export type { PgImportRegistry } from "./PgImportRegistry";
export type { PgImportRelName } from "./PgImportRelName";
export type { PgImportScanArgs } from "./PgImportScanArgs";
export type { PgImportScanHit } from "./PgImportScanHit";
export type { PgRelationSnapshot } from "./PgRelationSnapshot";
export type { PlannedRelation } from "./PlannedRelation";
export type { PlannedWorkingQuery } from "./PlannedWorkingQuery";
export type { PostgresColumn } from "./PostgresColumn";
export type { PostgresObject } from "./PostgresObject";
export type { PostgresParams } from "./PostgresParams";
export type { PrepSideArgs } from "./PrepSideArgs";
export type { PrepareRemoveQueryOk } from "./PrepareRemoveQueryOk";
export type { PrepareRemoveQueryResult } from "./PrepareRemoveQueryResult";
export type { PreviewArgs } from "./PreviewArgs";
export type { PreviewDbtArgs } from "./PreviewDbtArgs";
export type { PreviewDbtModel } from "./PreviewDbtModel";
export type { PreviewResult } from "./PreviewResult";
export type { ProbeSide } from "./ProbeSide";
export type { Project } from "./Project";
export type { ProjectContext } from "./ProjectContext";
export type { ProjectMatchingPlan } from "./ProjectMatchingPlan";
export type { ProjectReference } from "./ProjectReference";
export type { PushKeyMapArgs } from "./PushKeyMapArgs";
export type { QueryConsumer } from "./QueryConsumer";
export type { QueryDef } from "./QueryDef";
export type { QueryEdgeKind } from "./QueryEdgeKind";
export type { QueryEditArgs } from "./QueryEditArgs";
export type { QueryEditError } from "./QueryEditError";
export type { QueryEditErrorCode } from "./QueryEditErrorCode";
export type { QueryEditFailure } from "./QueryEditFailure";
export type { QueryEditOp } from "./QueryEditOp";
export type { QueryEditResponse } from "./QueryEditResponse";
export type { QueryEditResult } from "./QueryEditResult";
export type { QueryEditSuccess } from "./QueryEditSuccess";
export type { QueryExecution } from "./QueryExecution";
export type { QueryFieldsPatch } from "./QueryFieldsPatch";
export type { QueryRemovalConsequence } from "./QueryRemovalConsequence";
export type { QuerySelection } from "./QuerySelection";
export type { RecordedCheckRun } from "./RecordedCheckRun";
export type { RecordedWorkingQuery } from "./RecordedWorkingQuery";
export type { ReferenceConsumersArgs } from "./ReferenceConsumersArgs";
export type { ReferenceState } from "./ReferenceState";
export type { ReferenceStatus } from "./ReferenceStatus";
export type { ReferenceStatusesArgs } from "./ReferenceStatusesArgs";
export type { RefreshReferenceArgs } from "./RefreshReferenceArgs";
export type { RelinkReferenceArgs } from "./RelinkReferenceArgs";
export type { RemovalAction } from "./RemovalAction";
export type { RemovalOperation } from "./RemovalOperation";
export type { RemoveKeyMapSeedArgs } from "./RemoveKeyMapSeedArgs";
export type { S3Params } from "./S3Params";
export type { SaveProjectArgs } from "./SaveProjectArgs";
export type { SchemaEvidence } from "./SchemaEvidence";
export type { SemanticApprovedRow } from "./SemanticApprovedRow";
export type { SemanticCandidate } from "./SemanticCandidate";
export type { SemanticCandidatePage } from "./SemanticCandidatePage";
export type { SemanticCandidatesRequest } from "./SemanticCandidatesRequest";
export type { SemanticCheckpointRequest } from "./SemanticCheckpointRequest";
export type { SemanticCheckpointSummary } from "./SemanticCheckpointSummary";
export type { SemanticDecisionRequest } from "./SemanticDecisionRequest";
export type { SemanticHostPrepareArgs } from "./SemanticHostPrepareArgs";
export type { SemanticHostProgressArgs } from "./SemanticHostProgressArgs";
export type { SemanticLeftPage } from "./SemanticLeftPage";
export type { SemanticLeftPageRequest } from "./SemanticLeftPageRequest";
export type { SemanticPrepareRequest } from "./SemanticPrepareRequest";
export type { SemanticRunArgs } from "./SemanticRunArgs";
export type { SemanticRunReceipt } from "./SemanticRunReceipt";
export type { SemanticVerification } from "./SemanticVerification";
export type { SemanticVerifyRequest } from "./SemanticVerifyRequest";
export type { SetAppSettingsArgs } from "./SetAppSettingsArgs";
export type { SetLlmArgs } from "./SetLlmArgs";
export type { SourceDef } from "./SourceDef";
export type { SourceKind } from "./SourceKind";
export type { SqlDialectTag } from "./SqlDialectTag";
export type { SyncKeyMapsArgs } from "./SyncKeyMapsArgs";
export type { SyncKeyMapsOut } from "./SyncKeyMapsOut";
export type { TransformationStep } from "./TransformationStep";
export type { TrimCaseMode } from "./TrimCaseMode";
export type { TupleMappingPlan } from "./TupleMappingPlan";
export type { TupleMappingResolution } from "./TupleMappingResolution";
export type { TupleMappingSelection } from "./TupleMappingSelection";
export type { WarehouseDialect } from "./WarehouseDialect";
export type { Workspace } from "./Workspace";

export type {
  HostCommandMap,
  HostCommandName,
  HostCommandRequest,
  HostCommandResponse,
  JsonValue,
  UntypedArgs,
} from "./commands";
export {
  HOST_API_FINGERPRINT,
  HOST_RPC_PROTOCOL_VERSION,
  UNTYPED_HOST_COMMAND_TYPES,
} from "./commands";

/** @deprecated Use `Project`. */
export type { Project as WireProject } from "./Project";
/** @deprecated Use `KeyMapDef`. */
export type { KeyMapDef as WireKeyMapDef } from "./KeyMapDef";
/** @deprecated Use `KeyMapEntry`. */
export type { KeyMapEntry as WireKeyMapEntry } from "./KeyMapEntry";
/** @deprecated Use `KeyMapDirtyDelta`. */
export type { KeyMapDirtyDelta as WireKeyMapDirtyDelta } from "./KeyMapDirtyDelta";
/** @deprecated Use `PgImportRegistry`. */
export type { PgImportRegistry as WirePgImportRegistry } from "./PgImportRegistry";
/** @deprecated Use `KeyMapWriteResult`. */
export type { KeyMapWriteResult as KeyMapWriteResultDto } from "./KeyMapWriteResult";
/** @deprecated Use `KeyMapReadResult`. */
export type { KeyMapReadResult as KeyMapReadResultDto } from "./KeyMapReadResult";
/** @deprecated Use `MatchingMergeItem`. */
export type { MatchingMergeItem as MatchingMergeItemDto } from "./MatchingMergeItem";
