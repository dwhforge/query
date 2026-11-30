/**
 * Test double for the Host `query_edit` command (ADR-0056).
 *
 * Deliberately implements NO domain semantics: it records exactly what Application sent and
 * answers with a response scripted by the test (typed from generated contracts). Domain
 * behaviour is covered by Rust (`dwh-pipeline::query_edit` tests, `dwh-host` dispatch tests).
 */
import type { QueryEditArgs, QueryEditResponse } from "@dwhforge/contracts";
import type { HostClient } from "../ports/hostClient";

export type RecordedCall = { command: string; args: unknown };

export class FakeQueryEditHost implements HostClient {
  readonly calls: RecordedCall[] = [];
  constructor(
    private readonly respond: (args: QueryEditArgs) => QueryEditResponse | Promise<QueryEditResponse> = () => {
      throw new Error("FakeQueryEditHost: no scripted response");
    },
  ) {}

  invoke = (async (command: string, args?: unknown) => {
    this.calls.push({ command, args });
    if (command !== "query_edit") throw new Error(`FakeQueryEditHost: unexpected command ${command}`);
    return this.respond(args as QueryEditArgs);
  }) as unknown as HostClient["invoke"];

  /** Requests to `query_edit`, typed. */
  get edits(): QueryEditArgs[] {
    return this.calls.filter(c => c.command === "query_edit").map(c => c.args as QueryEditArgs);
  }
}
