export default function HeroArt() {
  return (
    <svg viewBox="0 0 560 600" role="img" aria-label="A vertical clip on a phone: the killer's view on top, the victim's view below, with a ranked list of moments beside it">
      <defs>
        <linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stopColor="#5fb7c3"/><stop offset="1" stopColor="#bfe0d6"/></linearGradient>
        <linearGradient id="wallL" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stopColor="#b98e5c"/><stop offset="1" stopColor="#d9b382"/></linearGradient>
        <linearGradient id="wallR" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stopColor="#e6c79a"/><stop offset="1" stopColor="#c79e6b"/></linearGradient>
        <linearGradient id="dusk" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stopColor="#3f6f78"/><stop offset="1" stopColor="#8fb6b0"/></linearGradient>
        <linearGradient id="glass" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stopColor="#2b2520"/><stop offset="1" stopColor="#120e0b"/></linearGradient>
        <clipPath id="scr"><rect x="212" y="42" width="246" height="516" rx="22"/></clipPath>
        <filter id="sh" x="-40%" y="-30%" width="180%" height="180%"><feDropShadow dx="0" dy="14" stdDeviation="14" floodColor="#3a1d08" floodOpacity=".35"/></filter>
      </defs>
    
      {/* ground shadow */}
      <ellipse cx="335" cy="584" rx="170" ry="12" fill="#3a1d08" opacity=".18"/>
    
      {/* phone */}
      <rect x="200" y="30" width="270" height="540" rx="34" fill="url(#glass)" filter="url(#sh)"/>
      <g clipPath="url(#scr)">
        {/* killer view */}
        <rect x="212" y="42" width="246" height="258" fill="url(#sky)"/>
        <polygon points="212,90 290,130 290,300 212,300" fill="url(#wallL)"/>
        <polygon points="458,70 380,122 380,300 458,300" fill="url(#wallR)"/>
        <rect x="290" y="130" width="90" height="170" fill="#e2c193"/>
        <path d="M312 300 V196 a23 23 0 0 1 46 0 V300 Z" fill="#4a2f1f"/>
        <rect x="290" y="270" width="90" height="30" fill="#c99f69"/>
        <polygon points="212,300 458,300 458,286 380,262 290,262 212,282" fill="#caa06c"/>
        {/* enemy in the arch */}
        <circle cx="335" cy="214" r="8" fill="#1d1a18"/>
        <path d="M323 262 q0-36 12-38 q12 2 12 38 Z" fill="#1d1a18"/>
        {/* crosshair on the head */}
        <g stroke="#7dff9a" strokeWidth="2.4" strokeLinecap="round">
          <path d="M335 202 v-7 M335 226 v7 M323 214 h-7 M347 214 h7"/>
        </g>
        {/* rifle */}
        <path d="M392 300 l20-58 q4-8 12-6 l34 10 v54 Z" fill="#2c2622"/>
        <path d="M404 268 l46 12" stroke="#4b423b" strokeWidth="5" strokeLinecap="round"/>
    
        {/* divider */}
        <rect x="212" y="298" width="246" height="4" fill="#120e0b"/>
    
        {/* victim view */}
        <rect x="212" y="302" width="246" height="256" fill="url(#dusk)"/>
        <polygon points="212,330 262,352 262,558 212,558" fill="#9c7146"/>
        <rect x="262" y="352" width="196" height="206" fill="#c9a06d"/>
        <rect x="262" y="352" width="196" height="16" fill="#b58a58"/>
        <rect x="300" y="410" width="60" height="80" fill="#a67b4c"/>
        <polygon points="212,558 458,558 458,520 262,512 212,530" fill="#b38550"/>
        {/* the peeker coming round the corner */}
        <circle cx="262" cy="430" r="11" fill="#1d1a18"/>
        <path d="M246 520 q0-66 16-72 q18 4 20 72 Z" fill="#1d1a18"/>
        <path d="M276 462 l34 -6" stroke="#1d1a18" strokeWidth="7" strokeLinecap="round"/>
        <circle cx="314" cy="455" r="7" fill="#ffd27a"/>
        <rect x="212" y="302" width="246" height="256" fill="#ef4d2a" opacity=".14"/>
    
        {/* captions */}
        <rect x="226" y="56" width="134" height="30" rx="8" fill="#17120e" opacity=".85"/>
        <text x="238" y="77" fontFamily="Barlow Condensed, Arial Narrow, sans-serif" fontWeight="700" fontSize="17" fill="#f3e6cf">1v3 CLUTCH</text>
        <rect x="404" y="54" width="42" height="34" rx="8" fill="#b44a1f"/>
        <text x="425" y="78" textAnchor="middle" fontFamily="Barlow Condensed, Arial Narrow, sans-serif" fontWeight="700" fontSize="22" fill="#fff8ef">96</text>
        <rect x="328" y="314" width="118" height="26" rx="7" fill="#17120e" opacity=".8"/>
        <text x="338" y="332" fontFamily="Barlow Condensed, Arial Narrow, sans-serif" fontWeight="700" fontSize="15" fill="#f3e6cf">VICTIM'S VIEW</text>
      </g>
      <rect x="300" y="48" width="70" height="8" rx="4" fill="#120e0b"/>
    
      {/* ranked list */}
      <g fontFamily="system-ui, Segoe UI, sans-serif" filter="url(#sh)">
        <g transform="translate(14 150)">
          <rect width="232" height="66" rx="12" fill="#fbf4e7" stroke="#d8bf97"/>
          <text x="16" y="44" fontFamily="Barlow Condensed, Arial Narrow, sans-serif" fontWeight="700" fontSize="32" fill="#b44a1f">96</text>
          <text x="66" y="30" fontSize="15" fontWeight="650" fill="#2a1a10">1v3 clutch, won</text>
          <rect x="66" y="40" width="40" height="17" rx="8.5" fill="#1f6f7c"/><text x="86" y="53" fontSize="11" textAnchor="middle" fill="#fff">3K</text>
          <rect x="112" y="40" width="54" height="17" rx="8.5" fill="#e9d3ad"/><text x="139" y="53" fontSize="11" textAnchor="middle" fill="#2a1a10">one tap</text>
        </g>
        <g transform="translate(34 230)">
          <rect width="212" height="60" rx="12" fill="#fbf4e7" stroke="#d8bf97"/>
          <text x="16" y="40" fontFamily="Barlow Condensed, Arial Narrow, sans-serif" fontWeight="700" fontSize="28" fill="#b44a1f">88</text>
          <text x="62" y="27" fontSize="14" fontWeight="650" fill="#2a1a10">Wide swing peek</text>
          <text x="62" y="46" fontSize="12" fill="#6b5140">react 190 ms, headshot</text>
        </g>
        <g transform="translate(54 304)">
          <rect width="192" height="60" rx="12" fill="#fbf4e7" stroke="#d8bf97"/>
          <text x="16" y="40" fontFamily="Barlow Condensed, Arial Narrow, sans-serif" fontWeight="700" fontSize="28" fill="#b44a1f">81</text>
          <text x="62" y="27" fontSize="14" fontWeight="650" fill="#2a1a10">4K in 6 seconds</text>
          <text x="62" y="46" fontSize="12" fill="#6b5140">round 14</text>
        </g>
      </g>
    </svg>
  );
}
