// Only the dev server runs this. The build leaves it out and ships plain HTML
// (see prerender.js).
import { StrictMode } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import App from "./App.jsx";
import { playClips } from "./clips.js";
import "./styles.css";

flushSync(() =>
  createRoot(document.getElementById("root")).render(
    <StrictMode>
      <App />
    </StrictMode>,
  ),
);
playClips();
