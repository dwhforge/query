import React from "react";
import ReactDOM from "react-dom/client";
import App, { setHostPlatform } from "@dwhforge/ui";
import { unpackInvokeReply } from "@dwhforge/application";
import "./index.css";

const platform = window.dwh;
if (!platform?.invoke) {
  throw new Error(
    "DWH bridge missing — run under Electron (npm run electron:dev)",
  );
}
setHostPlatform({ ...platform, async invoke<T>(command: string, args?: object) {
  return unpackInvokeReply(await platform.invoke<T>(command, args));
} });

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
