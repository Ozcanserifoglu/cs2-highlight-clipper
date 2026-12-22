import articles from "../articles/index.js";
import { moments, parts } from "../data.jsx";

function Moment({ score, title, detail, tags }) {
  return (
    <div className="moment">
      <div className="score">{score}</div>
      <div>
        <b>{title}</b>
        <span>{detail}</span>
        <div className="tags">
          {tags.map((t, i) => (
            <span key={t} className={i === 0 ? "tag hot" : "tag"}>
              {t}
            </span>
          ))}
        </div>
      </div>
    </div>
  );
}

export default function Features() {
  return (
    <section className="band" id="features">
      <div className="wrap split">
        <div>
          <h2>It knows a clutch from a lucky spray</h2>
          <p>
            Many clip tools go by simple rules, such as three kills or a headshot. CS Clipper also looks at how the kill
            happened.
          </p>
          <p>
            For a peek it measures how fast you swung out, whether you stopped in time to shoot straight, how long you
            took to react once the enemy was visible, and where your crosshair sat. A one tap after a clean counter
            strafe ranks above the same kill sprayed down at a walk.
          </p>
          {articles.some((a) => a.slug === "measuring-cs2-peeks") && (
            <p>
              See <a href="/guides/measuring-cs2-peeks/">what we measured in 62 kills</a> from one demo.
            </p>
          )}
          <p>
            Clutches are scored by the odds you faced, from 1v1 up to 1v5, and by how well you took the fights inside
            them. Multikills earn more when the kills come close together.
          </p>
          <p>
            The <b>Your best</b> card ranks the moments of every match you have analysed, marks the ones above your
            usual level and joins them into a montage.
          </p>
        </div>
        <div>
          <div className="moments" aria-label="Example moments">
            {moments.map((m) => (
              <Moment key={m.title} {...m} />
            ))}
          </div>
          <div className="parts" aria-label="Score breakdown of the first moment">
            {parts.map(([name, value]) => (
              <div className="part" key={name}>
                <span>{name}</span>
                <div className="bar">
                  <i style={{ width: `${value * 100}%` }} />
                </div>
                <span>{value.toFixed(2)}</span>
              </div>
            ))}
          </div>
          <p className="note">
            The first moment and its breakdown come from a public Mirage demo. The other two are examples.
          </p>
        </div>
      </div>
    </section>
  );
}
