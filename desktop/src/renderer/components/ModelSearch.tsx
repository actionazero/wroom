import { Check, ChevronDown, Search } from "lucide-react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { t } from "@shared/i18n";
import { cx } from "../lib/ui";

export interface ModelSearchGroup {
  providerId: string;
  providerLabel: string;
  models: string[];
}

const SEP = "|||";

function encode(providerId: string, model: string): string {
  return `${providerId}${SEP}${model}`;
}

function decode(value: string): { providerId: string; model: string } | null {
  const i = value.indexOf(SEP);
  if (i < 0) return null;
  return { providerId: value.slice(0, i), model: value.slice(i + SEP.length) };
}

/** Searchable model picker across every enabled provider, rendered in a portal so it is never clipped. */
export function ModelSearchSelect({
  groups,
  value,
  onChange,
  label,
  autoLabel,
}: {
  groups: ModelSearchGroup[];
  value: string;
  onChange: (v: string) => void;
  label: string;
  autoLabel: string;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const btn = useRef<HTMLButtonElement | null>(null);
  const panel = useRef<HTMLDivElement | null>(null);
  const input = useRef<HTMLInputElement | null>(null);
  const [pos, setPos] = useState({ top: 0, left: 0, width: 380 });

  const selected = useMemo(() => {
    if (!value) return null;
    const dec = decode(value);
    if (!dec) return null;
    const g = groups.find((x) => x.providerId === dec.providerId);
    return { ...dec, label: g ? `${g.providerLabel} · ${dec.model}` : dec.model };
  }, [groups, value]);

  const filtered = useMemo(() => {
    const tokens = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
    return groups
      .map((g) => {
        const models = g.models.filter((m) => {
          if (!tokens.length) return true;
          const hay = `${g.providerLabel} ${m}`.toLowerCase();
          return tokens.every((tok) => hay.includes(tok));
        });
        return { ...g, models };
      })
      .filter((g) => g.models.length > 0);
  }, [groups, query]);

  const firstMatch = filtered[0]?.models[0];

  useLayoutEffect(() => {
    if (!open || !btn.current) return;
    const r = btn.current.getBoundingClientRect();
    const width = Math.min(400, Math.max(300, window.innerWidth - 16));
    const maxH = 360;
    const up = r.bottom + maxH + 12 > window.innerHeight && r.top - maxH - 12 > 0;
    const left = Math.max(8, Math.min(r.left, window.innerWidth - width - 8));
    const top = up ? Math.max(8, r.top - maxH - 6) : Math.min(window.innerHeight - maxH - 8, r.bottom + 6);
    setPos({ top, left, width });
  }, [open]);

  useEffect(() => {
    if (!open) return;
    setQuery("");
    const timer = setTimeout(() => input.current?.focus(), 20);
    const onDown = (e: MouseEvent) => {
      if (!panel.current?.contains(e.target as Node) && !btn.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
        btn.current?.focus();
      }
    };
    document.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey, true);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [open]);

  const pick = (v: string) => {
    onChange(v);
    setOpen(false);
    btn.current?.focus();
  };

  return (
    <>
      <button
        ref={btn}
        type="button"
        aria-label={label}
        aria-haspopup="listbox"
        aria-expanded={open}
        title={selected ? selected.label : autoLabel}
        onClick={() => setOpen((o) => !o)}
        className="inline-flex h-7 max-w-[250px] min-w-0 items-center gap-1.5 rounded-md border border-line-strong bg-surface px-2 text-xs text-ink hover:bg-ink/5 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
      >
        <Search className="size-3.5 shrink-0 text-ink-3" aria-hidden />
        <span className="min-w-0 flex-1 truncate text-left">{selected ? selected.label : autoLabel}</span>
        <ChevronDown className={cx("size-3.5 shrink-0 text-ink-3 transition-transform", open && "rotate-180")} aria-hidden />
      </button>
      {open &&
        createPortal(
          <div
            ref={panel}
            role="listbox"
            aria-label={label}
            className="glass-strong fixed z-[70] flex flex-col gap-1.5 rounded-md p-2 shadow-xl"
            style={{ top: pos.top, left: pos.left, width: pos.width }}
          >
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-ink-3" aria-hidden />
              <input
                ref={input}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    if (firstMatch) pick(encode(filtered[0].providerId, firstMatch));
                    else if (!query.trim()) pick("");
                  }
                }}
                placeholder={t("Rechercher un modèle…")}
                aria-label={t("Rechercher un modèle…")}
                className="h-8 w-full rounded-[9px] border border-line-strong bg-surface pl-8 pr-2 text-sm text-ink placeholder:text-ink-3 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
              />
            </div>
            <div className="scroll-area max-h-[290px] min-h-0 overflow-y-auto pr-0.5">
              {!query.trim() && (
                <button
                  type="button"
                  role="option"
                  aria-selected={value === ""}
                  onClick={() => pick("")}
                  className={cx("flex w-full items-center gap-2 rounded-[9px] px-2.5 py-1.5 text-left text-sm hover:bg-ink/5", value === "" ? "font-medium text-ink" : "text-ink-2")}
                >
                  <span className="min-w-0 flex-1 truncate">{autoLabel}</span>
                  {value === "" && <Check className="size-3.5 shrink-0 text-accent-ink" aria-hidden />}
                </button>
              )}
              {filtered.map((g) => (
                <div key={g.providerId} className="mt-1 first:mt-0">
                  <div className="px-2.5 pb-1 pt-1.5 text-[11px] font-semibold uppercase tracking-wide text-ink-3">
                    {g.providerLabel} · {g.models.length}
                  </div>
                  {g.models.map((m) => {
                    const v = encode(g.providerId, m);
                    const isSel = value === v;
                    return (
                      <button
                        key={v}
                        type="button"
                        role="option"
                        aria-selected={isSel}
                        onClick={() => pick(v)}
                        className={cx("flex w-full items-center gap-2 rounded-[9px] px-2.5 py-1.5 text-left text-sm hover:bg-ink/5", isSel ? "bg-accent-soft font-medium text-ink" : "text-ink")}
                      >
                        <span className="min-w-0 flex-1 truncate font-mono text-xs" title={`${g.providerLabel} · ${m}`}>{m}</span>
                        {isSel && <Check className="size-3.5 shrink-0 text-accent-ink" aria-hidden />}
                      </button>
                    );
                  })}
                </div>
              ))}
              {!!query.trim() && filtered.length === 0 && (
                <p className="px-2.5 py-4 text-center text-sm text-ink-3">{t("Aucun modèle trouvé.")}</p>
              )}
            </div>
            <div className="flex items-center justify-between gap-2 border-t border-line/60 px-1 pt-1.5 text-[11px] text-ink-3">
              <span>{t("Tapez pour filtrer par fournisseur ou modèle")}</span>
              <button type="button" className="font-medium text-ink-2 hover:text-ink" onClick={() => { setQuery(""); input.current?.focus(); }}>{t("Effacer")}</button>
            </div>
          </div>,
          document.body,
        )}
    </>
  );
}
