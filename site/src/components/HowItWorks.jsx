import { steps } from "../data.jsx";
import { SideBySideClip, VerticalClip, WideClip } from "./ClipArt.jsx";

const outputs = [
  [WideClip, "Full clip, 1920x1080: your view, then each victim's"],
  [SideBySideClip, "Side by side, lined up by tick so both halves show the same instant"],
  [VerticalClip, "Vertical 9:16 with a caption"],
];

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
        <div className="outs">
          {outputs.map(([Art, caption]) => (
            <figure key={caption}>
              <Art />
              <figcaption>{caption}</figcaption>
            </figure>
          ))}
        </div>
      </div>
    </section>
  );
}
