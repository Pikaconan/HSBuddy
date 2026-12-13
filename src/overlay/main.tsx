import React from "react";
import ReactDOM from "react-dom/client";
import OverlayApp from "./OverlayApp";
import { installFrontendErrorLogging } from "../lib/tauri";
import "../index.css";

installFrontendErrorLogging("overlay");

ReactDOM.createRoot(document.getElementById("overlay-root") as HTMLElement).render(
  <React.StrictMode>
    <OverlayApp />
  </React.StrictMode>
);
