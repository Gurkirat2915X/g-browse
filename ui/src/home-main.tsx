import "./theme";
import { render } from "solid-js/web";
import { HomeApp } from "./HomeApp";
import "./styles/theme.css";
import "./styles/home.css";

const root = document.getElementById("root");
if (root) {
  render(() => <HomeApp />, root);
}
