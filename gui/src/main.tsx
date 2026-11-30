import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { ErrorGuard } from "./ui/ErrorGuard";
import "./styles.css";

// The browser's own right-click menu (Back, Refresh, Print...) never shows over the app's: OSAB opens its menus
// itself (on the button's release, so the browser's event that follows lands on OSAB's menu). Text fields keep it
// (copy, paste).
document.addEventListener("contextmenu", (e) => {
  if ((e.target as HTMLElement | null)?.closest?.("input, textarea, [contenteditable='true']")) return;
  e.preventDefault();
});

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorGuard>
      <App />
    </ErrorGuard>
  </StrictMode>,
);
