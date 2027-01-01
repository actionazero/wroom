import { ArrowUp, BookMarked, Bot, Clapperboard, Clock, Columns2, FileText, Image as ImageIcon, ImagePlus, Layers, Loader2, MessageSquare, Monitor, Palette, Paperclip, RectangleHorizontal, Save, Sparkles, Star, Trash2, Users, Video, Wand2, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { hasWorkingAccount } from "@shared/capabilities";
import { CHAT_ATTACH_FILE_MAX, CHAT_ATTACH_MAX, CHAT_ATTACH_TOTAL_MAX, CHAT_PROMPT_MAX, validateChatPrompt } from "@shared/chat";
import { PROMPT_COUNTER_FROM, PROMPT_MAX, REF_MAX_PER_JOB, REF_SOFT_MAX, REPEAT_MAX } from "@shared/constants";
import { SHARED_CONTEXT_NOTE } from "@shared/execution";
import { SOCIAL_PRESETS, socialPreset, socialPromptSuffix, consistencySuffix as buildConsistencySuffix } from "@shared/mediaPro";
import { formatBytes, formatNumber } from "@shared/format";
import { acceptsWork } from "@shared/accountMachine";
import { capKey } from "@shared/scheduler";
import type { CapabilityKey, CharacterProfile, JobKind, JobMode, PromptPreset, Site } from "@shared/types";
import { validatePrompt } from "@shared/validate";
import { Avatar } from "../components/Avatar";
import { ModelSearchSelect } from "../components/ModelSearch";
import { Dialog, Menu } from "../components/Overlay";
import { Button, IconButton, Pill } from "../components/ui";
import { call } from "../lib/api";
import { focusComposer, getDraft, setDraft, useDraft, type Draft, type RefView } from "../lib/composer";
import { sendAgentPrompt } from "../lib/agentBridge";
import { navigate } from "../lib/router";
import { pushToast, setState, useUi } from "../lib/store";
import { CONVERSATION_BUSY } from "./ChatResult";
import { cx, museAccountLine, uid } from "../lib/ui";
import { t } from "@shared/i18n";

// S02-composer (screens §4): pill composer, Enter sends, Shift+Enter newline, Ctrl+V pastes an image, drop anywhere in Studio.
// Build 2.0 S02c — “Hỏi đáp”: prompt sent verbatim (≤ 32.000), up to 10 files (documents, images, MP4), optional conversation.

/** Chat counter appears early: a 32.000-character prompt is long enough that the limit matters well before it. */
const CHAT_COUNTER_FROM = 1_000;
const CHAT_ACCEPT = ".csv,.txt,.md,.json,.pdf,image/png,image/jpeg,image/webp,video/mp4,text/csv,text/plain,text/markdown,application/json,application/pdf";

function readDataUrl(file: File): Promise<string> {
  return new Promise<string>((res, rej) => {
    const r = new FileReader();
    r.onload = () => res(String(r.result));
    r.onerror = () => rej(r.error);
    r.readAsDataURL(file);
  });
}

export async function attachFile(file: File): Promise<RefView | null> {
  const p = window.muse?.pathForFile(file);
  try {
    if (p) return await call<RefView>("reference.addPath", { filePath: p });
    if (file.size > 20 * 1024 * 1024) {
      pushToast({ tone: "danger", title: t("Tệp tham chiếu lớn hơn 20 MB") });
      return null;
    }
    return await call<RefView>("reference.addBytes", { data: await readDataUrl(file), name: file.name || t("Ảnh dán") });
  } catch {
    return null;
  }
}

/** R82 — a chat attachment: the main process sniffs the bytes and keeps documents by their (sanitized) name. */
export async function attachChatFile(file: File): Promise<RefView | null> {
  if (file.size > CHAT_ATTACH_FILE_MAX) {
    pushToast({ tone: "danger", title: t("“{name}” lớn hơn 20 MB", { name: file.name }) });
    return null;
  }
  const p = window.muse?.pathForFile(file);
  try {
    if (p) return await call<RefView>("chat.attachPath", { filePath: p }, { quiet: true });
    return await call<RefView>("chat.attachBytes", { data: await readDataUrl(file), name: file.name || t("Tệp dán") }, { quiet: true });
  } catch (e) {
    // AC-VIEW-05: several files dropped at once — each refused one is named on its own; the others still attach.
    pushToast({ tone: "danger", title: t("Không đính kèm được “{name}”", { name: file.name || t("Tệp dán") }), body: e instanceof Error ? e.message : undefined }, 8000);
    return null;
  }
}

/** Adds a picked file to the chat draft, enforcing R82 limits (count, total size, no duplicates). */
export function addChatFile(ref: RefView): void {
  const d = getDraft();
  if (d.chatFiles.some((r) => r.id === ref.id)) return;
  if (d.chatFiles.length >= CHAT_ATTACH_MAX) {
    pushToast({ tone: "info", title: t("Tối đa {CHAT_ATTACH_MAX} tệp cho một câu hỏi", { CHAT_ATTACH_MAX }) }, 3500);
    return;
  }
  const total = d.chatFiles.reduce((s, r) => s + (r.bytes ?? 0), 0) + (ref.bytes ?? 0);
  if (total > CHAT_ATTACH_TOTAL_MAX) {
    pushToast({ tone: "info", title: t("Tổng tệp đính kèm vượt 50 MB") }, 3500);
    return;
  }
  setDraft({ chatFiles: [...d.chatFiles, ref] });
}

function foldAutoText(input: string): string {
  return input
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, " ")
    .trim();
}

/** Mode Auto : déduit le type de demande (discussion, image ou vidéo) depuis le prompt et les pièces jointes. */
export function detectAutoKind(prompt: string, files: RefView[]): "chat" | "image" | "video" {
  const p = foldAutoText(prompt);
  const hasMedia = files.some((f) => f.mime?.startsWith("image/") || f.mime?.startsWith("video/"));
  const creation = /(genere|generer|cree|creer|fais|faire|dessine|dessiner|peins|peindre|anime|animer|transforme|illustre|represente|montre|imagine)/.test(p);
  const question = /(^|\s)(explique|analys|decris|resume|combien|pourquoi|comment|quand|qui|ou|quel|quelle|qu est|est ce|traduis|compare|difference|liste|donne moi|dis moi|peux tu me dire|sais tu)/.test(p) || p.endsWith("?");
  if (question && !hasMedia && !creation) return "chat";
  if (/(video|anime|animer|animation|film|clip|reel|storyboard|mouvement|bouge|sous titre)/.test(p)) return "video";
  if (/(image|photo|illustration|dessin|logo|affiche|portrait|paysage|wallpaper|icone|avatar|banniere|miniature|peinture)/.test(p)) return "image";
  if (hasMedia) {
    if (/(modifie|modifier|retouche|change|changer|edite|variation)/.test(p)) return "image";
  }
  return "chat";
}

export function useAttach() {
  return async (file: File) => {
    if (getDraft().kind === "agent") return;
    if (getDraft().autoMode || getDraft().kind === "chat") {
      const ref = await attachChatFile(file);
      if (ref) addChatFile(ref);
      return;
    }
    const ref = await attachFile(file);
    if (!ref) return;
    const d = getDraft();
    if (d.references.some((r) => r.id === ref.id)) return; // the same picture twice
    if (d.references.length >= REF_MAX_PER_JOB) {
      pushToast({ tone: "info", title: t("Tối đa {REF_MAX_PER_JOB} ảnh tham chiếu cho một lượt", { REF_MAX_PER_JOB }) }, 3500);
      return;
    }
    if (d.mode === "text") pushToast({ tone: "info", title: t("Đã chuyển sang “Từ ảnh”"), body: t("Ảnh sẽ dùng làm tham chiếu cho lượt tiếp theo.") }, 3500);
    if (d.references.length === REF_SOFT_MAX) pushToast({ tone: "info", title: t("Trên {REF_SOFT_MAX} ảnh, Muse có thể bỏ sót ảnh", { REF_SOFT_MAX }), body: t("Thử thật: 10 ảnh vẫn đủ; 15 ảnh Muse chuyển sang ghép phẳng, không có tiếng.") }, 5000);
    const video = ref.mime === "video/mp4";
    setDraft({ references: [...d.references, ref], mode: "reference", ...(video ? { kind: "video", site: "muse", referenceMedia: "video" } : {}) });
  };
}

function ChatFileChip({ file, index, onRemove }: { file: RefView; index: number; onRemove: () => void }) {
  const name = file.filename ?? file.name;
  const media = file.mime?.startsWith("image/");
  return (
    <div className="relative flex h-14 max-w-[240px] items-center gap-2 rounded-[12px] bg-surface/70 py-1.5 pl-1.5 pr-8 ring-1 ring-line">
      {media ? (
        <img src={file.url} alt="" className="size-11 shrink-0 rounded-[9px] object-cover" />
      ) : (
        <span className="flex size-11 shrink-0 items-center justify-center rounded-[9px] bg-ink/5 text-ink-2">{file.mime === "video/mp4" ? <Video className="size-5" aria-hidden /> : <FileText className="size-5" aria-hidden />}</span>
      )}
      <span className="min-w-0">
        <span className="block truncate text-sm font-medium text-ink" title={name}>
          {name}
        </span>
        {file.bytes ? <span className="block font-mono text-xs text-ink-2">{formatBytes(file.bytes)}</span> : null}
      </span>
      <button type="button" aria-label={t("Bỏ tệp {index}: {name}", { index: index + 1, name })} title={t("Bỏ tệp")} onClick={onRemove} className="absolute right-1.5 top-1.5 flex size-6 items-center justify-center rounded-full text-ink-2 hover:bg-ink/8 hover:text-ink">
        <X className="size-3.5" />
      </button>
    </div>
  );
}

export function Composer({ centered = false }: { centered?: boolean }) {
  const d = useDraft();
  const caps = useUi((s) => s.snap?.capabilities);
  const providers = useUi((s) => s.snap?.providers) ?? [];
  const [sending, setSending] = useState(false);
  const [lastSent, setLastSent] = useState<string | null>(null);
  const [showConsistency, setShowConsistency] = useState(false);
  const [characters, setCharacters] = useState<CharacterProfile[]>([]);
  const [profileOpen, setProfileOpen] = useState(false);
  const [profileBusy, setProfileBusy] = useState(false);
  const [editingProfileId, setEditingProfileId] = useState("");
  const [profileName, setProfileName] = useState("");
  const [profileDescription, setProfileDescription] = useState("");
  const [profileStyle, setProfileStyle] = useState("");
  const [profileNegative, setProfileNegative] = useState("");
  const [profileRef, setProfileRef] = useState("");
  const [profileAssets, setProfileAssets] = useState<{ id: string; prompt: string }[]>([]);
  const [promptLibOpen, setPromptLibOpen] = useState(false);
  const [promptPresets, setPromptPresets] = useState<PromptPreset[]>([]);
  const [promptSearch, setPromptSearch] = useState("");
  const [promptKindFilter, setPromptKindFilter] = useState<"all" | "image" | "video">("all");
  const [promptFavOnly, setPromptFavOnly] = useState(false);
  const [savePromptTitle, setSavePromptTitle] = useState("");
  const [savePromptTags, setSavePromptTags] = useState("");
  const [promptBusy, setPromptBusy] = useState(false);
  const [chatModelChoice, setChatModelChoice] = useState(() => {
    try {
      return localStorage.getItem("wroom.chatModel") || "";
    } catch {
      return "";
    }
  });
  const [storyOpen, setStoryOpen] = useState(false);
  const [storyIdea, setStoryIdea] = useState("");
  const [storyScenes, setStoryScenes] = useState(3);
  const [storyPlan, setStoryPlan] = useState<{ scenes: { index: number; title: string; prompt: string; durationS?: number; transition?: string }[]; summary?: string } | null>(null);
  const [storyBusy, setStoryBusy] = useState(false);
  const [compareOpen, setCompareOpen] = useState(false);
  const [compareA, setCompareA] = useState("");
  const [compareB, setCompareB] = useState("");
  const [compareBusy, setCompareBusy] = useState(false);
  const [storyUseModel, setStoryUseModel] = useState(false);
  const [storyJobs, setStoryJobs] = useState<{ jobId: string; status: string; assetId?: string; error?: string }[]>([]);
  const [storyAutoAssemble, setStoryAutoAssemble] = useState(true);
  const [storyTransition, setStoryTransition] = useState("fade");
  const [storyTransitionS, setStoryTransitionS] = useState("0.5");
  const [storyAudio, setStoryAudio] = useState("");
  const [storyTimelineAssetId, setStoryTimelineAssetId] = useState("");
  const [storyAssembling, setStoryAssembling] = useState(false);
  const storyJobsRef = useRef(storyJobs);
  storyJobsRef.current = storyJobs;
  const storyPlanRef = useRef(storyPlan);
  storyPlanRef.current = storyPlan;
  const storyVideoDurationRef = useRef(d.videoDuration);
  storyVideoDurationRef.current = d.videoDuration;
  const storyOptsRef = useRef({ auto: storyAutoAssemble, transition: storyTransition, transitionS: storyTransitionS, audio: storyAudio, assembling: false, timelineAssetId: "" });
  storyOptsRef.current.auto = storyAutoAssemble;
  storyOptsRef.current.transition = storyTransition;
  storyOptsRef.current.transitionS = storyTransitionS;
  storyOptsRef.current.audio = storyAudio;
  storyOptsRef.current.timelineAssetId = storyTimelineAssetId;
  const ta = useRef<HTMLTextAreaElement | null>(null);
  const fileInput = useRef<HTMLInputElement | null>(null);
  const root = useRef<HTMLDivElement | null>(null);
  const attach = useAttach();
  const snapCharacters = useUi((s) => s.snap?.characters);
  const snapPromptPresets = useUi((s) => s.snap?.promptPresets);
  useEffect(() => {
    let live = true;
    void call<{ items: PromptPreset[] }>("promptPreset.list", {}, { quiet: true }).then(
      (r) => { if (live) setPromptPresets(r?.items ?? []); },
      () => undefined,
    );
    return () => { live = false; };
  }, [snapPromptPresets]);
  useEffect(() => {
    let live = true;
    void call<{ items: CharacterProfile[] }>("character.list", {}, { quiet: true }).then(
      (r) => { if (live) setCharacters(r?.items ?? []); },
      () => undefined,
    );
    return () => { live = false; };
  }, [snapCharacters]);
  useEffect(() => {
    if (!profileOpen) return;
    let live = true;
    void call<{ items: { id: string; prompt: string; missing?: boolean }[] }>("library.query", { kind: "image", limit: 30 }, { quiet: true }).then(
      (r) => { if (live) setProfileAssets((r?.items ?? []).filter((a) => !a.missing).map((a) => ({ id: a.id, prompt: a.prompt }))); },
      () => undefined,
    );
    return () => { live = false; };
  }, [profileOpen]);
  const auto = !!d.autoMode;
  const chat = !auto && d.kind === "chat";
  const agent = !auto && d.kind === "agent";
  const textual = chat || agent || auto;

  // Toasts stack above the composer instead of over its send button (Chrome.tsx reads --composer-clear).
  useEffect(() => {
    const el = root.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const set = () => {
      const r = el.getBoundingClientRect();
      const under = r.right > window.innerWidth - 380; // a toast is 360 px wide, 20 px from the right edge
      document.documentElement.style.setProperty("--composer-clear", `${under ? Math.max(0, window.innerHeight - r.top) : 0}px`);
    };
    const ro = new ResizeObserver(set);
    ro.observe(el);
    window.addEventListener("resize", set);
    set();
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", set);
      document.documentElement.style.removeProperty("--composer-clear");
    };
  }, [centered]);
  const editVideo = !textual && (d.referenceMedia === "video" || d.references.some((r) => r.mime === "video/mp4"));
  // rev 6: Nơi tạo exists only for video; an image (and a chat) is always made on Muse.
  const site: Site = "muse";
  const key = capKey(d.kind === "agent" || auto ? "chat" : d.kind, d.mode, site);
  const supported = agent || auto ? true : caps ? caps[key] : true;
  const ready = providers.some((p) => p.enabled && p.state !== "error");
  const conv = chat ? d.conversation : null;
  const convBusy = useUi((s) => !!conv && !!s.snap?.busyConversations?.[conv.id]);
  const chatModelGroups = useMemo(
    () =>
      providers
        .filter((p) => p.enabled && !!p.chatModel)
        .map((p) => {
          const configured = p.chatModel ? [p.chatModel] : [];
          const detected = (p.availableModels ?? []).filter((m) => !configured.includes(m)).sort((a, b) => a.localeCompare(b));
          return { provider: p, models: [...configured, ...detected] };
        })
        .filter((g) => g.models.length > 0),
    [providers],
  );
  const chatChoice = useMemo(() => {
    const sep = chatModelChoice.indexOf("|||");
    if (sep < 0) return null;
    const providerId = chatModelChoice.slice(0, sep);
    const model = chatModelChoice.slice(sep + 3);
    const group = chatModelGroups.find((g) => g.provider.id === providerId);
    if (!group || !group.models.includes(model)) return null;
    return { providerId, model };
  }, [chatModelChoice, chatModelGroups]);
  const convChoice = conv?.providerId && conv?.model ? { providerId: conv.providerId, model: conv.model } : null;
  const effChatChoice = chat || auto ? (convChoice ?? chatChoice) : chatChoice;
  const changeChatModel = (v: string) => {
    setChatModelChoice(v);
    try {
      localStorage.setItem("wroom.chatModel", v);
    } catch {
      /* stockage local indisponible */
    }
    const sep = v.indexOf("|||");
    if (sep >= 0 && conv) {
      setDraft({
        conversation: { ...conv, providerId: v.slice(0, sep), model: v.slice(sep + 3) },
      });
    }
  };
  const modelGroups = useMemo(
    () => chatModelGroups.map((g) => ({ providerId: g.provider.id, providerLabel: g.provider.label, models: g.models })),
    [chatModelGroups],
  );
  const allChoices = useMemo(() => {
    const out: string[] = [];
    for (const g of chatModelGroups) for (const m of g.models) out.push(`${g.provider.id}|||${m}`);
    return out;
  }, [chatModelGroups]);
  const parseChoice = (v: string) => {
    const sep = v.indexOf("|||");
    if (sep < 0) return null;
    return { providerId: v.slice(0, sep), model: v.slice(sep + 3) };
  };
  const openCompare = () => {
    const current = effChatChoice ? `${effChatChoice.providerId}|||${effChatChoice.model}` : (allChoices[0] ?? "");
    const other = allChoices.find((c) => c !== current) ?? current;
    setCompareA(current);
    setCompareB(other);
    setCompareOpen(true);
  };
  const launchCompare = async () => {
    const a = parseChoice(compareA);
    const b = parseChoice(compareB);
    if (!a || !b || !check.ok || !d.prompt.trim() || compareBusy) return;
    setCompareBusy(true);
    try {
      const r = await call<{ comparisonId: string; a: string; b: string }>("chat.compare", {
        prompt: d.prompt,
        referenceIds: d.chatFiles.map((x) => x.id),
        accountPref: d.accountPref,
        clientRequestId: uid(),
        providerIdA: a.providerId,
        modelA: a.model,
        providerIdB: b.providerId,
        modelB: b.model,
      });
      setState({ compare: { a: r.a, b: r.b, modelA: a.model, modelB: b.model, prompt: d.prompt } });
      setCompareOpen(false);
      setDraft({ prompt: "", chatFiles: [] });
      pushToast({ tone: "ok", title: t("Comparaison lancée sur deux modèles") }, 3000);
    } catch {
      /* toast shown */
    } finally {
      setCompareBusy(false);
    }
  };

  useEffect(() => {
    ta.current?.focus();
  }, [d.focusTick]);

  // Auto-grow 1–8 lines.
  useEffect(() => {
    const el = ta.current;
    if (!el) return;
    el.style.height = "auto";
    const line = 22;
    el.style.height = `${Math.min(el.scrollHeight, line * 8 + 8)}px`;
  }, [d.prompt]);

  const check = textual ? validateChatPrompt(d.prompt) : validatePrompt(d.prompt);
  const blockReason = useMemo(() => {
    if (!d.prompt.trim()) return auto ? t("Décrivez ce que vous voulez créer…") : agent ? t("Décrivez votre objectif…") : chat ? t("Nhập câu hỏi trước khi gửi") : t("Nhập mô tả trước khi gửi");
    if (!check.ok) return t("reason" in check ? check.reason : check.error);
    if (!supported) return chat ? t("Hỏi đáp chưa được kiểm trên phiên bản Muse hiện tại") : t("Chưa hỗ trợ trên phiên bản Muse hiện tại");
    if (auto) return null;
    if (agent) return null;
    if (d.mode === "reference" && !d.references.length) return editVideo ? t("Thêm video MP4") : t("Thêm ảnh tham chiếu");
    if (editVideo && !d.references.some((r) => r.mime === "video/mp4")) return t("Thêm video MP4");
    return null;
  }, [d.prompt, d.mode, d.references, supported, check, site, editVideo, chat, agent, auto]);

  const consistencySuffix = (): string => buildConsistencySuffix({ description: d.character, style: d.style, negative: d.negative });
  const activeSocial = socialPreset(d.socialPreset);
  const mediaSuffix = (): string => consistencySuffix() + (d.kind === "image" || d.kind === "video" || d.autoMode ? socialPromptSuffix(activeSocial) : "");
  const applySocialPreset = (key: string) => {
    const p = socialPreset(key);
    const patch: Partial<Draft> = { socialPreset: key };
    if (p && d.kind === "video") {
      if (p.videoAspect) patch.videoAspect = p.videoAspect;
      if (p.videoResolution) patch.videoResolution = p.videoResolution;
      if (p.videoDuration) patch.videoDuration = p.videoDuration;
    }
    setDraft(patch);
  };
  const openProfileDialog = (profile?: CharacterProfile) => {
    setEditingProfileId(profile?.id ?? "");
    setProfileName(profile?.name ?? "");
    setProfileDescription(profile?.description ?? d.character ?? "");
    setProfileStyle(profile?.style ?? d.style ?? "");
    setProfileNegative(profile?.negative ?? d.negative ?? "");
    setProfileRef(profile?.referenceAssetId ?? "");
    setProfileOpen(true);
  };
  const applyCharacterProfile = async (id: string) => {
    if (!id) {
      setDraft({ characterId: "", character: "", style: "", negative: "" });
      return;
    }
    const profile = characters.find((c) => c.id === id);
    if (!profile) return;
    setDraft({ characterId: profile.id, character: profile.description, style: profile.style, negative: profile.negative });
    if (profile.referenceAssetId) {
      const ref = await call<RefView>("reference.fromAsset", { assetId: profile.referenceAssetId }, { quiet: true }).catch(() => null);
      if (ref) setDraft({ references: [ref], mode: "reference", referenceMedia: "image" });
    }
    pushToast({ tone: "ok", title: t("Personnage appliqué : {name}", { name: profile.name }) }, 2500);
  };
  const saveCharacterProfile = async () => {
    if (profileBusy) return;
    setProfileBusy(true);
    try {
      const r = await call<{ character?: CharacterProfile; items?: CharacterProfile[] }>("character.save", {
        id: editingProfileId || undefined,
        name: profileName.trim(),
        description: profileDescription.trim(),
        style: profileStyle.trim(),
        negative: profileNegative.trim(),
        referenceAssetId: profileRef || undefined,
      });
      setCharacters(r?.items ?? []);
      if (r?.character) {
        setDraft({
          characterId: r.character.id,
          character: r.character.description,
          style: r.character.style,
          negative: r.character.negative,
        });
      }
      setProfileOpen(false);
      pushToast({ tone: "ok", title: t("Profil personnage enregistré") }, 3000);
    } catch {
      /* toast */
    } finally {
      setProfileBusy(false);
    }
  };
  const deleteCharacterProfile = async (id: string) => {
    try {
      const r = await call<{ items?: CharacterProfile[] }>("character.delete", { id });
      setCharacters(r?.items ?? []);
      if (d.characterId === id) setDraft({ characterId: "", character: "", style: "", negative: "" });
      pushToast({ tone: "ok", title: t("Profil personnage supprimé") }, 2500);
    } catch {
      /* toast */
    }
  };
  const filteredPromptPresets = useMemo(() => {
    const q = promptSearch.trim().toLowerCase();
    return promptPresets
      .filter((p) => (promptKindFilter === "all" || p.kind === promptKindFilter || p.kind === "any") && (!promptFavOnly || p.favorite) && (!q || `${p.title} ${p.prompt} ${p.tags}`.toLowerCase().includes(q)))
      .sort((a, b) => Number(b.favorite) - Number(a.favorite) || b.updatedAt - a.updatedAt);
  }, [promptPresets, promptSearch, promptKindFilter, promptFavOnly]);
  const saveCurrentPrompt = async () => {
    if (promptBusy || !savePromptTitle.trim() || !d.prompt.trim()) return;
    setPromptBusy(true);
    try {
      const r = await call<{ items?: PromptPreset[] }>("promptPreset.save", {
        title: savePromptTitle.trim(),
        prompt: d.prompt.trim(),
        kind: d.kind === "video" ? "video" : "image",
        tags: savePromptTags.trim(),
      });
      setPromptPresets(r?.items ?? []);
      setSavePromptTitle("");
      setSavePromptTags("");
      pushToast({ tone: "ok", title: t("Prompt enregistré") }, 2500);
    } catch {
      /* toast */
    } finally {
      setPromptBusy(false);
    }
  };
  const usePromptPreset = (p: PromptPreset) => {
    const kind: JobKind = p.kind === "video" ? "video" : p.kind === "image" ? "image" : (d.kind === "chat" || d.kind === "agent" ? "image" : d.kind);
    setDraft({ prompt: p.prompt, kind, autoMode: false, mode: "text", references: [] });
    setPromptLibOpen(false);
    focusComposer();
    pushToast({ tone: "ok", title: t("Prompt chargé : {title}", { title: p.title }) }, 2500);
  };
  const togglePromptFavorite = async (p: PromptPreset) => {
    try {
      const r = await call<{ items?: PromptPreset[] }>("promptPreset.favorite", { id: p.id, value: !p.favorite });
      setPromptPresets(r?.items ?? []);
    } catch {
      /* toast */
    }
  };
  const deletePromptPreset = async (id: string) => {
    try {
      const r = await call<{ items?: PromptPreset[] }>("promptPreset.delete", { id });
      setPromptPresets(r?.items ?? []);
      pushToast({ tone: "ok", title: t("Prompt supprimé") }, 2500);
    } catch {
      /* toast */
    }
  };
  useEffect(() => {
    if (!storyJobs.length) return;
    let cancelled = false;
    const tick = async () => {
      const cur = storyJobsRef.current;
      if (!cur.length) return;
      const next = [...cur];
      let changed = false;
      for (let i = 0; i < next.length; i++) {
        const j = next[i];
        if (["completed", "failed", "cancelled"].includes(j.status)) continue;
        try {
          const r = await call<{ job?: { state?: string; errorMessage?: string | null }; assets?: { id: string }[] }>("job.get", { jobId: j.jobId }, { quiet: true });
          const st = r.job?.state ?? j.status;
          const assetId = r.assets?.[0]?.id ?? j.assetId;
          if (st !== j.status || assetId !== j.assetId) {
            next[i] = { ...j, status: st, assetId, error: r.job?.errorMessage ?? j.error };
            changed = true;
          }
        } catch {
          /* job introuvable/transitoire */
        }
      }
      if (changed && !cancelled) {
        storyJobsRef.current = next;
        setStoryJobs(next);
      }
      const allDone = next.length > 0 && next.every((j) => ["completed", "failed", "cancelled"].includes(j.status));
      const allOk = next.length > 0 && next.every((j) => j.status === "completed" && j.assetId);
      const opts = storyOptsRef.current;
      if (allDone && allOk && opts.auto && !opts.assembling && !opts.timelineAssetId) {
        opts.assembling = true;
        if (!cancelled) setStoryAssembling(true);
        try {
          const plan = storyPlanRef.current;
          const segments = next.map((j, i) => ({
            assetId: j.assetId,
            startS: 0,
            endS: plan?.scenes?.[i]?.durationS ?? storyVideoDurationRef.current ?? 5,
          }));
          const paths = opts.audio.split(/[\n,]/).map((x) => x.trim()).filter(Boolean);
          const r = await call<{ asset: { id: string } }>("video.timeline", {
            segments,
            transition: opts.transition,
            transitionS: Number(opts.transitionS) || 0.5,
            audioPaths: paths.length ? paths : undefined,
          });
          if (!cancelled) {
            setStoryTimelineAssetId(r.asset.id);
            opts.timelineAssetId = r.asset.id;
            pushToast({ tone: "ok", title: t("Film assemblé automatiquement dans la Bibliothèque") }, 5000);
          }
        } catch (e) {
          if (!cancelled) pushToast({ tone: "danger", title: (e as Error).message }, 6000);
        } finally {
          opts.assembling = false;
          if (!cancelled) setStoryAssembling(false);
        }
      }
    };
    void tick();
    const timer = setInterval(() => void tick(), 1500);
    return () => {
      cancelled = true;
      clearInterval(timer);
    };
  }, [storyJobs.length]);

  const createStoryJob = async (scene: { prompt: string; durationS?: number }) => {
    const ids = await call<string[]>("job.create", {
      kind: "video",
      mode: "text",
      prompt: scene.prompt,
      referenceIds: [],
      accountPref: d.accountPref,
      repeat: 1,
      clientRequestId: uid(),
      site: "muse",
      durationS: scene.durationS ?? d.videoDuration,
      resolution: d.videoResolution,
      aspectRatio: d.videoAspect,
    });
    return Array.isArray(ids) ? ids[0] : "";
  };

  const retryStoryScene = async (index: number) => {
    const scene = storyPlan?.scenes[index];
    if (!scene || storyBusy) return;
    try {
      const jobId = await createStoryJob(scene);
      if (!jobId) return;
      setStoryTimelineAssetId("");
      storyOptsRef.current.timelineAssetId = "";
      setStoryJobs((cur) => {
        const next = cur.map((j, i) => (i === index ? { jobId, status: "queued" } : j));
        storyJobsRef.current = next;
        return next;
      });
      pushToast({ tone: "info", title: t("Scène {index} relancée", { index: index + 1 }) }, 2500);
    } catch {
      /* toast */
    }
  };

  const planStoryboard = async () => {
    if (!storyIdea.trim() || storyBusy) return;
    setStoryBusy(true);
    try {
      const r = await call<{ scenes: { index: number; title: string; prompt: string; durationS?: number; transition?: string }[]; summary?: string }>("media.storyboard", { prompt: storyIdea.trim() + mediaSuffix(), scenes: storyScenes, kind: "video", useModel: storyUseModel });
      setStoryPlan({
        ...r,
        scenes: (r.scenes ?? []).map((s, i) => ({
          ...s,
          index: i + 1,
          durationS: s.durationS ?? d.videoDuration ?? 5,
          transition: s.transition ?? "fondu",
        })),
      });
    } catch {
      /* toast */
    } finally {
      setStoryBusy(false);
    }
  };
  const launchStoryboard = async () => {
    if (!storyPlan || storyBusy) return;
    setStoryBusy(true);
    try {
      const started: { jobId: string; status: string }[] = [];
      for (const scene of storyPlan.scenes) {
        const jobId = await createStoryJob(scene);
        if (jobId) started.push({ jobId, status: "queued" });
      }
      setStoryTimelineAssetId("");
      storyOptsRef.current.timelineAssetId = "";
      storyJobsRef.current = started;
      setStoryJobs(started);
      pushToast({ tone: "ok", title: t("{count} scènes de storyboard lancées", { count: started.length }) }, 4000);
    } catch {
      /* toast */
    } finally {
      setStoryBusy(false);
    }
  };
  const send = async () => {
    if (sending || blockReason) return;
    setSending(true);
    const sentPrompt = d.prompt;
    const finalPrompt = textual ? d.prompt : d.prompt + mediaSuffix();
    try {
      if (auto) {
        const kind = detectAutoKind(d.prompt, d.chatFiles);
        const mediaRefs = d.chatFiles.filter((r) => r.mime?.startsWith("image/"));
        if (kind === "chat") {
          await call("chat.create", {
            prompt: d.prompt,
            referenceIds: d.chatFiles.map((r) => r.id),
            accountPref: d.accountPref,
            clientRequestId: uid(),
            conversationId: null,
            providerId: effChatChoice?.providerId,
            model: effChatChoice?.model,
          });
          pushToast({ tone: "info", title: t("Mode auto : discussion") }, 2500);
        } else {
          await call<string[]>("job.create", {
            kind,
            mode: mediaRefs.length ? "reference" : "text",
            prompt: d.prompt + mediaSuffix(),
            referenceIds: mediaRefs.map((r) => r.id),
            accountPref: d.accountPref,
            repeat: 1,
            clientRequestId: uid(),
            site,
            ...(kind === "video" ? { durationS: d.videoDuration, resolution: d.videoResolution, aspectRatio: d.videoAspect } : {}),
          });
          pushToast({ tone: "info", title: kind === "image" ? t("Mode auto : image") : t("Mode auto : vidéo") }, 2500);
        }
        setLastSent(sentPrompt);
        setDraft({ prompt: "", chatFiles: [] });
      } else if (agent) {
        const ok = await sendAgentPrompt(d.prompt);
        if (ok) {
          setLastSent(sentPrompt);
          setDraft({ prompt: "" });
        }
      } else if (chat) {
        await call("chat.create", {
          prompt: d.prompt,
          referenceIds: d.chatFiles.map((r) => r.id),
          accountPref: conv ? conv.accountId : d.accountPref,
          clientRequestId: uid(),
          conversationId: conv?.id ?? null,
          providerId: effChatChoice?.providerId,
          model: effChatChoice?.model,
        });
        setLastSent(sentPrompt);
        setDraft({ prompt: "", chatFiles: [] });
      } else {
        await call<string[]>("job.create", {
          kind: d.kind,
          mode: d.mode,
          prompt: finalPrompt,
          referenceIds: d.mode === "reference" ? d.references.map((r) => r.id) : [],
          accountPref: d.accountPref,
          repeat: d.repeat,
          clientRequestId: uid(),
          site,
          ...(d.kind === "video" ? { durationS: d.videoDuration, resolution: d.videoResolution, aspectRatio: d.videoAspect } : {}),
        });
        setLastSent(sentPrompt);
        setDraft({ prompt: "" });
      }
    } catch {
      /* toast shown */
    } finally {
      setSending(false);
      ta.current?.focus();
    }
  };

  const onKey = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      void send();
    } else if (e.key === "z" && e.ctrlKey && !d.prompt && lastSent) {
      e.preventDefault();
      setDraft({ prompt: lastSent });
      setLastSent(null);
    }
  };

  const onPaste = (e: React.ClipboardEvent<HTMLTextAreaElement>) => {
    const item = Array.from(e.clipboardData.items).find((i) => i.kind === "file" && (chat || auto || (!agent && i.type.startsWith("image/"))));
    if (item) {
      const f = item.getAsFile();
      if (f) {
        e.preventDefault();
        void attach(f);
      }
    }
  };

  const setMode = (mode: JobMode) => setDraft({ mode, referenceMedia: "image", references: mode === "text" ? [] : d.references.filter((r) => !r.mime?.startsWith("video/")) });
  const capHint = (k: CapabilityKey) => (caps && !caps[k] ? t("Chưa hỗ trợ trên phiên bản Muse hiện tại") : undefined);
  const modeKey = (m: JobMode) => capKey(d.kind === "agent" ? "chat" : d.kind, m, site);
  const prefAccount = undefined as undefined | { alias: string };
  const len = d.prompt.length;
  const max = textual ? CHAT_PROMPT_MAX : PROMPT_MAX;
  const counterFrom = textual ? CHAT_COUNTER_FROM : PROMPT_COUNTER_FROM;

  return (
    <div ref={root} className={cx("w-full", centered ? "max-w-[760px]" : "")}>
      {!ready && (
        <div className="mb-2 flex items-center justify-between gap-3 rounded-md bg-attention-soft px-4 py-2 text-sm text-ink" role="status">
          <span>{t("Aucun fournisseur prêt — configurez Ollama ou une clé API")}</span>
          <button type="button" className="font-semibold text-accent-ink hover:underline" onClick={() => navigate("/accounts")}>
            {t("Fournisseurs")}
          </button>
        </div>
      )}
      <div className="glass rounded-[28px] px-4 pb-3 pt-3 transition-shadow focus-within:shadow-[0_0_0_2px_rgb(from_var(--color-accent)_r_g_b/0.55),var(--shadow-float)]">
        {conv && (
          <div className="mb-2 flex items-center gap-2 px-1">
            <span className="inline-flex min-w-0 items-center gap-1.5 rounded-full bg-accent-soft py-1 pl-3 pr-1 text-sm font-medium text-accent-ink">
              <MessageSquare className="size-3.5 shrink-0" aria-hidden />
              <span className="truncate">{t("Suite de la conversation")}</span>
              <button type="button" aria-label={t("Bỏ tiếp hội thoại, hỏi trong hội thoại mới")} title={t("Hỏi trong hội thoại mới")} onClick={() => setDraft({ conversation: null })} className="flex size-6 items-center justify-center rounded-full hover:bg-accent/15">
                <X className="size-3.5" />
              </button>
            </span>
            {convBusy && (
              <span className="truncate text-xs text-ink-2" role="status">{t(CONVERSATION_BUSY)}</span>
            )}
          </div>
        )}
        {(chat || auto) && d.chatFiles.length > 0 && (
          <div className="mb-2 flex flex-wrap items-center gap-2 px-1" aria-label={t("Tệp đính kèm")}>
            {d.chatFiles.map((f, i) => (
              <ChatFileChip key={f.id} file={f} index={i} onRemove={() => setDraft({ chatFiles: d.chatFiles.filter((x) => x.id !== f.id) })} />
            ))}
            <span className="text-sm text-ink-2">
              {t("{chatFilesCount}/{CHAT_ATTACH_MAX} tệp", { chatFilesCount: d.chatFiles.length, CHAT_ATTACH_MAX })}
            </span>
          </div>
        )}
        {!textual && d.references.length > 0 && (
          <div className="mb-2 flex flex-wrap items-center gap-2 px-1">
            {d.references.map((r, i) => (
              <div key={r.id} className="relative">
                {r.mime === "video/mp4" ? <video src={r.url} controls preload="metadata" aria-label={t("Video tham chiếu {i}: {name}", { i: i + 1, name: r.name })} className="h-24 w-40 rounded-md object-cover ring-1 ring-line" /> : <img src={r.url} alt={t("Ảnh tham chiếu {i}: {name}", { i: i + 1, name: r.name })} className="size-16 rounded-[12px] object-cover ring-1 ring-line" />}
                <button
                  type="button"
                  aria-label={t("Bỏ ảnh tham chiếu {i}", { i: i + 1 })}
                  title={t("Bỏ ảnh tham chiếu")}
                  onClick={() => {
                    const next = d.references.filter((x) => x.id !== r.id);
                    setDraft({ references: next, ...(next.length ? {} : { mode: "text" as JobMode }) });
                  }}
                  className="absolute -right-2 -top-2 flex size-6 items-center justify-center rounded-full bg-ink text-on-ink shadow"
                >
                  <X className="size-3.5" />
                </button>
              </div>
            ))}
            <span className="truncate text-sm text-ink-2">{editVideo ? t("{referencesCount} tệp tham chiếu", { referencesCount: d.references.length }) : t("{referencesCount} ảnh tham chiếu", { referencesCount: d.references.length })}</span>
          </div>
        )}
        <label htmlFor="composer-input" className="sr-only">
          {auto ? t("Demandez, créez une image ou une vidéo…") : agent ? t("Objectif pour l'agent") : chat ? t("Câu hỏi cho Muse") : t("Mô tả ảnh hoặc video")}
        </label>
        <textarea
          id="composer-input"
          ref={ta}
          rows={1}
          value={d.prompt}
          onChange={(e) => setDraft({ prompt: e.target.value })}
          onKeyDown={onKey}
          onPaste={onPaste}
          placeholder={auto ? t("Demandez, créez une image ou une vidéo…") : agent ? t("Décrivez votre objectif… (Entrée pour envoyer, Maj+Entrée pour une nouvelle ligne)") : chat ? (conv ? t("Hỏi tiếp trong hội thoại này…") : t("Hỏi Muse bất cứ điều gì, đính kèm tệp nếu cần…")) : editVideo ? t("Muốn sửa video thế nào…") : d.mode === "reference" ? (d.kind === "image" ? t("Muốn sửa ảnh thế nào…") : t("Mô tả chuyển động cho ảnh…")) : d.kind === "image" ? t("Mô tả ảnh anh muốn tạo…") : t("Mô tả video anh muốn tạo…")}
          maxLength={max + 200}
          className="block w-full resize-none bg-transparent px-2 py-1.5 text-md leading-[22px] text-ink placeholder:text-ink-3 focus:outline-none focus-visible:shadow-none focus-visible:outline-none"
          aria-describedby="composer-hint"
        />
        {!chat && !agent && showConsistency && (
          <div className="mb-2 flex flex-col gap-2 rounded-[14px] bg-ink/5 p-2.5">
            <div className="flex flex-wrap items-center gap-2">
              <label className="text-xs font-medium text-ink-2" htmlFor="composer-profile">{t("Profil personnage")}</label>
              <select
                id="composer-profile"
                value={d.characterId ?? ""}
                onChange={(e) => void applyCharacterProfile(e.target.value)}
                className="h-9 min-w-[160px] flex-1 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink"
              >
                <option value="">{t("Aucun profil")}</option>
                {characters.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}
              </select>
              <Button size="sm" variant="ghost" icon={<Users className="size-3.5" />} onClick={() => openProfileDialog()}>{t("Profils personnages")}</Button>
            </div>
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              <div>
                <label className="mb-1 block text-xs font-medium text-ink-2" htmlFor="composer-character">{t("Personnage (cohérence)")}</label>
                <input id="composer-character" value={d.character ?? ""} onChange={(e) => setDraft({ character: e.target.value })} placeholder={t("Ex. jeune femme rousse, veste verte, mêmes traits…")} className="h-9 w-full rounded-[10px] border border-line-strong bg-surface px-3 text-sm text-ink focus:outline-none" />
              </div>
              <div>
                <label className="mb-1 block text-xs font-medium text-ink-2" htmlFor="composer-style">{t("Style (cohérence)")}</label>
                <input id="composer-style" value={d.style ?? ""} onChange={(e) => setDraft({ style: e.target.value })} placeholder={t("Ex. photographie cinématographique, palette chaude…")} className="h-9 w-full rounded-[10px] border border-line-strong bg-surface px-3 text-sm text-ink focus:outline-none" />
              </div>
              <div className="sm:col-span-2">
                <label className="mb-1 block text-xs font-medium text-ink-2" htmlFor="composer-negative">{t("À éviter (optionnel)")}</label>
                <input id="composer-negative" value={d.negative ?? ""} onChange={(e) => setDraft({ negative: e.target.value })} placeholder={t("Ex. lunettes, texte, arrière-plan chargé…")} className="h-9 w-full rounded-[10px] border border-line-strong bg-surface px-3 text-sm text-ink focus:outline-none" />
              </div>
            </div>
          </div>
        )}
        <div className="mt-2 flex flex-wrap items-center gap-1.5">
          {agent ? null : chat || auto ? (
            <IconButton label={t("Đính kèm tệp (CSV, TXT, MD, JSON, PDF, ảnh, MP4)")} variant="secondary" size="md" onClick={() => fileInput.current?.click()}>
              <Paperclip className="size-[18px]" />
            </IconButton>
          ) : (
            <IconButton label={editVideo ? t("Thêm video MP4") : t("Thêm ảnh hoặc video tham chiếu")} variant="secondary" size="md" onClick={() => fileInput.current?.click()}>
              {editVideo ? <Video className="size-[18px]" /> : <ImagePlus className="size-[18px]" />}
            </IconButton>
          )}
          <input
            ref={fileInput}
            type="file"
            multiple
            accept={chat || auto ? CHAT_ACCEPT : "image/png,image/jpeg,image/webp,video/mp4"}
            className="hidden"
            onChange={(e) => {
              const files = Array.from(e.target.files ?? []);
              e.target.value = "";
              void (async () => {
                for (const f of files) await attach(f);
              })();
            }}
          />
          <div role="radiogroup" aria-label={t("Loại")} className="inline-flex h-10 items-center rounded-full bg-ink/5 p-1">
            {(
              [
                ["auto", t("Auto"), Sparkles],
                ["image", t("Ảnh"), ImageIcon],
                ["video", "Video", Video],
                ["chat", t("Hỏi đáp"), MessageSquare],
                ["agent", t("Agent"), Bot],
              ] as const
            ).map(([k, label, Icon]) => {
              const selected = k === "auto" ? auto : !auto && d.kind === k;
              const hint = k === "auto" ? t("Détection automatique : discussion, image ou vidéo") : k === "agent" ? undefined : k === "chat" ? (caps && !caps["chat.text"] ? t("Hỏi đáp chưa được kiểm trên phiên bản Muse hiện tại") : undefined) : capHint(capKey(k, d.mode, "muse"));
              return (
                <button key={k} type="button" role="radio" aria-checked={selected} title={hint} onClick={() => { if (k === "auto") setDraft({ autoMode: true }); else setDraft({ autoMode: false, kind: k }); }} className={cx("inline-flex h-full items-center gap-1.5 rounded-full px-3 text-sm font-medium transition-colors", selected ? "bg-surface text-ink shadow-sm" : "text-ink-2 hover:text-ink", hint && k !== "auto" && "opacity-50")}>
                  <Icon className="size-4" aria-hidden />
                  {label}
                </button>
              );
            })}
          </div>
          {(chat || auto) && chatModelGroups.length > 0 && (
            <div className="inline-flex min-w-0 items-center gap-1.5 text-xs text-ink-2">
              <span className="hidden shrink-0 sm:inline">{t("Modèle")}</span>
              <ModelSearchSelect
                label={t("Modèle")}
                groups={modelGroups}
                value={effChatChoice ? `${effChatChoice.providerId}|||${effChatChoice.model}` : ""}
                onChange={changeChatModel}
                autoLabel={t("Automatique (local prioritaire)")}
              />
            </div>
          )}
          {(chat || auto) && allChoices.length >= 2 && (
            <button
              type="button"
              onClick={openCompare}
              className="inline-flex h-10 items-center gap-1.5 rounded-full bg-ink/5 px-3.5 text-sm font-medium text-ink hover:bg-ink/8"
              title={t("Comparer deux modèles côte à côte sur la même question")}
            >
              <Columns2 className="size-4" aria-hidden />
              {t("Comparer")}
            </button>
          )}
          {!chat && !agent && (
            <button
              type="button"
              onClick={() => setShowConsistency((v) => !v)}
              aria-expanded={showConsistency}
              className={cx("inline-flex h-10 items-center gap-1.5 rounded-full px-3.5 text-sm font-medium", showConsistency ? "bg-accent/15 text-accent-ink" : "bg-ink/5 text-ink hover:bg-ink/8")}
              title={t("Décrire un personnage et un style cohérents ajoutés au prompt")}
            >
              <Users className="size-4" aria-hidden />
              {t("Personnage & style")}
            </button>
          )}
          {!textual && (
            <Menu
              label={t("Preset réseau social")}
              width={270}
              items={[
                { label: t("Aucun"), checked: !d.socialPreset, onSelect: () => setDraft({ socialPreset: "" }) },
                ...SOCIAL_PRESETS.map((p) => ({
                  label: `${p.label} · ${p.width}×${p.height} (${p.aspect})`,
                  checked: d.socialPreset === p.key,
                  onSelect: () => applySocialPreset(p.key),
                })),
              ]}
              trigger={(p) => (
                <button
                  type="button"
                  {...p}
                  title={t("Format réseau social : dimensions, ratio et options vidéo adaptés")}
                  className={cx("inline-flex h-10 items-center gap-1.5 rounded-full px-3.5 text-sm font-medium", d.socialPreset ? "bg-accent/15 text-accent-ink" : "bg-ink/5 text-ink hover:bg-ink/8")}
                >
                  <Palette className="size-4" aria-hidden />
                  {activeSocial ? `${activeSocial.label} ${activeSocial.aspect}` : t("Réseaux sociaux")}
                </button>
              )}
            />
          )}
          {!textual && (
            <button
              type="button"
              onClick={() => setPromptLibOpen(true)}
              title={t("Enregistrer et réutiliser vos prompts favoris")}
              className="inline-flex h-10 items-center gap-1.5 rounded-full bg-ink/5 px-3.5 text-sm font-medium text-ink hover:bg-ink/8"
            >
              <BookMarked className="size-4" aria-hidden />
              {t("Promptothèque")}
            </button>
          )}
          {!textual && (
            <button
              type="button"
              onClick={() => { setStoryIdea(d.prompt); setStoryPlan(null); setStoryOpen(true); }}
              className="inline-flex h-10 items-center gap-1.5 rounded-full bg-ink/5 px-3.5 text-sm font-medium text-ink hover:bg-ink/8"
              title={t("Storyboard automatique multi-scènes : planifie puis lance les scènes vidéo")}
            >
              <Clapperboard className="size-4" aria-hidden />
              {t("Storyboard")}
            </button>
          )}
          {!textual && (
            <Menu
              label={t("Cách tạo")}
              items={[
                { label: d.kind === "image" ? t("Từ chữ") : t("Video từ chữ"), icon: <Sparkles className="size-4" />, checked: d.mode === "text", onSelect: () => setMode("text"), disabled: !!capHint(modeKey("text")), hint: capHint(modeKey("text")) },
                { label: d.kind === "image" ? t("Từ ảnh (sửa ảnh)") : t("Từ ảnh (ảnh → video)"), icon: <Wand2 className="size-4" />, checked: d.mode === "reference" && !editVideo, onSelect: () => setMode("reference"), disabled: !!capHint(modeKey("reference")), hint: capHint(modeKey("reference")) },
                ...(d.kind === "video" && site === "muse" ? [{ label: t("Sửa video (MP4 → video)"), icon: <Video className="size-4" />, checked: editVideo, onSelect: () => setDraft({ mode: "reference", referenceMedia: "video" }) }] : []),
              ]}
              trigger={(p) => (
                <button type="button" {...p} className="inline-flex h-10 items-center gap-1.5 rounded-full bg-ink/5 px-3.5 text-sm font-medium text-ink hover:bg-ink/8">
                  {d.mode === "text" ? <Sparkles className="size-4" aria-hidden /> : <Wand2 className="size-4" aria-hidden />}
                  {editVideo ? t("Sửa video") : d.mode === "text" ? t("Từ chữ") : t("Từ ảnh")}
                </button>
              )}
            />
          )}
          {!textual && d.kind === "video" && (
            <>
              <Menu
                label={t("Durée")}
                width={150}
                items={[4, 5, 6, 8, 10, 15, 20, 30].map((n) => ({ label: `${n} s`, checked: d.videoDuration === n, onSelect: () => setDraft({ videoDuration: n }) }))}
                trigger={(p) => (
                  <button type="button" {...p} title={t("Durée de la vidéo")} className="inline-flex h-10 items-center gap-1.5 rounded-full bg-ink/5 px-3.5 text-sm font-medium text-ink hover:bg-ink/8">
                    <Clock className="size-4" aria-hidden />
                    {d.videoDuration} s
                  </button>
                )}
              />
              <Menu
                label={t("Résolution")}
                width={150}
                items={["480p", "720p", "1080p"].map((r) => ({ label: r, checked: d.videoResolution === r, onSelect: () => setDraft({ videoResolution: r }) }))}
                trigger={(p) => (
                  <button type="button" {...p} title={t("Résolution de la vidéo")} className="inline-flex h-10 items-center gap-1.5 rounded-full bg-ink/5 px-3.5 text-sm font-medium text-ink hover:bg-ink/8">
                    <Monitor className="size-4" aria-hidden />
                    {d.videoResolution}
                  </button>
                )}
              />
              <Menu
                label={t("Format")}
                width={150}
                items={["16:9", "9:16", "1:1"].map((a) => ({ label: a, checked: d.videoAspect === a, onSelect: () => setDraft({ videoAspect: a }) }))}
                trigger={(p) => (
                  <button type="button" {...p} title={t("Format de la vidéo")} className="inline-flex h-10 items-center gap-1.5 rounded-full bg-ink/5 px-3.5 text-sm font-medium text-ink hover:bg-ink/8">
                    <RectangleHorizontal className="size-4" aria-hidden />
                    {d.videoAspect}
                  </button>
                )}
              />
            </>
          )}
          {!textual && (
            <Menu
              label={t("Số lần lặp")}
              width={180}
              items={Array.from({ length: REPEAT_MAX }, (_, i) => ({ label: t("×{i}{value}", { i: i + 1, value: i === 0 ? t(" — một lượt") : t(" — {i} lượt riêng", { i: i + 1 }) }), checked: d.repeat === i + 1, onSelect: () => setDraft({ repeat: i + 1 }) }))}
              trigger={(p) => (
                <button type="button" {...p} title={t("Số lượt tạo với cùng prompt")} className="inline-flex h-10 items-center gap-1.5 rounded-full bg-ink/5 px-3.5 text-sm font-medium text-ink hover:bg-ink/8">
                  <Layers className="size-4" aria-hidden />{t("×{repeat}", { repeat: d.repeat })}
                </button>
              )}
            />
          )}
          <div className="ml-auto flex items-center gap-3">
            {len >= counterFrom && (
              <span className={cx("font-mono text-xs", len > max ? "text-danger-ink" : "text-ink-2")} aria-live="polite">
                {formatNumber(len)}/{formatNumber(max)}
              </span>
            )}
            <button
              type="button"
              onClick={() => void send()}
              disabled={!!blockReason || sending}
              aria-label={blockReason ? t("Gửi — {blockReason}", { blockReason }) : t("Gửi (Enter)")}
              title={blockReason ?? t("Gửi (Enter)")}
              className="flex size-12 items-center justify-center rounded-full bg-ink text-on-ink shadow-lg transition-transform duration-150 hover:scale-[1.03] active:scale-95 disabled:cursor-not-allowed disabled:opacity-35 disabled:hover:scale-100"
            >
              {sending ? <Loader2 className="size-5 animate-spin" /> : <ArrowUp className="size-5" strokeWidth={2.4} />}
            </button>
          </div>
        </div>
      </div>
      {chat && (
        <p className="mt-2 px-4 text-sm text-ink-2" role="note">
          {t(SHARED_CONTEXT_NOTE)}
        </p>
      )}
      {agent && (
        <p className="mt-2 px-4 text-sm text-ink-2" role="note">
          {t("Les outils sensibles demandent une approbation (Réglages › Connecteurs pour les politiques).")}
        </p>
      )}
      <p id="composer-hint" className="sr-only">
        {agent ? t("Entrée pour envoyer, Maj+Entrée pour une nouvelle ligne.") : chat || auto ? t("Enter để gửi, Shift+Enter xuống dòng, Ctrl+V để dán tệp đính kèm.") : t("Enter để gửi, Shift+Enter xuống dòng, Ctrl+V để dán ảnh tham chiếu.")}
      </p>
      {promptLibOpen && (
        <Dialog
          open
          onClose={() => !promptBusy && setPromptLibOpen(false)}
          title={t("Promptothèque")}
          width={700}
          footer={<Button variant="ghost" onClick={() => setPromptLibOpen(false)} disabled={promptBusy}>{t("Fermer")}</Button>}
        >
          <div className="flex flex-col gap-3 text-sm">
            <div className="rounded-[12px] border border-line/60 bg-ink/[0.03] p-3">
              <div className="text-xs font-medium text-ink-2">{t("Enregistrer le prompt actuel")}</div>
              <div className="mt-2 grid grid-cols-1 gap-2 sm:grid-cols-[1fr_1fr_auto]">
                <input aria-label={t("Titre du prompt")} value={savePromptTitle} onChange={(e) => setSavePromptTitle(e.target.value)} placeholder={t("Ex. Portrait cinématographique")} className="h-9 rounded-[10px] border border-line-strong bg-surface px-3 text-sm text-ink" />
                <input aria-label={t("Tags du prompt")} value={savePromptTags} onChange={(e) => setSavePromptTags(e.target.value)} placeholder={t("Ex. portrait, studio, cinéma")} className="h-9 rounded-[10px] border border-line-strong bg-surface px-3 text-sm text-ink" />
                <Button size="sm" icon={<Save className="size-3.5" />} loading={promptBusy} disabled={!savePromptTitle.trim() || !d.prompt.trim()} onClick={() => void saveCurrentPrompt()}>{t("Enregistrer")}</Button>
              </div>
              {!d.prompt.trim() && <p className="mt-1 text-xs text-ink-3">{t("Rédigez d'abord un prompt dans le composeur pour l'enregistrer.")}</p>}
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <input aria-label={t("Rechercher un prompt")} value={promptSearch} onChange={(e) => setPromptSearch(e.target.value)} placeholder={t("Rechercher un prompt…")} className="h-9 min-w-[180px] flex-1 rounded-[10px] border border-line-strong bg-surface px-3 text-sm text-ink" />
              <select aria-label={t("Type de prompt")} value={promptKindFilter} onChange={(e) => setPromptKindFilter(e.target.value as "all" | "image" | "video")} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink">
                <option value="all">{t("Tous")}</option>
                <option value="image">{t("Image")}</option>
                <option value="video">{t("Vidéo")}</option>
              </select>
              <Button size="sm" variant={promptFavOnly ? "primary" : "ghost"} icon={<Star className="size-3.5" fill={promptFavOnly ? "currentColor" : "none"} />} aria-pressed={promptFavOnly} onClick={() => setPromptFavOnly((v) => !v)}>{t("Favoris")}</Button>
            </div>
            {filteredPromptPresets.length === 0 ? (
              <p className="text-sm text-ink-3">{promptPresets.length === 0 ? t("Aucun prompt enregistré pour l'instant.") : t("Aucun prompt ne correspond au filtre.")}</p>
            ) : (
              <div className="flex max-h-[340px] flex-col gap-2 overflow-y-auto pr-1">
                {filteredPromptPresets.map((p) => (
                  <div key={p.id} className="rounded-[12px] border border-line/60 bg-surface/60 p-3 text-xs" data-testid={`prompt-preset-${p.id}`}>
                    <div className="flex flex-wrap items-center gap-2">
                      <button type="button" aria-label={p.favorite ? t("Retirer des favoris") : t("Ajouter aux favoris")} title={p.favorite ? t("Retirer des favoris") : t("Ajouter aux favoris")} onClick={() => void togglePromptFavorite(p)} className="shrink-0 rounded-full p-1 text-ink-2 hover:bg-ink/5">
                        <Star className="size-4" fill={p.favorite ? "currentColor" : "none"} />
                      </button>
                      <span className="min-w-0 flex-1 truncate text-sm font-medium text-ink">{p.title}</span>
                      <Pill tone={p.kind === "video" ? "attention" : "neutral"}>{p.kind === "video" ? t("Vidéo") : p.kind === "image" ? t("Image") : p.kind}</Pill>
                      {p.tags.trim() && <span className="text-ink-3">{p.tags.split(",").map((x) => x.trim()).filter(Boolean).map((x) => `#${x}`).join(" ")}</span>}
                    </div>
                    <p className="mt-1.5 line-clamp-3 whitespace-pre-wrap text-ink-2">{p.prompt}</p>
                    <div className="mt-2 flex justify-end gap-1.5">
                      <Button size="sm" variant="primary" onClick={() => usePromptPreset(p)}>{t("Utiliser")}</Button>
                      <Button size="sm" variant="ghost" icon={<Trash2 className="size-3.5" />} onClick={() => void deletePromptPreset(p.id)}>{t("Supprimer")}</Button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        </Dialog>
      )}
      {profileOpen && (
        <Dialog
          open
          onClose={() => !profileBusy && setProfileOpen(false)}
          title={t("Profils personnages")}
          width={620}
          footer={
            <>
              <Button variant="ghost" onClick={() => setProfileOpen(false)} disabled={profileBusy}>{t("Fermer")}</Button>
              <Button variant="primary" loading={profileBusy} disabled={!profileName.trim() || (!profileDescription.trim() && !profileStyle.trim())} onClick={() => void saveCharacterProfile()}>{editingProfileId ? t("Mettre à jour le profil") : t("Enregistrer le profil")}</Button>
            </>
          }
        >
          <div className="flex flex-col gap-3 text-sm">
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Nom du personnage")}
                <input aria-label={t("Nom du personnage")} value={profileName} onChange={(e) => setProfileName(e.target.value)} placeholder={t("Ex. Léa, détective rousse")} className="h-9 rounded-[10px] border border-line-strong bg-surface px-3 text-sm text-ink" />
              </label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Image de référence (optionnelle)")}
                <select aria-label={t("Image de référence")} value={profileRef} onChange={(e) => setProfileRef(e.target.value)} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink">
                  <option value="">{t("Aucune image")}</option>
                  {profileAssets.map((a) => <option key={a.id} value={a.id}>{a.prompt.slice(0, 60)}</option>)}
                </select>
              </label>
              <label className="flex flex-col gap-1 text-xs text-ink-2 sm:col-span-2">{t("Description cohérente")}
                <textarea aria-label={t("Description cohérente")} value={profileDescription} onChange={(e) => setProfileDescription(e.target.value)} rows={2} placeholder={t("Traits du visage, coiffure, tenue, âge, morphologie…")} className="rounded-[10px] border border-line-strong bg-surface px-3 py-2 text-sm text-ink" />
              </label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Style cohérent")}
                <input aria-label={t("Style cohérent")} value={profileStyle} onChange={(e) => setProfileStyle(e.target.value)} placeholder={t("Ex. photographie cinématographique, palette chaude…")} className="h-9 rounded-[10px] border border-line-strong bg-surface px-3 text-sm text-ink" />
              </label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("À éviter")}
                <input aria-label={t("À éviter")} value={profileNegative} onChange={(e) => setProfileNegative(e.target.value)} placeholder={t("Ex. lunettes, texte, arrière-plan chargé…")} className="h-9 rounded-[10px] border border-line-strong bg-surface px-3 text-sm text-ink" />
              </label>
            </div>
            <div className="border-t border-line/60 pt-3">
              <div className="flex items-center justify-between gap-2">
                <span className="text-sm font-medium text-ink">{t("Profils enregistrés")}</span>
                <Button size="sm" variant="ghost" icon={<Save className="size-3.5" />} onClick={() => { setEditingProfileId(""); setProfileName(""); setProfileDescription(d.character); setProfileStyle(d.style); setProfileNegative(d.negative ?? ""); setProfileRef(""); }}>{t("Nouveau profil")}</Button>
              </div>
              {characters.length === 0 && <p className="mt-2 text-xs text-ink-3">{t("Aucun profil personnage enregistré.")}</p>}
              <div className="mt-2 flex max-h-56 flex-col gap-1.5 overflow-y-auto">
                {characters.map((c) => (
                  <div key={c.id} className="flex flex-wrap items-center gap-2 rounded-[10px] border border-line/60 bg-surface/60 px-2.5 py-2 text-xs">
                    <div className="min-w-0 flex-1">
                      <div className="font-medium text-ink">{c.name}</div>
                      <div className="line-clamp-1 text-ink-2">{c.description || c.style}</div>
                    </div>
                    <Button size="sm" variant="ghost" onClick={() => { void applyCharacterProfile(c.id); setProfileOpen(false); }}>{t("Charger")}</Button>
                    <Button size="sm" variant="ghost" onClick={() => openProfileDialog(c)}>{t("Modifier")}</Button>
                    <Button size="sm" variant="ghost" icon={<Trash2 className="size-3.5" />} onClick={() => void deleteCharacterProfile(c.id)}>{t("Supprimer")}</Button>
                  </div>
                ))}
              </div>
            </div>
          </div>
        </Dialog>
      )}
      {storyOpen && (
        <Dialog
          open
          onClose={() => setStoryOpen(false)}
          title={t("Storyboard automatique multi-scènes")}
          width={680}
          footer={
            <>
              <Button variant="ghost" onClick={() => setStoryOpen(false)} disabled={storyBusy}>{t("Annuler")}</Button>
              <Button variant="secondary" loading={storyBusy && !storyPlan} onClick={() => void planStoryboard()}>{t("Planifier les scènes")}</Button>
              {storyPlan && <Button variant="primary" loading={storyBusy} onClick={() => void launchStoryboard()}>{t("Lancer les {count} scènes", { count: storyPlan.scenes.length })}</Button>}
            </>
          }
        >
          <div className="flex flex-col gap-3">
            <label className="flex flex-col gap-1 text-sm text-ink-2">
              {t("Idée du film")}
              <textarea value={storyIdea} onChange={(e) => setStoryIdea(e.target.value)} rows={2} placeholder={t("Ex. Un astronaute explore une planète de glace")} className="w-full rounded-[12px] border border-line-strong bg-surface px-3 py-2 text-sm text-ink focus:outline-none" />
            </label>
            <label className="flex items-center gap-2 text-sm text-ink-2">
              <input type="checkbox" checked={storyUseModel} onChange={(e) => setStoryUseModel(e.target.checked)} />
              {t("Utiliser le modèle IA pour scénariser (repli local si indisponible)")}
            </label>
            <label className="flex items-center gap-2 text-sm text-ink-2">
              {t("Nombre de scènes")}
              <select value={storyScenes} onChange={(e) => setStoryScenes(Number(e.target.value))} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink">
                {[2, 3, 4, 5, 6].map((n) => <option key={n} value={n}>{n}</option>)}
              </select>
            </label>
            {storyPlan && (
              <div className="rounded-[12px] border border-line/60 bg-ink/5 p-3 text-xs text-ink-2">
                <label className="flex items-center gap-2">
                  <input type="checkbox" checked={storyAutoAssemble} onChange={(e) => setStoryAutoAssemble(e.target.checked)} />
                  {t("Assembler automatiquement les scènes en timeline à la fin de la génération")}
                </label>
                <div className="mt-2 flex flex-wrap items-center gap-2">
                  <label className="flex items-center gap-1.5">{t("Transition")}
                    <select value={storyTransition} onChange={(e) => setStoryTransition(e.target.value)} className="h-8 rounded-[8px] border border-line-strong bg-surface px-2 text-xs text-ink">
                      <option value="fade">{t("Fondu")}</option><option value="dissolve">{t("Dissolution")}</option><option value="wipeleft">{t("Voile vers la gauche")}</option><option value="cut">{t("Coupe franche")}</option>
                    </select>
                  </label>
                  <label className="flex items-center gap-1.5">{t("Durée transition (s)")}<input type="number" min={0.1} max={2} step={0.1} value={storyTransitionS} onChange={(e) => setStoryTransitionS(e.target.value)} className="h-8 w-20 rounded-[8px] border border-line-strong bg-surface px-2 text-xs text-ink" /></label>
                </div>
                <label className="mt-2 flex flex-col gap-1">{t("Pistes audio du workspace (une par ligne, optionnel)")}
                  <textarea value={storyAudio} onChange={(e) => setStoryAudio(e.target.value)} rows={2} placeholder="uploads/musique.mp3" className="w-full rounded-[8px] border border-line-strong bg-surface px-2 py-1 text-xs text-ink" />
                </label>
              </div>
            )}
            {storyJobs.length > 0 && (
              <div className="rounded-[12px] border border-line/60 p-3">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-sm font-medium text-ink">{t("Suivi des scènes")}</span>
                  {storyAssembling && <span className="flex items-center gap-1.5 text-xs text-ink-2"><Loader2 className="size-3.5 animate-spin" /> {t("Assemblage de la timeline…")}</span>}
                  {storyTimelineAssetId && <Pill tone="ok">{t("Film assemblé")}</Pill>}
                </div>
                <div className="mt-2 flex flex-col gap-1.5">
                  {storyJobs.map((j, i) => (
                    <div key={`${j.jobId}-${i}`} className="flex items-center gap-2 rounded-[8px] bg-surface/60 px-2 py-1.5 text-xs">
                      <span className="w-5 font-semibold text-ink-3">{i + 1}</span>
                      <span className="min-w-0 flex-1 truncate">{storyPlan?.scenes?.[i]?.title ?? t("Scène {index}", { index: i + 1 })}</span>
                      <Pill tone={j.status === "completed" ? "ok" : j.status === "failed" || j.status === "cancelled" ? "danger" : "attention"}>
                        {j.status === "completed" ? t("Terminée") : j.status === "failed" ? t("Échouée") : j.status === "cancelled" ? t("Annulée") : j.status === "queued" ? t("En attente") : t("En cours")}
                      </Pill>
                      {(j.status === "failed" || j.status === "cancelled") && <Button size="sm" variant="ghost" onClick={() => void retryStoryScene(i)}>{t("Relancer")}</Button>}
                    </div>
                  ))}
                </div>
                {storyTimelineAssetId && (
                  <div className="mt-2 flex justify-end"><Button size="sm" variant="secondary" onClick={() => { setStoryOpen(false); navigate("/library"); }}>{t("Ouvrir dans la Bibliothèque")}</Button></div>
                )}
              </div>
            )}
            {storyPlan && (
              <div className="flex flex-col gap-2">
                <p className="text-xs text-ink-3">{storyPlan.summary}</p>
                {storyPlan.scenes.map((s, si) => (
                  <div key={si} className="flex flex-col gap-2 rounded-[12px] border border-line/70 bg-surface/70 p-3 text-sm">
                    <div className="flex items-center gap-2">
                      <span className="w-5 shrink-0 text-xs font-semibold text-ink-3">{si + 1}.</span>
                      <input
                        value={s.title}
                        onChange={(e) => setStoryPlan((cur) => cur ? { ...cur, scenes: cur.scenes.map((x, j) => j === si ? { ...x, title: e.target.value } : x).map((x, j) => ({ ...x, index: j + 1 })) } : cur)}
                        aria-label={t("Titre de la scène {index}", { index: si + 1 })}
                        className="h-8 min-w-0 flex-1 rounded-[8px] border border-line-strong bg-surface px-2 text-sm font-medium text-ink focus:outline-none"
                      />
                      <Button size="sm" variant="ghost" disabled={si === 0} onClick={() => setStoryPlan((cur) => {
                        if (!cur) return cur;
                        const next = [...cur.scenes];
                        [next[si - 1], next[si]] = [next[si], next[si - 1]];
                        return { ...cur, scenes: next.map((x, j) => ({ ...x, index: j + 1 })) };
                      })}>{t("Monter")}</Button>
                      <Button size="sm" variant="ghost" disabled={si === storyPlan.scenes.length - 1} onClick={() => setStoryPlan((cur) => {
                        if (!cur) return cur;
                        const next = [...cur.scenes];
                        [next[si + 1], next[si]] = [next[si], next[si + 1]];
                        return { ...cur, scenes: next.map((x, j) => ({ ...x, index: j + 1 })) };
                      })}>{t("Descendre")}</Button>
                      {storyPlan.scenes.length > 1 && (
                        <Button size="sm" variant="ghost" onClick={() => setStoryPlan((cur) => cur ? { ...cur, scenes: cur.scenes.filter((_, j) => j !== si).map((x, j) => ({ ...x, index: j + 1 })) } : cur)}>{t("Retirer")}</Button>
                      )}
                    </div>
                    <textarea
                      value={s.prompt}
                      onChange={(e) => setStoryPlan((cur) => cur ? { ...cur, scenes: cur.scenes.map((x, j) => j === si ? { ...x, prompt: e.target.value } : x) } : cur)}
                      rows={2}
                      aria-label={t("Prompt de la scène {index}", { index: si + 1 })}
                      className="w-full rounded-[8px] border border-line-strong bg-surface px-2 py-1.5 text-xs text-ink focus:outline-none"
                    />
                    <div className="flex flex-wrap items-center gap-3">
                      <label className="flex items-center gap-1.5 text-xs text-ink-2">
                        {t("Durée (s)")}
                        <input
                          type="number"
                          min={1}
                          max={30}
                          value={s.durationS ?? 5}
                          onChange={(e) => setStoryPlan((cur) => cur ? { ...cur, scenes: cur.scenes.map((x, j) => j === si ? { ...x, durationS: Math.max(1, Math.min(30, Number(e.target.value) || 5)) } : x) } : cur)}
                          aria-label={t("Durée de la scène {index}", { index: si + 1 })}
                          className="h-8 w-20 rounded-[8px] border border-line-strong bg-surface px-2 text-sm text-ink"
                        />
                      </label>
                      <label className="flex flex-1 items-center gap-1.5 text-xs text-ink-2">
                        {t("Transition")}
                        <input
                          value={s.transition ?? ""}
                          onChange={(e) => setStoryPlan((cur) => cur ? { ...cur, scenes: cur.scenes.map((x, j) => j === si ? { ...x, transition: e.target.value } : x) } : cur)}
                          aria-label={t("Transition de la scène {index}", { index: si + 1 })}
                          className="h-8 min-w-0 flex-1 rounded-[8px] border border-line-strong bg-surface px-2 text-sm text-ink"
                        />
                      </label>
                    </div>
                  </div>
                ))}
                {storyPlan.scenes.length < 6 && (
                  <Button size="sm" variant="secondary" onClick={() => setStoryPlan((cur) => cur ? { ...cur, scenes: [...cur.scenes, { index: cur.scenes.length + 1, title: t("Scène {index}", { index: cur.scenes.length + 1 }), prompt: storyIdea.trim(), durationS: d.videoDuration ?? 5, transition: "fondu" }] } : cur)}>{t("Ajouter une scène")}</Button>
                )}
              </div>
            )}
          </div>
        </Dialog>
      )}
      {compareOpen && (
        <Dialog
          open
          onClose={() => !compareBusy && setCompareOpen(false)}
          title={t("Comparateur de modèles")}
          width={560}
          footer={
            <>
              <Button variant="ghost" onClick={() => setCompareOpen(false)} disabled={compareBusy}>{t("Annuler")}</Button>
              <Button
                variant="primary"
                loading={compareBusy}
                disabled={!d.prompt.trim() || !check.ok || !parseChoice(compareA) || !parseChoice(compareB)}
                onClick={() => void launchCompare()}
              >
                {t("Lancer la comparaison")}
              </Button>
            </>
          }
        >
          <div className="flex flex-col gap-3">
            <p className="text-sm text-ink-2">{t("La même question et les mêmes pièces jointes sont envoyées à deux modèles dans deux conversations séparées ; les réponses s'affichent côte à côte en direct.")}</p>
            <div className="rounded-[10px] bg-ink/5 px-3 py-2 text-sm text-ink" data-selectable>
              {d.prompt.trim() || t("Écrivez d'abord votre question dans le composeur.")}
            </div>
            {!check.ok && <p className="text-sm text-danger-ink" role="alert">{t("reason" in check ? check.reason : check.error)}</p>}
            <div className="flex flex-col gap-1 text-sm text-ink-2">
              <span>{t("Modèle A")}</span>
              <ModelSearchSelect label={t("Modèle A")} groups={modelGroups} value={compareA} onChange={setCompareA} autoLabel={t("Choisir un modèle")} />
            </div>
            <div className="flex flex-col gap-1 text-sm text-ink-2">
              <span>{t("Modèle B")}</span>
              <ModelSearchSelect label={t("Modèle B")} groups={modelGroups} value={compareB} onChange={setCompareB} autoLabel={t("Choisir un modèle")} />
            </div>
            {compareA && compareB && compareA === compareB && <p className="text-xs text-attention-ink">{t("Les deux modèles choisis sont identiques : la comparaison montrera deux fois le même modèle.")}</p>}
          </div>
        </Dialog>
      )}
    </div>
  );
}
