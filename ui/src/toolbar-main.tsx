import { render } from "solid-js/web";
import { ToolbarApp } from "./ToolbarApp";
import "./styles/theme.css";
import "./styles/toolbar.css";

const root = document.getElementById("root");
if (root) {
  render(() => <ToolbarApp />, root);
}
