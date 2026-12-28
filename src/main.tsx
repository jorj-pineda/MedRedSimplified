import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { languages } from "./backend";
import "./styles.css";

const root = document.getElementById("root");
if (!root) {
  throw new Error("index.html has no #root element");
}

const offered = await languages();
createRoot(root).render(
  <StrictMode>
    <App languages={offered} />
  </StrictMode>,
);
