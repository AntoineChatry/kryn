import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { bootTheme } from "./lib/theme";
import "./styles/globals.css";

bootTheme();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
