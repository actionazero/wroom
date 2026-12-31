// SubRip (.srt) parsing, serialization and editing helpers shared by the subtitle editor and tests.

export interface SrtCue {
  /** Stable local id for React keys / selection (not the on-disk index). */
  id: string;
  startMs: number;
  endMs: number;
  text: string;
}

export function formatSrtTime(ms: number): string {
  const total = Math.max(0, Math.round(ms));
  const h = Math.floor(total / 3_600_000);
  const m = Math.floor((total % 3_600_000) / 60_000);
  const s = Math.floor((total % 60_000) / 1000);
  const milli = total % 1000;
  const pad = (n: number, len = 2) => String(n).padStart(len, "0");
  return `${pad(h)}:${pad(m)}:${pad(s)},${pad(milli, 3)}`;
}

export function parseSrtTime(raw: string): number | null {
  const m = raw.trim().match(/^(?:(\d{1,3}):)?(\d{1,2}):(\d{1,2})(?:[,.](\d{1,3}))?$/);
  if (!m) return null;
  const h = Number(m[1] ?? 0);
  const min = Number(m[2]);
  const s = Number(m[3]);
  const ms = Number((m[4] ?? "0").padEnd(3, "0"));
  if (![h, min, s, ms].every(Number.isFinite)) return null;
  return ((h * 60 + min) * 60 + s) * 1000 + ms;
}

function cueId(index: number): string {
  return `cue_${Date.now().toString(36)}_${index}_${Math.random().toString(36).slice(2, 6)}`;
}

export function parseSrt(input: string): SrtCue[] {
  const text = input.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n").trim();
  if (!text) return [];
  const blocks = text.split(/\n{2,}/);
  const cues: SrtCue[] = [];
  for (const block of blocks) {
    const lines = block.split("\n");
    let timingIdx = lines.findIndex((l) => l.includes("-->"));
    if (timingIdx < 0) continue;
    // A numeric index line before the timing line is optional and ignored.
    const [left, right] = lines[timingIdx].split("-->");
    const startMs = parseSrtTime(left ?? "");
    const endMs = parseSrtTime((right ?? "").trim().split(/\s+/)[0] ?? "");
    if (startMs === null || endMs === null || !Number.isFinite(startMs) || !Number.isFinite(endMs)) continue;
    const body = lines.slice(timingIdx + 1).join("\n").trim();
    if (!body) continue;
    cues.push({
      id: cueId(cues.length),
      startMs: Math.max(0, startMs),
      endMs: Math.max(startMs + 100, endMs),
      text: body,
    });
  }
  return cues.sort((a, b) => a.startMs - b.startMs || a.endMs - b.endMs);
}

export function serializeSrt(cues: SrtCue[]): string {
  const sorted = [...cues].sort((a, b) => a.startMs - b.startMs || a.endMs - b.endMs);
  const out = sorted
    .map((cue, i) => {
      const start = Math.max(0, Math.min(cue.startMs, cue.endMs - 100));
      const end = Math.max(start + 100, cue.endMs);
      return `${i + 1}\n${formatSrtTime(start)} --> ${formatSrtTime(end)}\n${cue.text.trim()}`;
    })
    .join("\n\n");
  return out ? `${out}\n` : "";
}

export function activeCueAt(cues: SrtCue[], ms: number): SrtCue | null {
  return cues.find((c) => ms >= c.startMs && ms <= c.endMs) ?? null;
}

/** Adds a new cue at `atMs`, trying not to overlap the following cue. */
export function makeCue(cues: SrtCue[], atMs: number, durationMs = 2000): SrtCue {
  const start = Math.max(0, Math.round(atMs));
  const next = [...cues].sort((a, b) => a.startMs - b.startMs).find((c) => c.startMs > start);
  const maxEnd = next ? next.startMs : Number.POSITIVE_INFINITY;
  const end = Math.max(start + 100, Math.min(start + durationMs, maxEnd));
  return { id: cueId(cues.length + 1), startMs: start, endMs: end, text: "" };
}

/** Splits a cue at `atMs` into two consecutive cues; text words are distributed by time ratio. */
export function splitCue(cue: SrtCue, atMs: number): [SrtCue, SrtCue] | null {
  if (atMs <= cue.startMs + 100 || atMs >= cue.endMs - 100) return null;
  const words = cue.text.trim().split(/\s+/).filter(Boolean);
  const ratio = (atMs - cue.startMs) / (cue.endMs - cue.startMs);
  const cut = words.length > 1 ? Math.min(words.length - 1, Math.max(1, Math.round(words.length * ratio))) : words.length;
  const leftText = words.length ? words.slice(0, cut).join(" ") : "";
  const rightText = words.length > 1 ? words.slice(cut).join(" ") : leftText;
  return [
    { id: cueId(0), startMs: cue.startMs, endMs: Math.round(atMs), text: leftText },
    { id: cueId(1), startMs: Math.round(atMs), endMs: cue.endMs, text: rightText },
  ];
}
