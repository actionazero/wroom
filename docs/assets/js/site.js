/* Wroom — site vitrine & documentation (JavaScript sans dépendance) */
(function () {
  "use strict";

  const root = document.documentElement;
  const THEME_KEY = "wroom-site-theme";
  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const isEn = root.lang.toLowerCase().startsWith("en");

  /* ------------------------------------------------------------------ */
  /* Icônes SVG (sprite injecté une seule fois)                           */
  /* ------------------------------------------------------------------ */
  const ICONS = {
    "i-download": '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/><path d="M12 15V3"/>',
    "i-book": '<path d="M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z"/><path d="M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z"/>',
    "i-github": '<path fill="currentColor" stroke="none" d="M12 .5C5.73.5.5 5.73.5 12a11.5 11.5 0 0 0 7.86 10.92c.58.1.79-.25.79-.56v-2.17c-3.2.7-3.88-1.37-3.88-1.37-.52-1.33-1.28-1.68-1.28-1.68-1.05-.72.08-.7.08-.7 1.16.08 1.77 1.19 1.77 1.19 1.03 1.77 2.7 1.26 3.36.96.1-.75.4-1.26.73-1.55-2.55-.29-5.23-1.28-5.23-5.7 0-1.26.45-2.29 1.19-3.1-.12-.29-.52-1.46.11-3.05 0 0 .97-.31 3.18 1.18a11 11 0 0 1 5.8 0c2.2-1.49 3.17-1.18 3.17-1.18.63 1.59.23 2.76.12 3.05.74.81 1.18 1.84 1.18 3.1 0 4.43-2.69 5.4-5.25 5.69.41.36.78 1.06.78 2.14v3.17c0 .31.21.67.8.56A11.5 11.5 0 0 0 23.5 12C23.5 5.73 18.27.5 12 .5z"/>',
    "i-sun": '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/>',
    "i-moon": '<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9z"/>',
    "i-menu": '<path d="M4 6h16M4 12h16M4 18h16"/>',
    "i-x": '<path d="M18 6 6 18M6 6l12 12"/>',
    "i-arrow-right": '<path d="M5 12h14M13 6l6 6-6 6"/>',
    "i-arrow-up-right": '<path d="M7 17 17 7M7 7h10v10"/>',
    "i-arrow-up": '<path d="M12 19V5M6 11l6-6 6 6"/>',
    "i-check": '<path d="M20 6 9 17l-5-5"/>',
    "i-copy": '<rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>',
    "i-shield": '<path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="m9 12 2 2 4-4"/>',
    "i-lock": '<rect x="3" y="11" width="18" height="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
    "i-key": '<circle cx="7.5" cy="15.5" r="3.5"/><path d="m10 13 9-9 3 3-3 3 2 2-4 4-2-2-2 2"/>',
    "i-sparkles": '<path d="m12 3 1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3z"/><path d="M19 15l.8 2.2L22 18l-2.2.8L19 21l-.8-2.2L16 18l2.2-.8L19 15z"/><path d="M5 16l.6 1.6L7 18l-1.4.6L5 20l-.6-1.4L3 18l1.4-.4L5 16z"/>',
    "i-image": '<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="8.5" cy="8.5" r="1.5"/><path d="m21 15-5-5L5 21"/>',
    "i-video": '<rect x="2" y="4" width="14" height="16" rx="2"/><path d="m22 8-6 4 6 4V8z"/>',
    "i-message": '<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>',
    "i-bot": '<rect x="3" y="11" width="18" height="10" rx="2"/><circle cx="12" cy="5" r="2"/><path d="M12 7v4M8 16h.01M16 16h.01M2 14h1M21 14h1"/>',
    "i-library": '<rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><rect x="14" y="14" width="7" height="7" rx="1"/>',
    "i-layers": '<path d="m12 2 10 5-10 5L2 7l10-5z"/><path d="m2 17 10 5 10-5"/><path d="m2 12 10 5 10-5"/>',
    "i-share": '<circle cx="18" cy="5" r="3"/><circle cx="6" cy="12" r="3"/><circle cx="18" cy="19" r="3"/><path d="m8.6 13.5 6.8 4M15.4 6.5l-6.8 4"/>',
    "i-activity": '<path d="M22 12h-4l-3 9L9 3l-3 9H2"/>',
    "i-heart": '<path d="M20.8 4.6a5.5 5.5 0 0 0-7.8 0L12 5.7l-1.1-1.1a5.5 5.5 0 0 0-7.8 7.8l1.1 1.1L12 21l7.8-7.5 1.1-1.1a5.5 5.5 0 0 0-.1-7.8z"/>',
    "i-globe": '<circle cx="12" cy="12" r="10"/><path d="M2 12h20M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/>',
    "i-drive": '<path d="M22 12H2"/><path d="M5.5 5h13l3.5 7v5a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-5z"/><path d="M6 16h.01M10 16h.01"/>',
    "i-refresh": '<path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/>',
    "i-chevron-down": '<path d="m6 9 6 6 6-6"/>',
    "i-search": '<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>',
    "i-terminal": '<path d="m4 17 6-6-6-6M12 19h8"/>',
    "i-package": '<path d="M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16z"/><path d="m3.3 7 8.7 5 8.7-5M12 22V12"/>',
    "i-monitor": '<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8M12 17v4"/>',
    "i-wand": '<path d="m15 4 5 5L7 22H2v-5z"/><path d="m14 5 5 5M6 3v4M4 5h4M19 14v4M17 16h4"/>',
    "i-play": '<path d="m7 4 13 8-13 8V4z"/>',
    "i-alert": '<path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z"/><path d="M12 9v4M12 17h.01"/>',
    "i-info": '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4M12 8h.01"/>',
    "i-lightbulb": '<path d="M9 18h6M10 22h4"/><path d="M12 2a7 7 0 0 0-4 12.7c.6.5 1 1.2 1 2V17h6v-.3c0-.8.4-1.5 1-2A7 7 0 0 0 12 2z"/>',
    "i-clock": '<circle cx="12" cy="12" r="10"/><path d="M12 6v6l4 2"/>',
    "i-bell": '<path d="M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9"/><path d="M13.7 21a2 2 0 0 1-3.4 0"/>',
    "i-server": '<rect x="2" y="3" width="20" height="8" rx="2"/><rect x="2" y="13" width="20" height="8" rx="2"/><path d="M6 7h.01M6 17h.01"/>',
    "i-cpu": '<rect x="6" y="6" width="12" height="12" rx="2"/><path d="M9 1v3M15 1v3M9 20v3M15 20v3M20 9h3M20 14h3M1 9h3M1 14h3"/>',
    "i-cloud": '<path d="M17.5 19a4.5 4.5 0 0 0 .9-8.9A7 7 0 0 0 4.6 12 3.5 3.5 0 0 0 6 19z"/>',
    "i-folder": '<path d="M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.7-.9L9.2 3.9A2 2 0 0 0 7.5 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2z"/>',
    "i-zap": '<path d="M13 2 3 14h9l-1 8 10-12h-9l1-8z"/>',
    "i-plug": '<path d="M12 22v-5M9 8V2M15 8V2M18 8v4a6 6 0 0 1-12 0V8z"/>',
    "i-code": '<path d="m16 18 6-6-6-6M8 6l-6 6 6 6"/>',
    "i-eye": '<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7z"/><circle cx="12" cy="12" r="3"/>',
    "i-external": '<path d="M15 3h6v6M10 14 21 3M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>',
    "i-star": '<path d="m12 2 3.1 6.3 6.9 1-5 4.9 1.2 6.8L12 17.8 5.8 21l1.2-6.8-5-4.9 6.9-1L12 2z"/>',
    "i-users": '<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M22 21v-2a4 4 0 0 0-3-3.87M16 3.13a4 4 0 0 1 0 7.75"/>',
    "i-wifi-off": '<path d="m2 2 20 20M8.5 16.5a5 5 0 0 1 7 0M5 12.5a10 10 0 0 1 3.5-2.4M19 12.5a10 10 0 0 0-9-2.5M2 8.8a15 15 0 0 1 4.2-2.6M22 8.8a15 15 0 0 0-11-3.6M12 20h.01"/>',
    "i-sliders": '<path d="M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6"/>',
    "i-smartphone": '<rect x="5" y="2" width="14" height="20" rx="2"/><path d="M12 18h.01"/>',
    "i-database": '<ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M21 12c0 1.7-4 3-9 3s-9-1.3-9-3M3 5v14c0 1.7 4 3 9 3s9-1.3 9-3V5"/>',
    "i-link": '<path d="M10 13a5 5 0 0 0 7.1 0l3-3a5 5 0 0 0-7.1-7.1l-1.5 1.5"/><path d="M14 11a5 5 0 0 0-7.1 0l-3 3a5 5 0 0 0 7.1 7.1l1.5-1.5"/>',
    "i-scissors": '<circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M20 4 8.1 15.9M14.5 14.5 20 20M8.1 8.1 12 12"/>',
    "i-volume": '<path d="M11 5 6 9H2v6h4l5 4V5z"/><path d="M15.5 8.5a5 5 0 0 1 0 7M19 5a10 10 0 0 1 0 14"/>',
    "i-pen": '<path d="M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/>',
    "i-eye-off": '<path d="M9.9 4.2A10.9 10.9 0 0 1 12 4c6.5 0 10 8 10 8a18.5 18.5 0 0 1-2.2 3.2M6.6 6.6A18 18 0 0 0 2 12s3.5 8 10 8a9.7 9.7 0 0 0 5.4-1.6M14.1 14.1a3 3 0 1 1-4.2-4.2M2 2l20 20"/>'
  };

  function injectSprite() {
    if (document.getElementById("wroom-icon-sprite")) return;
    const holder = document.createElement("div");
    holder.id = "wroom-icon-sprite";
    holder.setAttribute("aria-hidden", "true");
    holder.style.position = "absolute";
    holder.style.width = "0";
    holder.style.height = "0";
    holder.style.overflow = "hidden";
    holder.innerHTML =
      '<svg xmlns="http://www.w3.org/2000/svg"><defs>' +
      Object.keys(ICONS)
        .map((id) => `<symbol id="${id}" viewBox="0 0 24 24">${ICONS[id]}</symbol>`)
        .join("") +
      "</defs></svg>";
    document.body.insertBefore(holder, document.body.firstChild);
  }

  /* ------------------------------------------------------------------ */
  /* Thème                                                                */
  /* ------------------------------------------------------------------ */
  function syncThemeUi() {
    const light = root.dataset.theme === "light";
    const meta = document.querySelector('meta[name="theme-color"]');
    if (meta) meta.setAttribute("content", light ? "#f7f5fc" : "#08070f");
    document.querySelectorAll("[data-theme-toggle]").forEach((btn) => {
      const label = light ? btn.dataset.labelDark || "Passer au thème sombre" : btn.dataset.labelLight || "Passer au thème clair";
      btn.setAttribute("aria-label", label);
      btn.setAttribute("title", label);
      btn.setAttribute("aria-pressed", light ? "true" : "false");
    });
  }
  function setTheme(theme, persist) {
    root.dataset.theme = theme === "light" ? "light" : "dark";
    if (persist) {
      try { localStorage.setItem(THEME_KEY, root.dataset.theme); } catch (e) { /* stockage indisponible */ }
    }
    syncThemeUi();
  }
  function initTheme() {
    syncThemeUi();
    document.querySelectorAll("[data-theme-toggle]").forEach((btn) => {
      btn.addEventListener("click", () => {
        setTheme(root.dataset.theme === "light" ? "dark" : "light", true);
      });
    });
  }

  /* ------------------------------------------------------------------ */
  /* En-tête & menu mobile                                                */
  /* ------------------------------------------------------------------ */
  function initHeader() {
    const header = document.querySelector(".site-header");
    if (!header) return;
    const onScroll = () => header.classList.toggle("is-scrolled", window.scrollY > 10);
    onScroll();
    window.addEventListener("scroll", onScroll, { passive: true });

    const toggle = header.querySelector(".nav-toggle");
    if (!toggle) return;
    const close = () => {
      header.classList.remove("is-open");
      toggle.setAttribute("aria-expanded", "false");
      toggle.setAttribute("aria-label", toggle.dataset.labelOpen || "Ouvrir le menu");
    };
    const open = () => {
      header.classList.add("is-open");
      toggle.setAttribute("aria-expanded", "true");
      toggle.setAttribute("aria-label", toggle.dataset.labelClose || "Fermer le menu");
    };
    toggle.addEventListener("click", () => {
      if (header.classList.contains("is-open")) close(); else open();
    });
    header.querySelectorAll(".mobile-menu a").forEach((a) => a.addEventListener("click", close));
    document.addEventListener("click", (e) => {
      if (header.classList.contains("is-open") && !header.contains(e.target)) close();
    });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") close();
    });
    window.addEventListener("resize", () => { if (window.innerWidth > 1020) close(); });
  }

  /* ------------------------------------------------------------------ */
  /* Onglets de la visite guidée                                          */
  /* ------------------------------------------------------------------ */
  function initTabs() {
    document.querySelectorAll("[data-tabs]").forEach((wrap) => {
      const tabs = Array.from(wrap.querySelectorAll('[role="tab"]'));
      const panels = tabs.map((t) => document.getElementById(t.getAttribute("aria-controls"))).filter(Boolean);
      if (!tabs.length) return;
      const select = (tab, focus) => {
        tabs.forEach((t) => {
          const on = t === tab;
          t.setAttribute("aria-selected", on ? "true" : "false");
          t.tabIndex = on ? 0 : -1;
        });
        panels.forEach((p) => {
          const on = p.id === tab.getAttribute("aria-controls");
          p.classList.toggle("is-active", on);
          p.hidden = !on;
        });
        if (focus) tab.focus();
      };
      tabs.forEach((tab, i) => {
        tab.addEventListener("click", () => select(tab, false));
        tab.addEventListener("keydown", (e) => {
          const vertical = wrap.querySelector(".tour-tabs")?.getAttribute("aria-orientation") === "vertical";
          const nextKey = vertical ? "ArrowDown" : "ArrowRight";
          const prevKey = vertical ? "ArrowUp" : "ArrowLeft";
          let idx = -1;
          if (e.key === nextKey) idx = (i + 1) % tabs.length;
          else if (e.key === prevKey) idx = (i - 1 + tabs.length) % tabs.length;
          else if (e.key === "Home") idx = 0;
          else if (e.key === "End") idx = tabs.length - 1;
          if (idx >= 0) {
            e.preventDefault();
            select(tabs[idx], true);
          }
        });
      });
      const initial = tabs.find((t) => t.getAttribute("aria-selected") === "true") || tabs[0];
      select(initial, false);
    });
  }

  /* ------------------------------------------------------------------ */
  /* Révélation progressive au défilement                                 */
  /* ------------------------------------------------------------------ */
  function initReveal() {
    const els = Array.from(document.querySelectorAll(".reveal"));
    if (!els.length) return;
    if (reduceMotion || !("IntersectionObserver" in window)) {
      els.forEach((el) => el.classList.add("is-visible"));
      return;
    }
    const io = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (entry.isIntersecting) {
            entry.target.classList.add("is-visible");
            io.unobserve(entry.target);
          }
        });
      },
      { rootMargin: "0px 0px -8% 0px", threshold: 0.08 }
    );
    els.forEach((el) => io.observe(el));
  }

  /* ------------------------------------------------------------------ */
  /* Copie des blocs de code                                              */
  /* ------------------------------------------------------------------ */
  function copyText(text) {
    if (navigator.clipboard && window.isSecureContext) return navigator.clipboard.writeText(text);
    return new Promise((resolve, reject) => {
      try {
        const ta = document.createElement("textarea");
        ta.value = text;
        ta.setAttribute("readonly", "");
        ta.style.position = "fixed";
        ta.style.opacity = "0";
        document.body.appendChild(ta);
        ta.select();
        document.execCommand("copy");
        ta.remove();
        resolve();
      } catch (err) { reject(err); }
    });
  }
  function initCopyButtons() {
    document.querySelectorAll(".doc-code, .code-copy-wrap").forEach((box) => {
      const pre = box.querySelector("pre");
      if (!pre) return;
      const head = box.querySelector(".code-head");
      if (!head) return;
      let btn = head.querySelector(".copy-btn");
      if (!btn) {
        btn = document.createElement("button");
        btn.type = "button";
        btn.className = "copy-btn";
        btn.innerHTML = '<svg class="icon" aria-hidden="true"><use href="#i-copy"></use></svg><span>' + (isEn ? "Copy" : "Copier") + "</span>";
        head.appendChild(btn);
      }
      const label = btn.querySelector("span");
      btn.addEventListener("click", () => {
        const text = pre.innerText.replace(/\n$/, "");
        copyText(text).then(() => {
          btn.classList.add("is-copied");
          if (label) label.textContent = isEn ? "Copied!" : "Copié !";
          window.setTimeout(() => {
            btn.classList.remove("is-copied");
            if (label) label.textContent = isEn ? "Copy" : "Copier";
          }, 1800);
        }).catch(() => {});
      });
    });
  }

  /* ------------------------------------------------------------------ */
  /* Documentation : sommaire mobile, filtre, scrollspy, progression     */
  /* ------------------------------------------------------------------ */
  function initDocs() {
    const sidebar = document.querySelector(".docs-sidebar");
    const content = document.querySelector(".docs-content");
    if (!sidebar || !content) return;
    const backdrop = document.querySelector(".docs-backdrop");
    const openBtn = document.querySelector("[data-toc-toggle]");
    const closeBtn = sidebar.querySelector("[data-toc-close]");
    const setOpen = (open) => {
      sidebar.classList.toggle("is-open", open);
      if (backdrop) backdrop.classList.toggle("is-open", open);
      if (openBtn) openBtn.setAttribute("aria-expanded", open ? "true" : "false");
      document.body.style.overflow = open && window.innerWidth <= 1020 ? "hidden" : "";
    };
    if (openBtn) openBtn.addEventListener("click", () => setOpen(!sidebar.classList.contains("is-open")));
    if (closeBtn) closeBtn.addEventListener("click", () => setOpen(false));
    if (backdrop) backdrop.addEventListener("click", () => setOpen(false));
    sidebar.querySelectorAll("a").forEach((a) => a.addEventListener("click", () => setOpen(false)));

    // Filtre du sommaire
    const search = sidebar.querySelector("[data-toc-search]");
    if (search) {
      const links = Array.from(sidebar.querySelectorAll(".toc-link"));
      const groups = Array.from(sidebar.querySelectorAll(".toc-group"));
      search.addEventListener("input", () => {
        const q = search.value.trim().toLowerCase();
        let visibleTotal = 0;
        links.forEach((link) => {
          const match = !q || link.textContent.toLowerCase().includes(q);
          link.hidden = !match;
          if (match) visibleTotal += 1;
        });
        groups.forEach((group) => {
          const any = Array.from(group.querySelectorAll(".toc-link")).some((l) => !l.hidden);
          group.hidden = !any;
        });
        sidebar.classList.toggle("is-empty", visibleTotal === 0);
      });
    }

    // Scrollspy + barre de progression
    const sections = Array.from(content.querySelectorAll(".doc-section[id]"));
    const links = Array.from(sidebar.querySelectorAll('.toc-link[href^="#"]'));
    const byId = new Map(links.map((l) => [l.getAttribute("href").slice(1), l]));
    const progress = document.querySelector(".reading-progress i");
    let ticking = false;
    const update = () => {
      ticking = false;
      const doc = document.documentElement;
      const max = doc.scrollHeight - window.innerHeight;
      const pct = max > 0 ? Math.min(1, Math.max(0, window.scrollY / max)) : 0;
      if (progress) progress.style.transform = "scaleX(" + pct.toFixed(4) + ")";
      const marker = window.scrollY + 130;
      let current = sections[0];
      for (const s of sections) {
        if (s.offsetTop <= marker) current = s; else break;
      }
      // En bas de page, on garde la dernière section active.
      if (max > 0 && window.scrollY >= max - 2) current = sections[sections.length - 1];
      links.forEach((l) => l.classList.remove("is-active"));
      if (current) {
        const link = byId.get(current.id);
        if (link) link.classList.add("is-active");
      }
    };
    const onScroll = () => {
      if (!ticking) {
        ticking = true;
        window.requestAnimationFrame(update);
      }
    };
    window.addEventListener("scroll", onScroll, { passive: true });
    window.addEventListener("resize", onScroll);
    update();
  }

  /* ------------------------------------------------------------------ */
  /* Téléchargements : hydrate les liens depuis GitHub Releases           */
  /* ------------------------------------------------------------------ */
  function initDownloads() {
    const box = document.querySelector("[data-release]");
    if (!box) return;
    const repo = box.getAttribute("data-repo");
    if (!repo) return;
    // Les cartes de téléchargement vivent dans la même section que la barre de release.
    const scope = box.closest("section") || document;
    const apply = (release) => {
      if (!release || !release.tag_name) return;
      const assets = Array.isArray(release.assets) ? release.assets : [];
      box.classList.add("is-live");
      scope.querySelectorAll("[data-release-version]").forEach((el) => { el.textContent = release.tag_name; });
      scope.querySelectorAll("[data-release-date]").forEach((el) => {
        const d = new Date(release.published_at);
        if (!isNaN(d.getTime())) {
          el.textContent = new Intl.DateTimeFormat(isEn ? "en-GB" : "fr-FR", { day: "numeric", month: "long", year: "numeric" }).format(d);
        }
      });
      scope.querySelectorAll("[data-release-url]").forEach((a) => { a.href = release.html_url || a.href; });
      const pick = (test) => assets.find((a) => test(String(a.name || "").toLowerCase()));
      const mapping = {
        appimage: pick((n) => n.endsWith(".appimage")),
        deb: pick((n) => n.endsWith(".deb")),
        rpm: pick((n) => n.endsWith(".rpm")),
        tarball: pick((n) => n.endsWith(".tar.gz")),
        sums: pick((n) => n === "sha256sums.txt" || n.endsWith("sha256sums.txt")),
        arch: pick((n) => n.includes(".pkg.tar.zst")),
      };
      Object.keys(mapping).forEach((key) => {
        const asset = mapping[key];
        if (!asset || !asset.browser_download_url) return;
        scope.querySelectorAll('[data-asset="' + key + '"]').forEach((a) => {
          a.href = asset.browser_download_url;
          const size = Number(asset.size || 0);
          const sizeEl = a.querySelector("[data-asset-size]");
          if (sizeEl && size > 0) sizeEl.textContent = (size / (1024 * 1024)).toFixed(1).replace(".", isEn ? "." : ",") + " Mo";
        });
      });
      scope.querySelectorAll("[data-release-assets]").forEach((el) => {
        el.textContent = String(assets.length);
      });
    };
    fetch("https://api.github.com/repos/" + repo + "/releases/latest", { headers: { Accept: "application/vnd.github+json" } })
      .then((res) => (res.ok ? res.json() : null))
      .then((data) => { if (data) apply(data); })
      .catch(() => { /* le lien de repli vers GitHub Releases reste actif */ });
  }

  /* ------------------------------------------------------------------ */
  /* Lightbox des captures                                                */
  /* ------------------------------------------------------------------ */
  function initLightbox() {
    const zoomables = Array.from(document.querySelectorAll("img[data-zoom]"));
    if (!zoomables.length) return;
    let box = document.getElementById("lightbox");
    if (!box) {
      box = document.createElement("div");
      box.id = "lightbox";
      box.className = "lightbox";
      box.hidden = true;
      box.setAttribute("role", "dialog");
      box.setAttribute("aria-modal", "true");
      box.setAttribute("aria-label", isEn ? "Screenshot preview" : "Aperçu de la capture");
      box.innerHTML =
        '<div class="lightbox-inner">' +
        '<button type="button" class="lightbox-close" aria-label="' + (isEn ? "Close" : "Fermer") + '"><svg class="icon" aria-hidden="true"><use href="#i-x"></use></svg></button>' +
        '<img alt="">' +
        '<p class="lightbox-caption"></p>' +
        "</div>";
      document.body.appendChild(box);
    }
    const img = box.querySelector("img");
    const cap = box.querySelector(".lightbox-caption");
    const closeBtn = box.querySelector(".lightbox-close");
    let lastFocus = null;
    const close = () => {
      box.hidden = true;
      document.body.style.overflow = "";
      if (lastFocus && typeof lastFocus.focus === "function") lastFocus.focus();
    };
    const open = (target) => {
      lastFocus = target;
      img.src = target.currentSrc || target.src;
      img.alt = target.alt || "";
      cap.textContent = target.dataset.caption || target.alt || "";
      box.hidden = false;
      document.body.style.overflow = "hidden";
      closeBtn.focus();
    };
    zoomables.forEach((el) => {
      el.tabIndex = 0;
      el.setAttribute("role", "button");
      el.setAttribute("aria-label", (isEn ? "Enlarge screenshot: " : "Agrandir la capture : ") + (el.dataset.caption || el.alt || ""));
      el.addEventListener("click", () => open(el));
      el.addEventListener("keydown", (e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          open(el);
        }
      });
    });
    closeBtn.addEventListener("click", close);
    box.addEventListener("click", (e) => { if (e.target === box) close(); });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && !box.hidden) close();
    });
  }

  /* ------------------------------------------------------------------ */
  /* Divers                                                               */
  /* ------------------------------------------------------------------ */
  function initMisc() {
    document.querySelectorAll("[data-year]").forEach((el) => { el.textContent = String(new Date().getFullYear()); });
    // Ancres internes : saut instantané (fiable sur les longues pages), défilement doux uniquement pour les petits trajets.
    document.addEventListener("click", (e) => {
      const a = e.target && e.target.closest ? e.target.closest('a[href^="#"]') : null;
      if (!a || e.defaultPrevented || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
      const hash = a.getAttribute("href");
      if (!hash || hash === "#" || hash.length < 2) return;
      const target = document.getElementById(hash.slice(1));
      if (!target) return;
      e.preventDefault();
      const header = document.querySelector(".site-header");
      const offset = (header ? header.offsetHeight : 0) + 16;
      const top = Math.max(0, target.getBoundingClientRect().top + window.scrollY - offset);
      const distance = Math.abs(top - window.scrollY);
      window.scrollTo({ top, behavior: !reduceMotion && distance > 0 && distance < 1600 ? "smooth" : "auto" });
      if (history.pushState) history.pushState(null, "", hash); else location.hash = hash;
      target.setAttribute("tabindex", "-1");
      target.focus({ preventScroll: true });
    });
    // Fermer les autres FAQ ouvertes (comportement accordéon facultatif)
    const faqItems = Array.from(document.querySelectorAll(".faq-list .faq-item"));
    faqItems.forEach((item) => {
      item.addEventListener("toggle", () => {
        if (item.open) faqItems.forEach((other) => { if (other !== item) other.open = false; });
      });
    });
  }

  function init() {
    injectSprite();
    initTheme();
    initHeader();
    initTabs();
    initReveal();
    initCopyButtons();
    initDocs();
    initDownloads();
    initLightbox();
    initMisc();
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init);
  else init();
})();
