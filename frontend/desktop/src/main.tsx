import React from "react";
import ReactDOM from "react-dom/client";
import App, { setHostPlatform } from "@dwhforge/app";
import "@dwhforge/app/index.css";

const platform = window.dwh;
if (!platform?.invoke) {
  throw new Error(
    "DWH bridge missing — run under Electron (npm run electron:dev)",
  );
}
setHostPlatform(platform);

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
