// Small pieces the guides share.
import { LATEST_URL } from "../data.jsx";

export const Ext = ({ href, children }) => (
  <a href={href} rel="noopener">
    {children}
  </a>
);

export const G = ({ to, children }) => <a href={`/guides/${to}/`}>{children}</a>;

export const Cmd = ({ children }) => (
  <pre tabIndex="0">
    <code>{children}</code>
  </pre>
);

export function T({ head, rows, label }) {
  return (
    <div className="scroll" tabIndex="0" role="region" aria-label={label}>
      <table>
        <thead>
          <tr>
            {head.map((h, i) => (
              <th key={i} scope="col">
                {h}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr key={i}>
              {r.map((c, j) =>
                j === 0 ? (
                  <th key={j} scope="row">
                    {c}
                  </th>
                ) : (
                  <td key={j}>{c}</td>
                ),
              )}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

// Where the app comes up in a guide. The words differ per page.
export const App = ({ children, button = "Download CS Clipper" }) => (
  <div className="appbox">
    {children}
    <a className="btn main small" href={LATEST_URL}>
      {button}
    </a>
  </div>
);
