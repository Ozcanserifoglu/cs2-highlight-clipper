import { StrictMode } from "react";
import { renderToString } from "react-dom/server";
import App from "./App.jsx";
import NotFound from "./components/NotFound.jsx";

export function render() {
  return renderToString(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}

export function renderNotFound() {
  return renderToString(<NotFound />);
}
