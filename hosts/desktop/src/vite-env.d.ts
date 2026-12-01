/// <reference types="vite/client" />
import type { DwhHostPlatform } from "@dwhforge/ui";
import type { InvokeReply } from "@dwhforge/application";

declare global {
  interface Window {
    dwh?: Omit<DwhHostPlatform, "invoke"> & {
      invoke<T>(cmd: string, args?: object): Promise<InvokeReply<T>>;
    };
  }
}
