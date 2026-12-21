import { strip } from "../data.jsx";

export default function Strip() {
  return (
    <section className="band strip" aria-label="In short">
      <div className="wrap">
        {strip.map((s) => (
          <div key={s.title}>
            <h3>{s.title}</h3>
            <p>{s.text}</p>
          </div>
        ))}
      </div>
    </section>
  );
}
