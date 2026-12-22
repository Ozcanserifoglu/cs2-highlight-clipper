import { compare, REPO_URL } from "../data.jsx";

export default function Compare() {
  const ours = compare.columns.length - 1;
  return (
    <section className="band" id="compare">
      <div className="wrap">
        <h2>How it compares</h2>
        <p>
          Most CS2 clip tools come in two kinds. Cloud services read your matches on their servers. Live recorders run
          next to the game and save what was on your screen. CS Clipper belongs to a third, smaller kind that films the
          demo on your own PC.
        </p>
        <div className="scroll">
          <table className="stack">
            <thead>
              <tr>
                <th />
                {compare.columns.map((c, i) => (
                  <th key={c} className={i === ours ? "us" : undefined}>
                    {c}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {compare.rows.map(([label, ...cells]) => (
                <tr key={label}>
                  <th>{label}</th>
                  {cells.map((cell, i) => (
                    <td key={i} className={i === ours ? "us" : undefined} data-l={compare.short[i]}>
                      {cell}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <p className="note">
          Checked in December 2026. Prices and limits change; the{" "}
          <a href={`${REPO_URL}/blob/main/docs/competitors.md`}>full comparison</a> names each tool and links its
          sources.
        </p>
      </div>
    </section>
  );
}
