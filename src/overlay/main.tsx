import React from "react";
import ReactDOM from "react-dom/client";
import { ErrorBoundary } from "../shared/ErrorBoundary";
import OverlayApp from "./OverlayApp";
import "./overlay.css";

// Disable default WebView2 browser context menu on the desktop lyrics overlay.
window.addEventListener("contextmenu", (e) => {
  e.preventDefault();
});

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <ErrorBoundary compact>
      <OverlayApp />
    </ErrorBoundary>
  </React.StrictMode>,
);
