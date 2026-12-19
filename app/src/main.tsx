import "@fontsource-variable/inter";
import "@fontsource/overpass-mono/400.css";
import "@xyflow/react/dist/style.css";
import "./styles.css";

import { CSPProvider } from "@base-ui/react/csp-provider";
import { Tooltip } from "@base-ui/react/tooltip";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { paint, remembered } from "./theme";
import { NoticeWidget } from "./ui/kit/Notice";
import { Toaster } from "./ui/kit/toasts";

// Before the first render, so the window never flashes the wrong colours. An
// inline script would do it too, but the content security policy forbids them.
paint(remembered());

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {/* The window's security rule refuses a <style> added while it runs, so the library adds
        none: what it would add is in styles.css. */}
    <CSPProvider disableStyleElements>
      <Tooltip.Provider delay={400}>
        <App />
        <Toaster />
        <NoticeWidget />
      </Tooltip.Provider>
    </CSPProvider>
  </StrictMode>,
);
