// Wroom Toon Studio — préfiguration vectorielle des personnages (direction artistique 0.56).
// Style cible : véhicules rétro toon 3D (volumes ronds, matériaux satinés, visages expressifs).
(function () {
  const INK = "#1B1630";

  function mix(hex, target, amount) {
    const a = hex.replace("#", "");
    const b = target.replace("#", "");
    const pa = [0, 2, 4].map((i) => parseInt(a.slice(i, i + 2), 16));
    const pb = [0, 2, 4].map((i) => parseInt(b.slice(i, i + 2), 16));
    return "#" + pa.map((v, i) => Math.round(v + (pb[i] - v) * amount).toString(16).padStart(2, "0")).join("");
  }
  const lighten = (hex, n) => mix(hex, "#FFFFFF", n);
  const darken = (hex, n) => mix(hex, "#000000", n);

  const ROLES = {
    wroomy: {
      name: "Wroomy", role: "Assistant & studio", color: "#5B4BFF", roof: "#FFF6E1", accent: "#FF7A59", iris: "#6C5CE7", prop: "studio", cheeks: true, emblem: true,
    },
    chercheur: {
      name: "Chercheur", role: "Recherche & synthèse", color: "#2EC4B6", roof: "#FFF6E1", accent: "#5BB8FF", iris: "#129C8F", prop: "magnifier",
    },
    redacteur: {
      name: "Rédacteur", role: "Rédaction & réécriture", color: "#FF7A59", roof: "#FFF6E1", accent: "#FFC857", iris: "#D95534", prop: "book",
    },
    creatif: {
      name: "Créatif", role: "Image & direction artistique", color: "#FFC857", roof: "#FFF9E8", accent: "#FF7A59", iris: "#D99A14", prop: "palette",
    },
    analyste: {
      name: "Analyste", role: "Données & diagnostics", color: "#5BB8FF", roof: "#FFF6E1", accent: "#6C5CE7", iris: "#2787D9", prop: "radar",
    },
    developpeur: {
      name: "Développeur", role: "Code & automatisation", color: "#45BE8A", roof: "#FFF6E1", accent: "#FFC857", iris: "#218A5D", prop: "gears",
    },
    explorateur: {
      name: "Explorateur", role: "Web & outils externes", color: "#3D7BFF", roof: "#FFF6E1", accent: "#2EC4B6", iris: "#225BD1", prop: "compass",
    },
    organisateur: {
      name: "Organisateur", role: "Objectifs & planification", color: "#9B6DFF", roof: "#FFF6E1", accent: "#FF7A59", iris: "#7240DD", prop: "clipboard",
    },
  };

  function swirl(cx, cy, scale, color) {
    // Small ink-swirl emblem (evolves the historic Wroom cloud/ink mark).
    return `<g transform="translate(${cx} ${cy}) scale(${scale})" fill="none" stroke="${color}" stroke-width="5" stroke-linecap="round">
      <path d="M-15 4 C-18 -7 -8 -15 2 -12 C12 -9 15 3 7 9 C1 14 -9 10 -9 2 C-9 -3 -4 -6 1 -4" />
      <path d="M9 9 C14 12 20 10 23 5" opacity=".65"/>
      <path d="M-16 11 C-21 14 -27 13 -30 8" opacity=".65"/>
    </g>`;
  }

  function prop(kind, y, uid) {
    const base = y; // baseline of rack
    const stroke = `stroke="${INK}" stroke-width="5" stroke-linejoin="round" stroke-linecap="round"`;
    if (kind === "studio") {
      return `<g ${stroke}>
        <rect x="104" y="${base - 34}" width="36" height="28" rx="9" fill="#FFF6E1"/>
        <circle cx="122" cy="${base - 20}" r="10" fill="#5BB8FF"/>
        <circle cx="122" cy="${base - 20}" r="4.5" fill="${INK}" stroke="none"/>
        <path d="M148 ${base - 6} L170 ${base - 46}" />
        <path d="M166 ${base - 49} C176 ${base - 54} 183 ${base - 45} 176 ${base - 37} Z" fill="#FF7A59"/>
        <circle cx="196" cy="${base - 22}" r="15" fill="#FFC857"/>
        <circle cx="196" cy="${base - 22}" r="5" fill="${INK}" stroke="none"/>
        <circle cx="205" cy="${base - 32}" r="3.5" fill="${INK}" stroke="none"/>
      </g>`;
    }
    if (kind === "magnifier") {
      return `<g ${stroke}>
        <circle cx="152" cy="${base - 24}" r="18" fill="#EAF6FF"/>
        <circle cx="152" cy="${base - 24}" r="10" fill="#CCF2EE" stroke="none"/>
        <path d="M165 ${base - 11} L184 ${base - 2}" stroke-width="7"/>
        <path d="M120 ${base - 10} L120 ${base - 38}" />
        <circle cx="120" cy="${base - 43}" r="5" fill="#FF7A59"/>
      </g>`;
    }
    if (kind === "book") {
      return `<g ${stroke}>
        <rect x="112" y="${base - 34}" width="54" height="30" rx="7" fill="#FFF6E1"/>
        <path d="M139 ${base - 34} L139 ${base - 4}" />
        <path d="M121 ${base - 23} L131 ${base - 23} M121 ${base - 14} L131 ${base - 14} M147 ${base - 23} L158 ${base - 23} M147 ${base - 14} L158 ${base - 14}"/>
        <path d="M174 ${base - 6} C190 ${base - 38} 202 ${base - 46} 208 ${base - 40} C204 ${base - 22} 190 ${base - 8} 174 ${base - 6} Z" fill="#FFC857"/>
      </g>`;
    }
    if (kind === "palette") {
      return `<g ${stroke}>
        <path d="M112 ${base - 18} C112 ${base - 38} 132 ${base - 44} 152 ${base - 38} C172 ${base - 32} 180 ${base - 14} 164 ${base - 6} C154 ${base} 148 ${base - 10} 138 ${base - 8} C126 ${base - 5} 112 ${base - 8} 112 ${base - 18} Z" fill="#FFF6E1"/>
        <circle cx="128" cy="${base - 25}" r="4.5" fill="#FF7A59" stroke="none"/>
        <circle cx="142" cy="${base - 32}" r="4.5" fill="#5BB8FF" stroke="none"/>
        <circle cx="157" cy="${base - 26}" r="4.5" fill="#2EC4B6" stroke="none"/>
        <path d="M174 ${base - 2} L196 ${base - 44}" />
        <path d="M194 ${base - 48} C202 ${base - 56} 210 ${base - 48} 204 ${base - 40} Z" fill="#FF7A59"/>
      </g>`;
    }
    if (kind === "radar") {
      return `<g ${stroke}>
        <path d="M132 ${base - 5} C132 ${base - 34} 158 ${base - 46} 180 ${base - 34}" fill="none"/>
        <circle cx="180" cy="${base - 34}" r="6" fill="#6C5CE7"/>
        <path d="M150 ${base - 5} L168 ${base - 34} L186 ${base - 5} Z" fill="#EAF6FF" opacity=".85"/>
        <path d="M166 ${base - 5} L166 ${base - 28}" />
        <path d="M114 ${base - 6} L114 ${base - 30} M106 ${base - 30} L122 ${base - 30}" />
      </g>`;
    }
    if (kind === "gears") {
      return `<g ${stroke}>
        <circle cx="138" cy="${base - 22}" r="15" fill="#FFF6E1"/>
        <circle cx="138" cy="${base - 22}" r="5" fill="${INK}" stroke="none"/>
        <path d="M138 ${base - 43} L138 ${base - 37} M138 ${base - 7} L138 ${base - 1} M159 ${base - 22} L153 ${base - 22} M123 ${base - 22} L117 ${base - 22} M153 ${base - 37} L149 ${base - 33} M127 ${base - 11} L123 ${base - 7} M153 ${base - 7} L149 ${base - 11} M127 ${base - 33} L123 ${base - 37}"/>
        <path d="M174 ${base - 4} L198 ${base - 36}" stroke-width="7"/>
        <path d="M193 ${base - 40} C196 ${base - 48} 208 ${base - 48} 211 ${base - 40} L203 ${base - 35} Z" fill="#FFC857"/>
        <circle cx="196" cy="${base - 32}" r="5" fill="${INK}" stroke="none"/>
      </g>`;
    }
    if (kind === "compass") {
      return `<g ${stroke}>
        <circle cx="152" cy="${base - 23}" r="18" fill="#FFF6E1"/>
        <circle cx="152" cy="${base - 23}" r="11" fill="#CCF2EE" stroke="none"/>
        <path d="M152 ${base - 34} L156 ${base - 23} L152 ${base - 12} L148 ${base - 23} Z" fill="#FF7A59"/>
        <path d="M114 ${base - 5} L114 ${base - 32} M106 ${base - 32} L122 ${base - 32}" />
        <path d="M184 ${base - 5} L184 ${base - 30} M177 ${base - 30} L191 ${base - 30}" />
      </g>`;
    }
    if (kind === "clipboard") {
      return `<g ${stroke}>
        <rect x="118" y="${base - 38}" width="42" height="36" rx="7" fill="#FFF6E1"/>
        <rect x="131" y="${base - 43}" width="16" height="9" rx="4" fill="#FF7A59"/>
        <path d="M127 ${base - 25} L131 ${base - 21} L139 ${base - 29} M127 ${base - 13} L131 ${base - 9} L139 ${base - 17}" stroke-width="4"/>
        <path d="M148 ${base - 23} L153 ${base - 23} M148 ${base - 11} L153 ${base - 11}" stroke-width="4"/>
        <path d="M176 ${base - 5} L190 ${base - 38}" />
        <path d="M187 ${base - 42} L198 ${base - 38} L192 ${base - 29} L183 ${base - 33} Z" fill="#6C5CE7"/>
      </g>`;
    }
    return "";
  }

  function renderVehicle(key, opts = {}) {
    const c = ROLES[key] || ROLES.wroomy;
    const uid = opts.uid || key;
    const glassDark = opts.glassDark || false;
    const eyeY = 112;
    const bodyLight = lighten(c.color, 0.28);
    const bodyDark = darken(c.color, 0.18);
    const roofShade = darken(c.roof, 0.05);
    const glassA = glassDark ? "#2B3158" : "#EAF7FF";
    const glassB = glassDark ? "#1D2141" : "#BFE6FF";
    return `<svg viewBox="0 0 320 280" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="${c.name}" class="toon-vehicle">
      <defs>
        <linearGradient id="body-${uid}" x1="0" y1="0" x2="0.4" y2="1">
          <stop offset="0" stop-color="${bodyLight}"/><stop offset="0.55" stop-color="${c.color}"/><stop offset="1" stop-color="${bodyDark}"/>
        </linearGradient>
        <linearGradient id="glass-${uid}" x1="0" y1="0" x2="0.6" y2="1">
          <stop offset="0" stop-color="${glassA}"/><stop offset="1" stop-color="${glassB}"/>
        </linearGradient>
        <linearGradient id="roof-${uid}" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color="${lighten(c.roof, 0.45)}"/><stop offset="1" stop-color="${roofShade}"/>
        </linearGradient>
        <radialGradient id="lamp-${uid}" cx="0.4" cy="0.35" r="0.7">
          <stop offset="0" stop-color="#FFFDF2"/><stop offset="0.55" stop-color="#FFE9A8"/><stop offset="1" stop-color="#FFC857"/>
        </radialGradient>
      </defs>
      <ellipse cx="160" cy="250" rx="112" ry="16" fill="${INK}" opacity="0.16"/>
      <g class="roof-rack">${prop(c.prop, 50, uid)}</g>
      <!-- antenna -->
      <path d="M247 74 C252 55 251 44 245 34" fill="none" stroke="${INK}" stroke-width="5" stroke-linecap="round"/>
      <circle cx="244" cy="29" r="7" fill="${c.accent}" stroke="${INK}" stroke-width="4"/>
      <!-- roof -->
      <rect x="72" y="50" width="176" height="52" rx="25" fill="url(#roof-${uid})" stroke="${INK}" stroke-width="6"/>
      <path d="M93 60 C125 54 195 54 227 60" fill="none" stroke="#FFFFFF" stroke-width="5" stroke-linecap="round" opacity="0.55"/>
      <!-- body -->
      <rect x="52" y="80" width="216" height="146" rx="46" fill="url(#body-${uid})" stroke="${INK}" stroke-width="6"/>
      <path d="M69 116 C74 96 88 91 108 89" fill="none" stroke="#FFFFFF" stroke-width="7" stroke-linecap="round" opacity="0.3"/>
      <!-- side stripe -->
      <path d="M58 176 C112 188 208 188 262 176" fill="none" stroke="${c.accent}" stroke-width="9" opacity="0.85"/>
      <!-- mirrors -->
      <rect x="32" y="126" width="24" height="17" rx="8.5" fill="${c.color}" stroke="${INK}" stroke-width="5.5"/>
      <rect x="264" y="126" width="24" height="17" rx="8.5" fill="${c.color}" stroke="${INK}" stroke-width="5.5"/>
      <!-- windshield -->
      <rect x="87" y="88" width="146" height="66" rx="24" fill="url(#glass-${uid})" stroke="${INK}" stroke-width="6"/>
      <path d="M100 99 C118 93 142 92 158 92" fill="none" stroke="#FFFFFF" stroke-width="6" stroke-linecap="round" opacity="${glassDark ? "0.22" : "0.8"}"/>
      <!-- eyes -->
      <g>
        <ellipse cx="127" cy="${eyeY + 9}" rx="20" ry="24" fill="#FFFFFF" stroke="${INK}" stroke-width="5"/>
        <ellipse cx="193" cy="${eyeY + 9}" rx="20" ry="24" fill="#FFFFFF" stroke="${INK}" stroke-width="5"/>
        <circle cx="129" cy="${eyeY + 11}" r="11" fill="${c.iris}"/>
        <circle cx="191" cy="${eyeY + 11}" r="11" fill="${c.iris}"/>
        <circle cx="129" cy="${eyeY + 11}" r="6" fill="${INK}"/>
        <circle cx="191" cy="${eyeY + 11}" r="6" fill="${INK}"/>
        <circle cx="125" cy="${eyeY + 5}" r="3.6" fill="#FFFFFF"/>
        <circle cx="187" cy="${eyeY + 5}" r="3.6" fill="#FFFFFF"/>
        <circle cx="133" cy="${eyeY + 17}" r="1.8" fill="#FFFFFF" opacity="0.8"/>
        <circle cx="195" cy="${eyeY + 17}" r="1.8" fill="#FFFFFF" opacity="0.8"/>
        <path d="M109 ${eyeY - 15} C116 ${eyeY - 22} 130 ${eyeY - 22} 138 ${eyeY - 16}" fill="none" stroke="${INK}" stroke-width="5" stroke-linecap="round"/>
        <path d="M182 ${eyeY - 16} C190 ${eyeY - 22} 204 ${eyeY - 22} 211 ${eyeY - 15}" fill="none" stroke="${INK}" stroke-width="5" stroke-linecap="round"/>
      </g>
      ${c.cheeks ? `<ellipse cx="103" cy="153" rx="9" ry="5" fill="#FF8FA3" opacity="0.55"/><ellipse cx="217" cy="153" rx="9" ry="5" fill="#FF8FA3" opacity="0.55"/>` : ""}
      <!-- headlights -->
      <circle cx="88" cy="180" r="15" fill="url(#lamp-${uid})" stroke="${INK}" stroke-width="5.5"/>
      <circle cx="232" cy="180" r="15" fill="url(#lamp-${uid})" stroke="${INK}" stroke-width="5.5"/>
      <circle cx="83" cy="175" r="4" fill="#FFFFFF" opacity="0.9"/>
      <circle cx="227" cy="175" r="4" fill="#FFFFFF" opacity="0.9"/>
      <!-- grille + smile -->
      <rect x="112" y="166" width="96" height="36" rx="16" fill="${darken(c.color, 0.08)}" stroke="${INK}" stroke-width="5.5"/>
      <path d="M128 182 C142 194 178 194 192 182" fill="none" stroke="${INK}" stroke-width="6" stroke-linecap="round"/>
      <path d="M148 189 C156 194 164 194 172 189" fill="none" stroke="#FFFFFF" stroke-width="4" stroke-linecap="round" opacity="0.75"/>
      <!-- bumper -->
      <rect x="66" y="204" width="188" height="22" rx="11" fill="${lighten(c.roof, 0.2)}" stroke="${INK}" stroke-width="6"/>
      <circle cx="94" cy="215" r="4" fill="${c.accent}"/>
      <circle cx="226" cy="215" r="4" fill="${c.accent}"/>
      <!-- wheels -->
      <g>
        <circle cx="94" cy="222" r="29" fill="#221D3A" stroke="${INK}" stroke-width="6"/>
        <circle cx="94" cy="222" r="15" fill="${c.roof}" stroke="${INK}" stroke-width="4"/>
        <circle cx="94" cy="222" r="6" fill="${c.accent}"/>
        <circle cx="226" cy="222" r="29" fill="#221D3A" stroke="${INK}" stroke-width="6"/>
        <circle cx="226" cy="222" r="15" fill="${c.roof}" stroke="${INK}" stroke-width="4"/>
        <circle cx="226" cy="222" r="6" fill="${c.accent}"/>
      </g>
      ${c.emblem ? `<g><circle cx="160" cy="150" r="16" fill="${c.roof}" stroke="${INK}" stroke-width="4"/>${swirl(160, 150, 0.35, INK)}</g>` : ""}
    </svg>`;
  }

  function renderAppIcon(size = 128) {
    // Squircle app icon: Wroomy front face on violet gradient.
    return `<svg viewBox="0 0 200 200" width="${size}" height="${size}" xmlns="http://www.w3.org/2000/svg">
      <defs>
        <linearGradient id="icon-bg" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stop-color="#8175FF"/><stop offset="0.55" stop-color="#5B4BFF"/><stop offset="1" stop-color="#2B227D"/>
        </linearGradient>
        <radialGradient id="icon-glow" cx="0.28" cy="0.18" r="0.8">
          <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.45"/><stop offset="1" stop-color="#FFFFFF" stop-opacity="0"/>
        </radialGradient>
      </defs>
      <rect x="8" y="8" width="184" height="184" rx="52" fill="url(#icon-bg)" stroke="#1B1630" stroke-width="8"/>
      <rect x="8" y="8" width="184" height="184" rx="52" fill="url(#icon-glow)"/>
      <g transform="translate(18 32) scale(0.58)">
        ${renderVehicle("wroomy", { uid: "icon", glassDark: false }).replace(/^<svg[^>]*>|<\/svg>$/g, "")}
      </g>
      <circle cx="158" cy="44" r="10" fill="#FFC857" stroke="#1B1630" stroke-width="5"/>
    </svg>`;
  }

  window.WROOM_TOON = { ROLES, renderVehicle, renderAppIcon, swirl, palette: {
    ink: "#1B1630", cream: "#F8F3E8", paper: "#FFFBF2", violet: "#6C5CE7", violetLight: "#9B8CFF", coral: "#FF7A59", mustard: "#FFC857", mint: "#2EC4B6", mintSoft: "#CCF2EE", sky: "#5BB8FF", raspberry: "#FF5D8F"
  }};
})();
