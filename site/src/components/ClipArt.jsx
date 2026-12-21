// Small drawings of the three video formats the app makes.

export function WideClip() {
  return (
    <svg viewBox="0 0 320 180" role="img" aria-label="Full clip, 16:9"><rect width="320" height="180" rx="10" fill="#c9a06d"/><rect width="320" height="70" rx="10" fill="#5fb7c3"/><rect y="60" width="320" height="10" fill="#5fb7c3"/><path d="M140 180V96a20 20 0 0 1 40 0v84z" fill="#4a2f1f"/><circle cx="160" cy="110" r="6" fill="#1d1a18"/><path d="M160 98v-6M160 122v6M148 110h-6M172 110h6" stroke="#7dff9a" strokeWidth="2"/><rect x="12" y="12" width="96" height="22" rx="6" fill="#17120e" opacity=".85"/><text x="20" y="28" fontFamily="Barlow Condensed,Arial Narrow,sans-serif" fontWeight="700" fontSize="14" fill="#f3e6cf">ACE · 91</text></svg>
  );
}

export function SideBySideClip() {
  return (
    <svg viewBox="0 0 320 180" role="img" aria-label="Side by side clip"><rect width="160" height="180" rx="10" fill="#c9a06d"/><rect width="160" height="70" rx="10" fill="#5fb7c3"/><rect y="60" width="160" height="10" fill="#5fb7c3"/><path d="M60 180V100a20 20 0 0 1 40 0v80z" fill="#4a2f1f"/><circle cx="80" cy="112" r="6" fill="#1d1a18"/><path d="M80 100v-6M80 124v6M68 112h-6M92 112h6" stroke="#7dff9a" strokeWidth="2"/><rect x="160" width="160" height="180" rx="10" fill="#3f6f78"/><rect x="160" y="60" width="160" height="120" fill="#a67b4c"/><circle cx="196" cy="100" r="9" fill="#1d1a18"/><path d="M184 180q0-60 12-66q14 4 16 66z" fill="#1d1a18"/><rect x="160" width="160" height="180" fill="#ef4d2a" opacity=".12"/><rect x="158" width="4" height="180" fill="#17120e"/></svg>
  );
}

export function VerticalClip() {
  return (
    <svg viewBox="0 0 101 180" role="img" aria-label="Vertical clip, 9:16"><rect width="101" height="180" rx="10" fill="#c9a06d"/><rect width="101" height="44" rx="10" fill="#5fb7c3"/><path d="M38 90V58a12.5 12.5 0 0 1 25 0v32z" fill="#4a2f1f"/><circle cx="50.5" cy="66" r="4" fill="#1d1a18"/><rect y="88" width="101" height="92" rx="0" fill="#3f6f78"/><rect y="110" width="101" height="70" fill="#a67b4c"/><circle cx="28" cy="122" r="6" fill="#1d1a18"/><path d="M20 180q0-46 8-50q10 3 11 50z" fill="#1d1a18"/><rect y="88" width="101" height="3" fill="#17120e"/><rect x="8" y="8" width="56" height="16" rx="4" fill="#17120e" opacity=".85"/><text x="13" y="20" fontFamily="Barlow Condensed,Arial Narrow,sans-serif" fontWeight="700" fontSize="11" fill="#f3e6cf">CLUTCH 96</text></svg>
  );
}

