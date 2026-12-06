import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { I18nProvider, loadLanguage } from "./i18n";
import { logUi } from "./log";
import "./styles.css";

window.addEventListener("error", (event) => {
  logUi("error", event.message || "Error en la interfaz", event.filename);
});
window.addEventListener("unhandledrejection", (event) => {
  logUi("error", "Promesa rechazada", String(event.reason));
});

// El idioma se pide antes de pintar nada para no mostrar un instante el otro.
void loadLanguage().then((language) => {
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <I18nProvider initial={language}>
        <App />
      </I18nProvider>
    </React.StrictMode>,
  );
});
