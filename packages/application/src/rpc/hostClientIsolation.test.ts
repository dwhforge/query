/**
 * Two Application instances with distinct HostClient adapters and project contexts
 * must not share mutable application state (ADR-0055).
 */
import { createApplication } from "../createApplication";
import { emptyProject, type Project } from "../models/pipeline";
import type { HostClient } from "../ports/hostClient";
import { evaluateSet } from "../matching/setEvaluation";
import { projectFingerprint } from "../projects/lifecycle";

function assert(value: unknown, message: string): asserts value {
  if (!value) throw new Error(message);
}

class FakeHost implements HostClient {
  readonly label: string;
  readonly calls: string[] = [];
  projects = new Map<string, Project>();
  failNext: string | null = null;

  constructor(label: string) {
    this.label = label;
  }

  async invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    this.calls.push(`${command}`);
    if (this.failNext) {
      const msg = this.failNext;
      this.failNext = null;
      throw new Error(`${this.label}:${msg}`);
    }
    if (command === "load_project") {
      const path = String(args?.path ?? "");
      const project = this.projects.get(path);
      if (!project) throw new Error(`${this.label}: missing ${path}`);
      return { project, rootPath: path } as T;
    }
    if (command === "save_project" || command === "save_project_tool") {
      const path = String(args?.path ?? "");
      const project = args?.project as Project;
      this.projects.set(path, project);
      return { project, rootPath: path } as T;
    }
    if (command === "describe_workspace" || command === "preview_workspace") {
      return { columns: [{ name: "id", type: "VARCHAR" }], rows: [], sql: "" } as T;
    }
    if (command === "query_edit") {
      // Scripted Host refusal; edit semantics are Rust-owned (no TS reducer here).
      const project = args?.project as Project;
      return { kind: "edit", ok: false, project,
        error: { code: "query_not_found", message: `${this.label}: query not found` } } as T;
    }
    if (command === "join_diagnostics") {
      return { left_count: 1, right_count: 1 } as T;
    }
    throw new Error(`${this.label}: unsupported ${command}`);
  }
}

const hostA = new FakeHost("A");
const hostB = new FakeHost("B");
const appA = createApplication({ host: hostA });
const appB = createApplication({ host: hostB });

const pathA = "/tmp/a.dwhproj.json";
const pathB = "/tmp/b.dwhproj.json";
const projectA = { ...emptyProject("Alpha"), id: "a", project_uid: "uid-a" };
const projectB = { ...emptyProject("Beta"), id: "b", project_uid: "uid-b" };
hostA.projects.set(pathA, projectA);
hostB.projects.set(pathB, projectB);

{
  const loadedA = await appA.host.loadProject(pathA);
  const loadedB = await appB.host.loadProject(pathB);
  assert(loadedA.project.project_uid === "uid-a", "A loads A");
  assert(loadedB.project.project_uid === "uid-b", "B loads B");
  assert(loadedA.rootPath === pathA, "A context path");
  assert(loadedB.rootPath === pathB, "B context path");
  assert(!hostA.calls.includes("load_project") || hostA.projects.has(pathA), "A map intact");
  assert(hostA.calls.filter((c) => c === "load_project").length >= 1, "A invoked");
  assert(hostB.calls.filter((c) => c === "load_project").length >= 1, "B invoked");
  assert(!hostA.projects.has(pathB), "A does not hold B's project");
  assert(!hostB.projects.has(pathA), "B does not hold A's project");
}

{
  const edited = await appA.queries.edit(projectA).deriveQuery({ queryId: "missing" });
  assert(!edited.ok, "A edit refusal");
  const editedB = await appB.queries.edit(projectB).appendStep({
    queryId: "nope",
    step: { type: "Limit", payload: { n: 1 } },
  });
  assert(!editedB.ok, "B edit refusal");
  assert(edited.error.message.startsWith("A:") && editedB.error.message.startsWith("B:"), "errors isolated per Host");
}

{
  hostA.failNext = "boom";
  let caught = false;
  try {
    await appA.host.describeWorkspace(projectA.workspace);
  } catch (error) {
    caught = String(error).includes("A:boom");
  }
  assert(caught, "A error does not leak into B");
  const okB = await appB.host.describeWorkspace(projectB.workspace);
  assert(Array.isArray(okB.columns), "B continues after A error");
}

{
  const fpA = projectFingerprint(projectA);
  const fpB = projectFingerprint(projectB);
  assert(fpA !== fpB, "fingerprints differ");
}

{
  // Matching evaluation is pure — concurrent calls share no HostClient state.
  const evalA = evaluateSet({
    runId: "a", producer: "basic", planRevision: 1, contextFingerprint: "ca",
    sourceScope: "all", sourceComplete: true, targetComplete: true,
    sourceTotal: 1, rightTotal: 1, rightKeys: ['["x"]'],
    rows: [{
      id: "1", left: ["L"], sourceRows: 1, right: ["x"], candidateId: "x",
      score: 1, alternatives: 0, outcome: "proposed", searchIncomplete: false,
    }],
  });
  const evalB = evaluateSet({
    runId: "b", producer: "advanced", planRevision: 2, contextFingerprint: "cb",
    sourceScope: "unmatched", sourceComplete: true, targetComplete: true,
    sourceTotal: 1, rightTotal: 1, rightKeys: ['["y"]'],
    rows: [{
      id: "1", left: ["L"], sourceRows: 1, right: null, candidateId: null,
      score: null, alternatives: 0, outcome: "no_proposal", searchIncomplete: false,
    }],
  });
  assert(evalA.producer === "basic" && evalB.producer === "advanced", "evaluations isolated");
  assert(evalA.stats.proposed === 1 && evalB.stats.noProposal === 1, "stats isolated");
}

{
  await appA.host.saveProjectTool(pathA, { ...projectA, name: "Alpha2" });
  assert(hostA.projects.get(pathA)?.name === "Alpha2", "A save");
  assert(hostB.projects.get(pathB)?.name === "Beta", "B unchanged by A save");
}

console.log("ok hostClientIsolation.test.ts");
