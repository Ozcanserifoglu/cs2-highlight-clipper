import { StrictMode } from "react";
import { createRoot, hydrateRoot } from "react-dom/client";
import App from "./App.jsx";
import "./styles.css";

const root = document.getElementById("root");
const app = (
  <StrictMode>
    <App />
  </StrictMode>
);

// The build renders the page to HTML ahead of time; in that case React only
// takes over the markup that is already there.
if (root.hasChildNodes()) hydrateRoot(root, app);
else createRoot(root).render(app);
