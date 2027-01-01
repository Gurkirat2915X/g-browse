import "./theme";
import { render } from "solid-js/web";
import { SettingsApp } from "./SettingsApp";
import "./styles/theme.css";
import "./styles/settings.css";
import "./styles/whats-new.css";

// Lets the Rust host mark the Settings page as Incognito (badges/labels only;
// colors still follow the selected global theme and skin).
window.__gbrowseSetIncognito = (on) => {
  if (on) {
    document.documentElement.dataset.incognito = "true";
  } else {
    delete document.documentElement.dataset.incognito;
  }
};
if (window.__gbrowseInitialIncognito) {
  window.__gbrowseSetIncognito(true);
}

const root = document.getElementById("root");
if (root) {
  render(() => <SettingsApp />, root);
}
