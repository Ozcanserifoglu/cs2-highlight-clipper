import { faq } from "../data.jsx";

export default function Faq() {
  return (
    <section className="band" id="faq">
      <div className="wrap">
        <h2>Questions</h2>
        {faq.map(({ q, a }) => (
          <details key={q}>
            <summary>{q}</summary>
            <div>{a}</div>
          </details>
        ))}
      </div>
    </section>
  );
}
