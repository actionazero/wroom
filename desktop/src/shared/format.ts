import { getLocale } from "./i18n";

// Number/date/size formatting in the UI language.
// fr: 1 234 567 · 2 nov. 2026 · 1,5 Mo-like decimals    en: 1,234,567 · Nov 2, 2026 · 1.5
// all: 24-hour clock.

const MONTHS_EN = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MONTHS_FR = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];

const fr = () => getLocale() === "fr";
const groupSep = () => (fr() ? "\u202f" : ",");
const decimal = (s: string) => (fr() ? s.replace(".", ",") : s);

export function formatNumber(n: number): string {
  const s = Math.trunc(Math.abs(n)).toString().replace(/\B(?=(\d{3})+(?!\d))/g, groupSep());
  return (n < 0 ? "-" : "") + s;
}

/** One decimal place in the UI language: 1,5 (fr) / 1.5 (en). */
export function formatDecimal(n: number, digits = 1): string {
  return decimal(n.toFixed(digits));
}

const pad = (n: number) => String(n).padStart(2, "0");

export function formatDate(t: number): string {
  const d = new Date(t);
  if (fr()) return `${d.getDate()} ${MONTHS_FR[d.getMonth()]} ${d.getFullYear()}`;
  return `${MONTHS_EN[d.getMonth()]} ${d.getDate()}, ${d.getFullYear()}`;
}

/** Day and month only: 2 nov. (fr) / Nov 2 (en). */
export function formatDayMonth(t: number): string {
  const d = new Date(t);
  if (fr()) return `${d.getDate()} ${MONTHS_FR[d.getMonth()]}`;
  return `${MONTHS_EN[d.getMonth()]} ${d.getDate()}`;
}

export function formatTime(t: number): string {
  const d = new Date(t);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** “00:00 · 2 nov.” when `t` is not on the same day as `now`, else “15:40”. */
export function formatUntil(t: number, now: number): string {
  const a = new Date(t);
  const b = new Date(now);
  const same = a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
  return same ? formatTime(t) : `${formatTime(t)} · ${formatDayMonth(t)}`;
}

export function formatDateTime(t: number): string {
  return `${formatTime(t)} · ${formatDate(t)}`;
}

/** Elapsed: seconds up to 59 s, then m:ss. */
export function formatElapsed(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  if (s < 60) return `${s} s`;
  return `${Math.floor(s / 60)}:${pad(s % 60)}`;
}

export function formatBytes(b: number): string {
  if (b < 1024) return `${b} B`;
  if (b < 1024 ** 2) return `${(b / 1024).toFixed(0)} KB`;
  if (b < 1024 ** 3) return `${decimal((b / 1024 ** 2).toFixed(1))} MB`;
  return `${decimal((b / 1024 ** 3).toFixed(1))} GB`;
}

export function dayKey(t: number): string {
  const d = new Date(t);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** Proxy latency: "850 ms" / "1,3 s". */
export function formatLatency(ms: number | null | undefined): string {
  if (!ms) return "—";
  return ms < 1000 ? `${Math.round(ms)} ms` : `${decimal((ms / 1000).toFixed(1))} s`;
}
