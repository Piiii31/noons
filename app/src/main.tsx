import "@fontsource-variable/inter";
import "@fontsource/overpass-mono/400.css";
import "@xyflow/react/dist/style.css";
import "./styles.css";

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
    <Tooltip.Provider delay={400}>
      <App />
      <Toaster />
      <NoticeWidget />
    </Tooltip.Provider>
  </StrictMode>,
);
