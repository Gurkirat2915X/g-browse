import { render } from "solid-js/web";
import { SettingsApp } from "./SettingsApp";
import "./styles/theme.css";
import "./styles/settings.css";
import "./styles/whats-new.css";

// Lets the Rust host switch the Settings page to the incognito purple theme
// when it is opened in an Incognito window.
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
