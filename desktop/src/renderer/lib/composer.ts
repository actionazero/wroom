import { useSyncExternalStore } from "react";
import type { JobKind, JobMode, Site } from "@shared/types";

// Composer draft lives outside the Studio component so cards, library and lightbox can prefill it.

export interface RefView {
  id: string;
  url: string;
  name: string;
  width: number;
  height: number;
  mime?: string;
  durationMs?: number | null;
  /** Build 2.0 R82 — chat attachments may be documents (CSV/TXT/MD/JSON/PDF). */
  kind?: "image" | "video" | "document";
  bytes?: number;
  filename?: string | null;
}

/** R85 — the conversation a chat continues (an app handle; the account is the one that owns it). */
export interface DraftConversation {
  id: string;
  accountId: string;
  alias: string | null;
  /** Fournisseur/modèle utilisés pour cette conversation (mémorisés). */
  providerId?: string | null;
  model?: string | null;
}

export interface Draft {
  prompt: string;
  kind: JobKind | "agent";
  /** Mode Auto : le composeur choisit image, vidéo ou discussion selon la demande. */
  autoMode?: boolean;
  mode: JobMode;
  referenceMedia?: "image" | "video";
  /** R10 — 0–REF_MAX_PER_JOB reference images, in the order they were added. */
  references: RefView[];
  repeat: number;
  /** Options vidéo : durée (s), résolution, format. */
  videoDuration: number;
  videoResolution: string;
  videoAspect: string;
  accountPref: string;
  /** rev 6 — Nơi tạo (only for video). */
  site: Site;
  /** Build 2.0 — Hỏi đáp: attachments (kept apart from image/video references) and the conversation to continue. */
  chatFiles: RefView[];
  conversation: DraftConversation | null;
  /** Cohérence personnage/style : ajouté au prompt des générations image/vidéo. */
  character: string;
  style: string;
  /** Éléments à éviter (negative prompt) et profil personnage sélectionné (0.48). */
  negative?: string;
  characterId?: string;
  /** Preset réseau social actif (0.48), clé de SOCIAL_PRESETS. */
  socialPreset?: string;
  focusTick: number;
}

let draft: Draft = { prompt: "", kind: "image", autoMode: false, mode: "text", references: [], repeat: 1, videoDuration: 5, videoResolution: "720p", videoAspect: "16:9", accountPref: "auto", site: "muse", chatFiles: [], conversation: null, character: "", style: "", negative: "", characterId: "", socialPreset: "", focusTick: 0 };
const subs = new Set<() => void>();

export function getDraft(): Draft {
  return draft;
}
export function setDraft(patch: Partial<Draft>): void {
  draft = { ...draft, ...patch };
  if (patch.kind !== undefined && patch.autoMode === undefined) draft.autoMode = false;
  if (draft.kind !== "chat" && draft.kind !== "agent") draft.conversation = null; // a conversation belongs to Hỏi đáp/agent only
  if (draft.kind !== "video" || draft.site !== "muse") {
    draft.references = draft.references.filter((r) => !r.mime?.startsWith("video/"));
    draft.referenceMedia = "image";
  }
  for (const s of subs) s();
}
export function focusComposer(): void {
  setDraft({ focusTick: draft.focusTick + 1 });
}
function subscribeDraft(cb: () => void): () => void {
  subs.add(cb);
  return () => {
    subs.delete(cb);
  };
}
const getDraftSnapshot = (): Draft => draft;

export function useDraft(): Draft {
  return useSyncExternalStore(subscribeDraft, getDraftSnapshot);
}
