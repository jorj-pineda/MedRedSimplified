import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { languages } from "./backend";
import type { Language } from "./strings";
import "./styles.css";

const root = document.getElementById("root");
if (!root) {
  throw new Error("index.html has no #root element");
}

// Without an answer, English is the language that every build has.
const offered = await languages().catch((): Language[] => ["en"]);
createRoot(root).render(
  <StrictMode>
    <App languages={offered} />
  </StrictMode>,
);
