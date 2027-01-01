import { render } from "solid-js/web";
import { SettingsApp } from "./SettingsApp";
import "./styles/theme.css";
import "./styles/settings.css";
import "./styles/whats-new.css";

const root = document.getElementById("root");
if (root) {
  render(() => <SettingsApp />, root);
}
