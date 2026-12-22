import { steps } from "../data.jsx";
import Clips from "./Clips.jsx";

export default function HowItWorks() {
  return (
    <section className="band alt" id="how">
      <div className="wrap">
        <h2>From match to video in four steps</h2>
        <ol className="steps">
          {steps.map((s) => (
            <li key={s.title}>
              <h3>{s.title}</h3>
              <p>{s.text}</p>
            </li>
          ))}
        </ol>
        <Clips />
      </div>
    </section>
  );
}
