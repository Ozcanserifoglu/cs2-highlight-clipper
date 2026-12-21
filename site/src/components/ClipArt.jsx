// Plain diagrams of the three video formats the app makes: which view goes
// where, and where the caption sits. No game scenes on purpose.

function Caption({ x, y, w = 92, text }) {
  return (
    <g>
      <rect x={x} y={y} width={w} height="20" rx="5" className="d-cap" />
      <text x={x + 8} y={y + 14} className="d-cap-t">
        {text}
      </text>
    </g>
  );
}

function View({ x, y, w, h, label, victim = false }) {
  return (
    <g>
      <rect x={x} y={y} width={w} height={h} rx="8" className={victim ? "d-victim" : "d-killer"} />
      <path d={`M${x + w / 2} ${y + h / 2 - 9}v6m0 6v6m-15-9h6m6 0h6`} className="d-cross" />
      <text x={x + 10} y={y + h - 10} className="d-label">
        {label}
      </text>
    </g>
  );
}

export function WideClip() {
  return (
    <svg viewBox="0 0 320 180" role="img" aria-label="Full clip, 16:9, your view then each victim's">
      <View x={0} y={0} w={320} h={180} label="Your view, then the victim's" />
      <Caption x={10} y={10} text="ACE · 91" w={70} />
    </svg>
  );
}

export function SideBySideClip() {
  return (
    <svg viewBox="0 0 320 180" role="img" aria-label="Side by side clip, killer left, victim right">
      <View x={0} y={0} w={157} h={180} label="Killer" />
      <View x={163} y={0} w={157} h={180} label="Victim" victim />
      <Caption x={10} y={10} text="1v2 · 78" w={66} />
    </svg>
  );
}

export function VerticalClip() {
  return (
    <svg viewBox="0 0 101 180" role="img" aria-label="Vertical 9:16 clip, killer on top, victim below">
      <View x={0} y={0} w={101} h={87} label="Killer" />
      <View x={0} y={93} w={101} h={87} label="Victim" victim />
      <Caption x={6} y={6} text="3K · 64" w={54} />
    </svg>
  );
}
