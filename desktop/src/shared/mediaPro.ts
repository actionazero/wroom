// Wroom 0.48 — Média pro : presets réseaux sociaux (image + vidéo) et mouvements d'animation.

export type SocialAspect = "1:1" | "16:9" | "9:16" | "1.91:1" | "2:3";

export interface SocialPreset {
  key: string;
  label: string;
  width: number;
  height: number;
  aspect: SocialAspect;
  /** Options vidéo appliquées au composeur quand le preset est choisi en mode vidéo. */
  videoAspect?: "16:9" | "9:16" | "1:1";
  videoResolution?: "480p" | "720p" | "1080p";
  videoDuration?: number;
}

export const SOCIAL_PRESETS: SocialPreset[] = [
  { key: "instagram_post", label: "Instagram Post", width: 1080, height: 1080, aspect: "1:1", videoAspect: "1:1", videoResolution: "1080p", videoDuration: 4 },
  { key: "instagram_story", label: "Instagram Story", width: 1080, height: 1920, aspect: "9:16", videoAspect: "9:16", videoResolution: "1080p", videoDuration: 6 },
  { key: "instagram_reel", label: "Instagram Reels", width: 1080, height: 1920, aspect: "9:16", videoAspect: "9:16", videoResolution: "1080p", videoDuration: 6 },
  { key: "tiktok", label: "TikTok", width: 1080, height: 1920, aspect: "9:16", videoAspect: "9:16", videoResolution: "1080p", videoDuration: 6 },
  { key: "youtube_thumb", label: "YouTube Miniature", width: 1280, height: 720, aspect: "16:9" },
  { key: "youtube_video", label: "YouTube Vidéo", width: 1920, height: 1080, aspect: "16:9", videoAspect: "16:9", videoResolution: "1080p", videoDuration: 8 },
  { key: "x_post", label: "X / Twitter", width: 1600, height: 900, aspect: "16:9", videoAspect: "16:9", videoResolution: "720p", videoDuration: 5 },
  { key: "facebook_post", label: "Facebook Post", width: 1200, height: 630, aspect: "1.91:1", videoAspect: "16:9", videoResolution: "720p", videoDuration: 5 },
  { key: "linkedin_post", label: "LinkedIn Post", width: 1200, height: 627, aspect: "1.91:1", videoAspect: "16:9", videoResolution: "720p", videoDuration: 5 },
  { key: "pinterest_pin", label: "Pinterest", width: 1000, height: 1500, aspect: "2:3", videoAspect: "9:16", videoResolution: "720p", videoDuration: 5 },
];

export function socialPreset(key: string | null | undefined): SocialPreset | undefined {
  return key ? SOCIAL_PRESETS.find((p) => p.key === key) : undefined;
}

export function socialPromptSuffix(preset: SocialPreset | undefined): string {
  if (!preset) return "";
  return `\n\nFormat ${preset.label} (${preset.width}×${preset.height}, ${preset.aspect}).`;
}

export interface MotionPreset {
  key: string;
  label: string;
  prompt: string;
}

export const MOTION_PRESETS: MotionPreset[] = [
  { key: "zoomIn", label: "Zoom avant", prompt: "Mouvement de caméra : zoom cinématographique lent vers l'avant, mise au point progressive sur le sujet" },
  { key: "pan", label: "Panoramique", prompt: "Mouvement de caméra : panoramique horizontal fluide pour révéler la scène, sans déformer le sujet" },
  { key: "orbit", label: "Orbite", prompt: "Mouvement de caméra : orbite légère autour du sujet, parallaxe naturelle, arrière-plan cohérent" },
  { key: "walk", label: "Avancée", prompt: "Mouvement de caméra : travelling avant doux vers le sujet, perspective naturelle" },
  { key: "hair", label: "Vent léger", prompt: "Mouvement : vent léger dans les cheveux et les vêtements, respiration naturelle du personnage" },
  { key: "rain", label: "Pluie", prompt: "Mouvement : pluie fine et reflets lumineux animés, ambiance cinématographique" },
  { key: "subtle", label: "Mouvement subtil", prompt: "Mouvement subtil et naturel : léger balancement, clignements, particules en suspension, caméra stable" },
  { key: "dance", label: "Danse / action", prompt: "Mouvement : le personnage effectue un geste fluide et expressif, énergie dynamique, cohérence des traits préservée" },
];

export function motionPreset(key: string | null | undefined): MotionPreset | undefined {
  return key ? MOTION_PRESETS.find((p) => p.key === key) : undefined;
}

export interface ConsistencyFields {
  description?: string;
  style?: string;
  negative?: string;
}

/** Prompt suffix keeping character and visual style consistent across shots. */
export function consistencySuffix(fields?: ConsistencyFields): string {
  const parts: string[] = [];
  if (fields?.description?.trim()) parts.push(`Personnage cohérent : ${fields.description.trim()}`);
  if (fields?.style?.trim()) parts.push(`Style cohérent : ${fields.style.trim()}`);
  if (fields?.negative?.trim()) parts.push(`À éviter : ${fields.negative.trim()}`);
  return parts.length ? `\n\n${parts.join(". ")}.` : "";
}
