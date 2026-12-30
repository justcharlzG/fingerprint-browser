import React from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import DockPage from "./components/DockPage";
import "./styles.css";

// The dock strip is a second Tauri window loading the same bundle with ?dock=1.
const isDock = new URLSearchParams(location.search).get("dock") === "1";

createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {isDock ? <DockPage /> : <App />}
  </React.StrictMode>,
);
