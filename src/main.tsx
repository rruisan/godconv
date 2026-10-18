import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { logUi } from "./log";
import "./styles.css";

window.addEventListener("error", (event) => {
  logUi("error", event.message || "Error en la interfaz", event.filename);
});
window.addEventListener("unhandledrejection", (event) => {
  logUi("error", "Promesa rechazada", String(event.reason));
});

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
