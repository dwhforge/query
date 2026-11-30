/** Desktop/browser host surface injected at application bootstrap. RPC returns decoded payloads. */
import type { WireInvoke } from "@dwhforge/application";

export type DwhHostPlatform = {
  /** Transport-level wire invoke (decoded payloads). Typed commands are applied by the Application client. */
  invoke: WireInvoke;
  open: (opts?: {
    multiple?: boolean;
    directory?: boolean;
    filters?: { name: string; extensions: string[] }[];
  }) => Promise<string | string[] | null>;
  save: (opts?: {
    defaultPath?: string;
    filters?: { name: string; extensions: string[] }[];
  }) => Promise<string | null>;
  revealItemInDir: (path: string) => Promise<void>;
  windowAction?: (
    action:
      | "zoom-in"
      | "zoom-out"
      | "zoom-reset"
      | "toggle-fullscreen"
      | "close",
  ) => Promise<{ zoomFactor: number; fullScreen: boolean } | null>;
};

let hostPlatform: DwhHostPlatform | null = null;

/** Wire the host implementation before rendering the shared React app. */
export function setHostPlatform(platform: DwhHostPlatform): void {
  hostPlatform = platform;
}

export function getHostPlatform(): DwhHostPlatform {
  if (!hostPlatform?.invoke) {
    throw new Error(
      "DWH host platform missing — call setHostPlatform() from the desktop (or other) host before use",
    );
  }
  return hostPlatform;
}
