import type { Locale, Shot } from "./types";

/** Screenshot manifest (empty: the former captures showed the previous brand). */
export const SHOTS: Shot[] = [];

export function shot(id: string, locale: Locale): Shot | undefined {
  return SHOTS.find((s) => s.id === id && s.locale === locale) ?? SHOTS.find((s) => s.id === id && s.locale === "en");
}
