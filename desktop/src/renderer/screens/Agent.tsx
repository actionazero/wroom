import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Activity, Brain, CircleStop, Download, GitBranch, ListChecks, MessageSquarePlus, Mic, Pencil, Plus, RefreshCw, Search, Send, Settings2, Sparkles, Trash2, Volume2, Wrench } from "lucide-react";
import type { AgentMessage, AgentRun, AgentSession, AgentToolCall, AuditEntry, RagSourceHit, RunSummary } from "@shared/agent";
import { formatDateTime } from "@shared/format";
import type { ProviderView } from "@shared/types";
import { t } from "@shared/i18n";
import { call } from "../lib/api";
import { registerAgentSend, rememberAgentSession, rememberedAgentSession, takePendingAgentSession } from "../lib/agentBridge";
import { focusComposer, getDraft, setDraft } from "../lib/composer";
import { navigate } from "../lib/router";
import { onEntity, pushToast, useUi } from "../lib/store";
import { Confirm, Dialog } from "../components/Overlay";
import { ModelSearchSelect } from "../components/ModelSearch";
import { Button, IconButton, Pill, SectionTitle, Spinner } from "../components/ui";
import { AnswerBody } from "./ChatResult";
import { cx } from "../lib/ui";
import logo from "../assets/logo.png";

const SUGGESTIONS = [
  "Fais le point sur mes objectifs actifs et propose la prochaine étape.",
  "Cherche sur le web une information récente et résume-la avec ses sources.",
  "Crée un document PDF de synthèse dans le dossier Documents.",
  "Liste mes derniers e-mails non lus et propose des réponses.",
];

type AvatarMood = "idle" | "listening" | "thinking" | "speaking";

function ExpressiveAvatar({ mood, size = 32, label }: { mood: AvatarMood; size?: number; label?: string }) {
  const ring =
    mood === "listening"
      ? "bg-emerald-400/45"
      : mood === "speaking"
        ? "bg-accent/45"
        : mood === "thinking"
          ? "bg-amber-400/45"
          : "";
  const badge =
    mood === "listening" ? (
      <Mic className="size-2.5" aria-hidden />
    ) : mood === "speaking" ? (
      <Volume2 className="size-2.5" aria-hidden />
    ) : mood === "thinking" ? (
      <Sparkles className="size-2.5" aria-hidden />
    ) : null;
  const badgeClass =
    mood === "listening"
      ? "bg-emerald-500 text-white"
      : mood === "speaking"
        ? "bg-accent text-white"
        : "bg-amber-500 text-white";
  return (
    <span
      className="relative inline-flex shrink-0 items-center justify-center"
      style={{ width: size, height: size }}
      role="img"
      aria-label={label ?? mood}
      data-mood={mood}
    >
      {mood === "listening" && (
        <>
          <span className={cx("pointer-events-none absolute inset-0 animate-listen-ring rounded-[12px] border-2 border-emerald-400/50", ring)} aria-hidden />
          <span className={cx("pointer-events-none absolute inset-0 animate-listen-ring rounded-[12px] border-2 border-emerald-400/35", ring)} style={{ animationDelay: "0.55s" }} aria-hidden />
        </>
      )}
      {mood === "thinking" && (
        <span className="pointer-events-none absolute -inset-0.5 animate-spin-slow rounded-[12px] border-2 border-dashed border-amber-400/70" aria-hidden />
      )}
      {mood === "speaking" && (
        <span className={cx("pointer-events-none absolute -inset-0.5 animate-breathe rounded-[12px] opacity-70 blur-[6px]", ring)} aria-hidden />
      )}
      <img
        src={logo}
        alt=""
        width={size}
        height={size}
        draggable={false}
        className={cx(
          "relative rounded-[9px] transition-transform duration-300",
          mood === "speaking" && "scale-[1.04] animate-breathe",
          mood === "listening" && "-rotate-1",
          mood === "thinking" && "rotate-1",
        )}
      />
      {mood === "speaking" && (
        <span className="absolute -bottom-1 left-1/2 flex h-2.5 -translate-x-1/2 items-end gap-[2px] rounded-full bg-surface/90 px-1 py-0.5 shadow-sm ring-1 ring-line" aria-hidden>
          {[0, 1, 2, 3, 4].map((i) => (
            <span
              key={i}
              className="w-[2px] origin-bottom animate-talk rounded-full bg-accent"
              style={{ height: `${[6, 10, 8, 11, 7][i]}px`, animationDelay: `${i * 0.11}s` }}
            />
          ))}
        </span>
      )}
      {badge && (
        <span className={cx("absolute -bottom-1 -right-1 flex size-4 items-center justify-center rounded-full shadow-sm ring-2 ring-surface", badgeClass)} aria-hidden>
          {badge}
        </span>
      )}
    </span>
  );
}

function ToolResult({ msg, calls }: { msg: AgentMessage; calls: Map<string, AgentToolCall> }) {
  const callInfo = msg.toolCallId ? calls.get(msg.toolCallId) : undefined;
  const trimmed = msg.content.trimStart();
  const failed = msg.ok === false || (msg.ok == null && (trimmed === "" || !trimmed.startsWith("{") || trimmed.includes("\"error\"") || trimmed.startsWith("Action non exécutée")));
  return (
    <details className="glass-card rounded-lg px-3 py-2 text-sm">
      <summary className="flex cursor-pointer list-none items-center gap-2 text-ink-2">
        <Wrench className="size-3.5 shrink-0 text-ink-3" aria-hidden />
        <span className="font-mono text-xs text-ink">{msg.toolName ?? "outil"}</span>
        {callInfo && Object.keys(callInfo.arguments ?? {}).length > 0 && (
          <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-ink-3">{JSON.stringify(callInfo.arguments)}</span>
        )}
        <Pill tone={failed ? "danger" : "ok"}>{failed ? t("Erreur") : t("OK")}</Pill>
      </summary>
      <pre className="mt-2 max-h-72 overflow-auto whitespace-pre-wrap break-words rounded-[10px] bg-ink/5 p-3 font-mono text-xs leading-relaxed text-ink-2">{msg.content.slice(0, 8000)}</pre>
    </details>
  );
}

function MessageBubble({ msg, calls, onFork }: { msg: AgentMessage; calls: Map<string, AgentToolCall>; onFork?: () => void }) {
  if (msg.role === "tool") return <ToolResult msg={msg} calls={calls} />;
  if (msg.role === "user") {
    return (
      <div className="flex items-center justify-end gap-1.5">
        {onFork && <IconButton label={t("Cloner la conversation jusqu'ici")} size="sm" onClick={onFork}><GitBranch className="size-3.5" /></IconButton>}
        <div className="max-w-[85%] whitespace-pre-wrap rounded-[16px] bg-ink px-4 py-2.5 text-base text-surface">{msg.content}</div>
      </div>
    );
  }
  if (msg.role === "assistant") {
    return (
      <div className="flex items-center justify-start gap-1.5">
        <div className="max-w-[88%] rounded-[16px] bg-surface/80 px-4 py-2.5 text-base text-ink shadow-sm">
          {msg.content ? <AnswerBody text={msg.content} clamp={false} /> : null}
          {msg.toolCalls && msg.toolCalls.length > 0 && (
            <div className={cx("flex flex-wrap gap-1.5", msg.content && "mt-2")}>
              {msg.toolCalls.map((c) => (
                <span key={c.id} className="inline-flex items-center gap-1 rounded-full bg-ink/6 px-2.5 py-1 font-mono text-xs text-ink-2">
                  <Wrench className="size-3" aria-hidden />
                  {c.name}
                </span>
              ))}
            </div>
          )}
        </div>
        {onFork && <IconButton label={t("Cloner la conversation jusqu'ici")} size="sm" onClick={onFork}><GitBranch className="size-3.5" /></IconButton>}
      </div>
    );
  }
  return null;
}

export function Agent({ embedded = false }: { embedded?: boolean } = {}) {
  const employees = useUi((s) => s.snap?.employees) ?? [];
  const providers = useUi((s) => s.snap?.providers) ?? [];
  const streamText = useUi((s) => s.streamText);
  const streamRunId = useUi((s) => s.streamRunId);
  // Every detected (or configured) model of every enabled provider can be chosen, not only the default chat model.
  const modelGroups = useMemo(
    () =>
      providers
        .filter((p) => p.enabled)
        .map((p) => {
          const configured = p.chatModel ? [p.chatModel] : [];
          const detected = (p.availableModels ?? []).filter((m) => !configured.includes(m)).sort((a, b) => a.localeCompare(b));
          return { provider: p as ProviderView, models: [...configured, ...detected] };
        })
        .filter((g) => g.models.length > 0),
    [providers],
  );
  const [modelChoice, setModelChoice] = useState("");
  const chosenModel = useMemo(() => {
    const sep = modelChoice.indexOf("|||");
    if (sep < 0) return null;
    return { providerId: modelChoice.slice(0, sep), model: modelChoice.slice(sep + 3) };
  }, [modelChoice]);
  const [reasoningEffort, setReasoningEffort] = useState("auto");
  const [planMode, setPlanModeState] = useState(() => {
    try {
      return localStorage.getItem("wroom.agentPlanMode") === "1";
    } catch {
      return false;
    }
  });
  const [stepsOpen, setStepsOpen] = useState(false);
  const [stepsLoading, setStepsLoading] = useState(false);
  const [stepsData, setStepsData] = useState<{ run: AgentRun; steps: AuditEntry[]; summary?: RunSummary } | null>(null);
  const [compareData, setCompareData] = useState<{ run: AgentRun; steps: AuditEntry[]; summary?: RunSummary } | null>(null);
  const [compareRunId, setCompareRunId] = useState("");
  const [ragSources, setRagSources] = useState<{ runId?: string; items: RagSourceHit[]; embedded?: boolean } | null>(null);
  const [learning, setLearning] = useState(false);
  const [replaying, setReplaying] = useState(false);
  const togglePlanMode = () => {
    setPlanModeState((v) => {
      const next = !v;
      try {
        localStorage.setItem("wroom.agentPlanMode", next ? "1" : "0");
      } catch {
        /* ignore */
      }
      return next;
    });
  };
  const openRunSteps = async (runId: string) => {
    setStepsOpen(true);
    setStepsLoading(true);
    setStepsData(null);
    setCompareData(null);
    setCompareRunId("");
    try {
      const r = await call<{ run: AgentRun; steps: AuditEntry[]; summary?: RunSummary }>("agent.runSteps", { runId }, { quiet: true });
      setStepsData(r);
    } catch {
      setStepsData(null);
    } finally {
      setStepsLoading(false);
    }
  };
  const loadCompareRun = async (runId: string) => {
    setCompareRunId(runId);
    if (!runId) {
      setCompareData(null);
      return;
    }
    try {
      const r = await call<{ run: AgentRun; steps: AuditEntry[]; summary?: RunSummary }>("agent.runSteps", { runId }, { quiet: true });
      setCompareData(r);
    } catch {
      setCompareData(null);
    }
  };
  const learnProcedure = async (runId: string) => {
    if (learning) return;
    setLearning(true);
    try {
      const r = await call<{ name: string; usedModel?: boolean }>("agent.learnSkill", { sessionId: sessionId ?? undefined, runId });
      pushToast({ tone: "ok", title: t("Procédure apprise : {name}", { name: r.name }), body: t("Elle sera réutilisée automatiquement par l'agent et visible dans Connecteurs › Outils & skills.") }, 5000);
    } catch {
      /* toast */
    } finally {
      setLearning(false);
    }
  };

  const replayRun = async () => {
    const runId = stepsData?.run.id;
    if (!runId || replaying) return;
    setReplaying(true);
    try {
      const r = await call<{ runId: string; sessionId: string }>("eval.replayRun", { runId });
      setStepsOpen(false);
      setSessionId(r.sessionId);
      void refreshSessions();
      void loadSession(r.sessionId);
      pushToast({ tone: "ok", title: t("Exécution rejouée") }, 3000);
    } catch {
      /* toast */
    } finally {
      setReplaying(false);
    }
  };

  useEffect(() => {
    call<{ reasoningEffort?: string }>("agent.settings", {}, { quiet: true })
      .then((r) => {
        if (r?.reasoningEffort) setReasoningEffort(r.reasoningEffort);
      })
      .catch(() => undefined);
  }, []);

  const changeReasoningEffort = (value: string) => {
    setReasoningEffort(value);
    void call("agent.settingsSet", { key: "reasoningEffort", value }, { quiet: true }).catch(() => undefined);
  };
  const [sessions, setSessions] = useState<AgentSession[]>([]);
  const [sessionId, setSessionId] = useState<string | null>(() => takePendingAgentSession() ?? rememberedAgentSession());
  const [messages, setMessages] = useState<AgentMessage[]>([]);
  const [runs, setRuns] = useState<AgentRun[]>([]);
  const [prompt, setPrompt] = useState("");
  const [employeeId, setEmployeeId] = useState("");
  const [sending, setSending] = useState(false);
  const [dictating, setDictating] = useState(false);
  const [transcribing, setTranscribing] = useState(false);
  const dictatingRef = useRef(false);
  const [voiceMode, setVoiceMode] = useState(false);
  const [listening, setListening] = useState(false);
  const [speaking, setSpeaking] = useState(false);
  const voiceModeRef = useRef(false);
  const listeningRef = useRef(false);
  const listenOnceRef = useRef<() => Promise<void>>(async () => undefined);
  const prevActiveRunRef = useRef<string | null>(null);
  const [statusLine, setStatusLine] = useState("");
  const [deleteId, setDeleteId] = useState<string | null>(null);
  const [sessionQuery, setSessionQuery] = useState("");
  const [metaProject, setMetaProject] = useState("");
  const [metaTags, setMetaTags] = useState("");
  const [renameId, setRenameId] = useState<string | null>(null);
  const [renameText, setRenameText] = useState("");
  const [loading, setLoading] = useState(true);
  const bottomRef = useRef<HTMLDivElement | null>(null);
  const sendRef = useRef<(text?: string) => Promise<boolean>>(async () => false);

  useEffect(() => {
    rememberAgentSession(sessionId);
  }, [sessionId]);

  useEffect(
    () => () => {
      voiceModeRef.current = false;
      void call("voice.stopSpeak", {}, { quiet: true }).catch(() => undefined);
      if (dictatingRef.current) {
        dictatingRef.current = false;
        void call("voice.recordCancel", {}, { quiet: true }).catch(() => undefined);
      }
    },
    [],
  );

  const refreshSessions = useCallback(async () => {
    try {
      const r = await call<{ items: AgentSession[] }>("agent.sessions", { limit: 80 }, { quiet: true });
      setSessions(r.items ?? []);
      return r.items ?? [];
    } catch {
      return [];
    }
  }, []);

  const loadSession = useCallback(async (id: string | null) => {
    if (!id) {
      setMessages([]);
      setRuns([]);
      return;
    }
    const r = await call<{ session: AgentSession; messages: AgentMessage[]; runs: AgentRun[] }>("agent.session", { sessionId: id }, { quiet: true });
    setMessages(r.messages ?? []);
    setRuns(r.runs ?? []);
    const running = (r.runs ?? []).find((x) => x.status === "running");
    setStatusLine(running ? t("Réflexion…") : "");
  }, []);

  useEffect(() => {
    void (async () => {
      const items = await refreshSessions();
      if (items.length > 0) setSessionId((cur) => cur ?? items[0].id);
      setLoading(false);
    })();
  }, [refreshSessions]);

  useEffect(() => {
    void loadSession(sessionId).catch(() => undefined);
  }, [sessionId, loadSession]);

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | null = null;
    const off = onEntity((type, payload) => {
      const p = payload as { sessionId?: string; runId?: string; run?: AgentRun; status?: string; autoResumed?: boolean; fromCheckpoint?: boolean; items?: RagSourceHit[]; embedded?: boolean; hits?: number; from?: string; to?: string; model?: string };
      if (type === "agent.providerFallback") {
        pushToast({
          tone: "attention",
          title: t("Bascule automatique de {from} vers {to} (modèle {model})", { from: p.from ?? "?", to: p.to ?? "?", model: p.model ?? "" }),
          body: t("Le fournisseur choisi n'a pas répondu à temps ; la réponse continue avec le fournisseur de secours."),
        }, 7000);
        return;
      }
      if (type === "agent.rag") {
        if (Array.isArray(p.items) && p.items.length > 0) {
          setRagSources({ runId: p.runId, items: p.items, embedded: p.embedded });
        }
        return;
      }
      if (type === "agent.runInterrupted") {
        pushToast({
          tone: p.autoResumed ? "info" : "attention",
          title: p.autoResumed
            ? t("Exécution interrompue reprise automatiquement{checkpoint}", { checkpoint: p.fromCheckpoint ? t(" depuis le dernier checkpoint") : "" })
            : t("Exécution interrompue — reprise manuelle disponible"),
        }, 6000);
      }
      if (type === "agent.status") {
        if (p.status === "thinking") setStatusLine(t("Réflexion…"));
        else if (p.status === "approval") setStatusLine(t("En attente d'approbation…"));
        return;
      }
      const sid = p?.sessionId ?? p?.run?.sessionId;
      if (type === "agent.run" && (!sid || sid === sessionId) && p?.run?.status !== "running") setStatusLine("");
      if (sid && sid === sessionId) {
        if (timer) clearTimeout(timer);
        timer = setTimeout(() => {
          void loadSession(sessionId).catch(() => undefined);
          void refreshSessions();
        }, 160);
      }
    });
    return () => {
      off();
      if (timer) clearTimeout(timer);
    };
  }, [sessionId, loadSession, refreshSessions]);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ block: "end" });
  }, [messages.length, statusLine]);

  const calls = useMemo(() => {
    const map = new Map<string, AgentToolCall>();
    for (const m of messages) {
      for (const c of m.toolCalls ?? []) map.set(c.id, c);
    }
    return map;
  }, [messages]);

  const activeRun = runs.find((r) => r.status === "running") ?? null;
  const latestPlanRun = runs.find((r) => r.plan && (r.status === "running" || r.id === runs[0]?.id)) ?? null;
  const plan = activeRun?.plan ?? latestPlanRun?.plan ?? null;
  const hasConversation = messages.length > 0;

  const send = async (override?: string, forceExecute = false): Promise<boolean> => {
    const text = (override ?? prompt).trim();
    if (!text || sending) return false;
    setSending(true);
    setPrompt("");
    const effectivePrompt = planMode && !forceExecute
      ? `[Mode plan — ne réalise aucune action maintenant] Analyse la demande et présente uniquement un plan détaillé et actionnable (utilise update_plan si utile), sans appeler d'outil d'écriture, de génération, d'envoi ou de dépense. Termine en demandant ma validation avant d'exécuter.\n\nDemande : ${text}`
      : text;
    try {
      const res = await call<{ runId: string; sessionId: string }>("agent.start", {
        prompt: effectivePrompt,
        sessionId: sessionId ?? undefined,
        employeeId: employeeId || undefined,
        providerId: chosenModel?.providerId || undefined,
        model: chosenModel?.model || undefined,
        reasoningEffort,
      });
      if (res.sessionId !== sessionId) setSessionId(res.sessionId);
      else void loadSession(res.sessionId);
      void refreshSessions();
      setStatusLine(t("Réflexion…"));
      return true;
    } catch {
      if (override === undefined) setPrompt(text);
      setStatusLine("");
      return false;
    } finally {
      setSending(false);
    }
  };
  sendRef.current = send;
  useEffect(() => registerAgentSend((text) => sendRef.current(text)), []);

  const listenOnce = async () => {
    if (listeningRef.current || !voiceModeRef.current) return;
    listeningRef.current = true;
    setListening(true);
    let handedOff = false;
    try {
      // Continuous listening with silence detection: stops ~1 s after speech ends (or after 7 s of silence).
      const r = await call<{ text: string }>("voice.listen", { seconds: 20, vad: true }, { quiet: true });
      const text = (r.text || "").trim();
      if (text && voiceModeRef.current) {
        handedOff = true;
        await send(text);
      }
    } catch (e) {
      pushToast({ tone: "danger", title: (e as Error).message }, 5000);
      handedOff = true;
      setTimeout(() => {
        if (voiceModeRef.current) void listenOnceRef.current();
      }, 1500);
    } finally {
      listeningRef.current = false;
      setListening(false);
      if (!handedOff && voiceModeRef.current) {
        setTimeout(() => {
          if (voiceModeRef.current) void listenOnceRef.current();
        }, 250);
      }
    }
  };
  listenOnceRef.current = listenOnce;

  const toggleVoiceMode = () => {
    const next = !voiceMode;
    setVoiceMode(next);
    voiceModeRef.current = next;
    if (next) {
      setStatusLine(t("Écoute…"));
      void listenOnceRef.current();
    } else {
      void call("voice.stopSpeak", {}, { quiet: true }).catch(() => undefined);
      setSpeaking(false);
      setStatusLine("");
    }
  };

  useEffect(() => {
    const activeId = activeRun?.id ?? null;
    if (prevActiveRunRef.current && !activeId && voiceModeRef.current) {
      const latest = runs[0];
      if (latest && latest.status === "completed" && latest.result) {
        const text = latest.result;
        void (async () => {
          setSpeaking(true);
          let bargedText = "";
          try {
            const r = await call<{ message?: string; interrupted?: boolean; userText?: string | null }>(
              "voice.speak",
              { text: text.slice(0, 1200), bargeIn: true },
              { quiet: true },
            );
            if (voiceModeRef.current && r?.userText && r.userText.trim()) bargedText = r.userText.trim();
          } catch (e) {
            pushToast({ tone: "danger", title: (e as Error).message }, 5000);
          } finally {
            setSpeaking(false);
          }
          if (bargedText) {
            const sent = await sendRef.current(bargedText);
            if (sent) return;
          }
          if (voiceModeRef.current) {
            await new Promise((r) => setTimeout(r, 250));
            void listenOnceRef.current();
          }
        })();
      }
    }
    prevActiveRunRef.current = activeId;
  }, [activeRun?.id, runs]);

  const stop = async () => {
    if (!activeRun) return;
    await call("agent.cancel", { runId: activeRun.id }, { quiet: true }).catch(() => undefined);
    pushToast({ tone: "info", title: t("Arrêt demandé") }, 2500);
  };

  const toggleDictate = async () => {
    if (voiceMode || transcribing) return;
    if (!dictating) {
      try {
        await call("voice.recordStart", {});
        dictatingRef.current = true;
        setDictating(true);
        pushToast({ tone: "info", title: t("Dictée activée — parlez, puis cliquez sur « Désactiver la dictée ».") }, 3500);
      } catch (e) {
        pushToast({ tone: "danger", title: (e as Error).message }, 6000);
      }
      return;
    }
    dictatingRef.current = false;
    setDictating(false);
    setTranscribing(true);
    try {
      const r = await call<{ text: string }>("voice.recordStop", {}, { quiet: true });
      const text = (r.text || "").trim();
      if (text) {
        if (embedded) {
          const cur = getDraft().prompt;
          setDraft({ prompt: cur ? `${cur} ${text}` : text });
          focusComposer();
        } else {
          setPrompt((p) => (p ? `${p} ${text}` : text));
        }
      }
    } catch (e) {
      pushToast({ tone: "danger", title: (e as Error).message }, 6000);
    } finally {
      setTranscribing(false);
    }
  };

  const newSession = () => {
    setSessionId(null);
    setMessages([]);
    setRuns([]);
    setStatusLine("");
  };

  const removeSession = async (id: string) => {
    await call("agent.sessionDelete", { sessionId: id }, { quiet: true }).catch(() => undefined);
    setDeleteId(null);
    if (id === sessionId) newSession();
    void refreshSessions();
  };

  useEffect(() => {
    const cur = sessions.find((s) => s.id === sessionId);
    setMetaProject(cur?.project ?? "");
    setMetaTags(cur?.tags ?? "");
  }, [sessionId, sessions]);

  const saveSessionMeta = async () => {
    if (!sessionId) return;
    await call("agent.sessionMeta", { sessionId, project: metaProject, tags: metaTags }, { quiet: true }).catch(() => undefined);
    void refreshSessions();
  };

  const filteredSessions = useMemo(() => {
    const q = sessionQuery.trim().toLowerCase();
    if (!q) return sessions;
    return sessions.filter((s) => `${s.title ?? ""} ${s.project ?? ""} ${s.tags ?? ""}`.toLowerCase().includes(q));
  }, [sessions, sessionQuery]);

  const renameSession = async (id: string) => {
    const title = renameText.trim();
    if (!title) {
      setRenameId(null);
      return;
    }
    try {
      await call("agent.sessionRename", { sessionId: id, title }, { quiet: true });
      setRenameId(null);
      await refreshSessions();
      if (id === sessionId) await loadSession(id);
    } catch {
      /* toast shown */
    }
  };

  const forkAtMessage = async (messageId: number) => {
    if (!sessionId) return;
    try {
      const r = await call<{ id: string }>("agent.sessionFork", { sessionId, messageId, kind: "fork" }, { quiet: true });
      await refreshSessions();
      setSessionId(r.id);
      pushToast({ tone: "ok", title: t("Branche créée jusqu'à ce message") }, 2500);
    } catch {
      /* toast shown */
    }
  };
  const resumeRun = async (runId: string) => {
    try {
      const r = await call<{ fromCheckpoint?: boolean }>("agent.runResume", { runId });
      pushToast({
        tone: "info",
        title: r.fromCheckpoint ? t("Reprise exacte depuis le dernier checkpoint") : t("Reprise de l'exécution demandée"),
      }, 3000);
      if (sessionId) await loadSession(sessionId);
    } catch {
      /* toast */
    }
  };

  const forkSession = async (kind: "side" | "fork") => {
    if (!sessionId) return;
    try {
      const r = await call<{ id: string }>("agent.sessionFork", { sessionId, kind }, { quiet: true });
      await refreshSessions();
      setSessionId(r.id);
      pushToast({ tone: "ok", title: kind === "side" ? t("Chat latéral créé") : t("Branche créée") }, 2500);
    } catch {
      /* toast shown */
    }
  };

  const exportSession = () => {
    if (!sessionId) return;
    const s = sessions.find((x) => x.id === sessionId);
    const out: string[] = [`# ${s?.title || t("Conversation")}`, ""];
    for (const m of messages) {
      if (m.role === "user") out.push(`## ${t("Utilisateur")}\n\n${m.content}\n`);
      else if (m.role === "assistant" && m.content.trim()) out.push(`## ${t("Assistant")}\n\n${m.content}\n`);
      else if (m.role === "tool") out.push(`### ${t("Outil")} ${m.toolName ?? ""}\n\n\`\`\`\n${m.content.slice(0, 4000)}\n\`\`\`\n`);
    }
    try {
      const blob = new Blob([out.join("\n")], { type: "text/markdown;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `wroom-conversation-${sessionId}.md`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
    } catch {
      /* ignore */
    }
  };

  const avatarMood: AvatarMood = speaking ? "speaking" : listening ? "listening" : statusLine ? "thinking" : "idle";
  const avatarLabel =
    avatarMood === "speaking"
      ? t("Je parle — parlez pour m'interrompre")
      : avatarMood === "listening"
        ? t("À l'écoute…")
        : avatarMood === "thinking"
          ? t("Je réfléchis…")
          : t("Prêt");
  const actions = (
    <>
      <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} onClick={() => void refreshSessions().then((items) => { if (sessionId) void loadSession(sessionId); else if (items[0]) setSessionId(items[0].id); })}>
        {t("Actualiser")}
      </Button>
      <Button size="sm" variant="secondary" icon={<Brain className="size-4" />} onClick={() => navigate("/settings/memory")}>
        {t("Mémoire")}
      </Button>
      <Button size="sm" variant="secondary" icon={<Settings2 className="size-4" />} onClick={() => navigate("/connectors")}>
        {t("Réglages agent")}
      </Button>
      {sessionId && (
        <IconButton label={t("Exporter la conversation")} size="sm" onClick={exportSession}>
          <Download className="size-4" />
        </IconButton>
      )}
    </>
  );
  const toolbar = (
    <div className={cx("flex flex-wrap items-center gap-3 text-xs text-ink-3", !embedded && "mt-2")}>

                <button
                  type="button"
                  onClick={togglePlanMode}
                  aria-pressed={planMode}
                  className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 transition-colors ${planMode ? "bg-accent/15 font-medium text-accent-ink" : "bg-ink/5 text-ink-2 hover:text-ink"}`}
                  title={t("Mode plan : l'agent propose un plan détaillé sans exécuter d'action ; validez ensuite pour lancer la réalisation.")}
                >
                  <ListChecks className="size-3.5" aria-hidden />
                  {t("Mode plan")}
                </button>
                <button
                  type="button"
                  onClick={toggleVoiceMode}
                  className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 disabled:opacity-50 ${voiceMode ? "bg-accent/15 font-medium text-accent-ink" : "bg-ink/5 text-ink-2 hover:text-ink"}`}
                  title={t("Conversation vocale continue : détection de silence, envoi à l'agent, lecture phrase par phrase, barge-in automatique (parlez pour interrompre) puis réécoute.")}
                >
                  <Volume2 className="size-3.5" aria-hidden />
                  {voiceMode ? (speaking ? t("Lecture… (cliquer pour couper)") : listening ? t("Écoute…") : t("Mode vocal actif")) : t("Mode vocal")}
                </button>
                {voiceMode && speaking && (
                  <span className="inline-flex items-center gap-1 rounded-full bg-accent/10 px-2 py-0.5 text-[11px] font-medium text-accent-ink">
                    <Mic className="size-3" aria-hidden />
                    {t("Parlez pour interrompre")}
                  </span>
                )}
                <button
                  type="button"
                  onClick={() => void toggleDictate()}
                  disabled={voiceMode || transcribing}
                  aria-pressed={dictating}
                  className={cx(
                    "inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 disabled:opacity-50",
                    dictating ? "bg-danger-soft font-medium text-danger-ink" : "bg-ink/5 text-ink-2 hover:text-ink",
                  )}
                >
                  <Mic className={cx("size-3.5", dictating && "animate-pulse")} aria-hidden />
                  {transcribing ? t("Transcription…") : dictating ? t("Désactiver la dictée") : t("Activer la dictée")}
                </button>
                {modelGroups.length > 0 && (
                  <div className="inline-flex min-w-0 items-center gap-1.5">
                    <span className="shrink-0">{t("Modèle")}</span>
                    <ModelSearchSelect
                      label={t("Modèle")}
                      groups={modelGroups.map((g) => ({ providerId: g.provider.id, providerLabel: g.provider.label, models: g.models }))}
                      value={modelChoice}
                      onChange={setModelChoice}
                      autoLabel={t("Automatique (local prioritaire)")}
                    />
                  </div>
                )}
                <label className="inline-flex shrink-0 items-center gap-1.5">
                  <span>{t("Raisonnement")}</span>
                  <select
                    value={reasoningEffort}
                    onChange={(e) => changeReasoningEffort(e.target.value)}
                    aria-label={t("Raisonnement")}
                    title={t("Effort de raisonnement envoyé au modèle (Auto = paramètre du fournisseur).")}
                    className="h-7 rounded-md border border-line-strong bg-surface px-1.5 text-xs text-ink"
                  >
                    <option value="auto">{t("Auto")}</option>
                    <option value="low">{t("Faible")}</option>
                    <option value="medium">{t("Moyen")}</option>
                    <option value="high">{t("Élevé")}</option>
                  </select>
                </label>
                {employees.length > 0 && (
                  <label className="inline-flex items-center gap-1.5">
                    <span>{t("Profil employé")}</span>
                    <select value={employeeId} onChange={(e) => setEmployeeId(e.target.value)} className="rounded-md border border-line-strong bg-surface px-1.5 py-0.5 text-xs text-ink">
                      <option value="">{t("Aucun")}</option>
                      {employees.map((e) => (
                        <option key={e.id} value={e.id}>{e.name}</option>
                      ))}
                    </select>
                  </label>
                )}
                {!embedded && <span>{t("Les outils sensibles demandent une approbation (Réglages › Connecteurs pour les politiques).")}</span>}
    </div>
  );

  return (
    <div className={cx("flex h-full min-h-0 flex-col px-8", embedded ? "pt-3" : "pt-6")}>
      {embedded ? (
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <div className="flex min-w-0 items-center gap-2">
            <ExpressiveAvatar mood={avatarMood} size={28} label={avatarLabel} />
            <h1 className="shrink-0 text-md font-semibold text-ink">{t("Agent")}</h1>
            <span className="hidden truncate text-xs text-ink-3 lg:inline">{t("Outils, mémoire, navigateur, connecteurs et approbations.")}</span>
          </div>
          <div className="ml-auto flex shrink-0 items-center gap-1.5">{actions}</div>
        </div>
      ) : (
        <>
          <SectionTitle actions={actions}>{t("Agent")}</SectionTitle>
          <p className="mt-1 text-sm text-ink-2">{t("Votre agent local : il planifie, utilise des outils (web, fichiers, navigateur, documents, connecteurs) et demande votre accord avant les actions sensibles.")}</p>
        </>
      )}

      <div className={cx("flex min-h-0 min-w-0 flex-1 gap-3", embedded ? "mt-2 pb-1" : "mt-4 gap-4 pb-5")}>
        <aside className={cx("glass-card flex shrink-0 flex-col rounded-lg p-2.5", embedded ? "w-[188px]" : "w-[240px] p-3")}>
          <Button size="sm" icon={<Plus className="size-4" />} onClick={newSession} className="w-full">
            {t("Nouvelle conversation")}
          </Button>
          {sessionId && (
            <div className="mt-1.5 flex items-center gap-1">
              <Button
                size="sm"
                variant="ghost"
                icon={<MessageSquarePlus className="size-3.5" />}
                onClick={() => void forkSession("side")}
                title={t("Créer un chat latéral à partir de cette conversation (même historique, contexte séparé).")}
                className="min-w-0 flex-1 px-1.5 text-[11px]"
              >
                {t("Latéral")}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                icon={<GitBranch className="size-3.5" />}
                onClick={() => void forkSession("fork")}
                title={t("Créer une branche indépendante à partir de cette conversation.")}
                className="min-w-0 flex-1 px-1.5 text-[11px]"
              >
                {t("Brancher")}
              </Button>
            </div>
          )}
          <div className="relative mt-2">
            <Search className="pointer-events-none absolute left-2 top-1/2 size-3.5 -translate-y-1/2 text-ink-3" aria-hidden />
            <input
              value={sessionQuery}
              onChange={(e) => setSessionQuery(e.target.value)}
              placeholder={t("Rechercher…")}
              aria-label={t("Rechercher une conversation")}
              className="h-8 w-full rounded-[9px] border border-line-strong bg-surface pl-7 pr-2 text-xs text-ink placeholder:text-ink-3 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
            />
          </div>
          {sessionId && (
            <div className="mt-1.5 grid grid-cols-2 gap-1">
              <input
                value={metaProject}
                onChange={(e) => setMetaProject(e.target.value)}
                onBlur={() => void saveSessionMeta()}
                onKeyDown={(e) => { if (e.key === "Enter") void saveSessionMeta(); }}
                placeholder={t("Projet")}
                aria-label={t("Projet de la conversation")}
                className="h-7 min-w-0 rounded-[8px] border border-line-strong bg-surface px-1.5 text-[11px] text-ink placeholder:text-ink-3 focus:outline-none"
              />
              <input
                value={metaTags}
                onChange={(e) => setMetaTags(e.target.value)}
                onBlur={() => void saveSessionMeta()}
                onKeyDown={(e) => { if (e.key === "Enter") void saveSessionMeta(); }}
                placeholder={t("Tags")}
                aria-label={t("Tags de la conversation")}
                className="h-7 min-w-0 rounded-[8px] border border-line-strong bg-surface px-1.5 text-[11px] text-ink placeholder:text-ink-3 focus:outline-none"
              />
            </div>
          )}
          <div className="mt-2 flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto">
            {loading ? (
              <div className="flex justify-center py-6"><Spinner label={t("Chargement…")} /></div>
            ) : filteredSessions.length === 0 ? (
              <p className="px-1 py-3 text-sm text-ink-3">{sessions.length === 0 ? t("Aucune conversation pour l'instant.") : t("Aucune conversation trouvée.")}</p>
            ) : (
              filteredSessions.map((s) => (
                <div key={s.id} className={cx("group flex items-center gap-0.5 rounded-[10px] px-1.5 py-1.5", s.id === sessionId ? "bg-surface shadow-sm" : "hover:bg-surface/60")}>
                  {renameId === s.id ? (
                    <input
                      autoFocus
                      value={renameText}
                      onChange={(e) => setRenameText(e.target.value)}
                      onBlur={() => void renameSession(s.id)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          void renameSession(s.id);
                        } else if (e.key === "Escape") {
                          setRenameId(null);
                        }
                      }}
                      aria-label={t("Renommer la conversation")}
                      className="min-w-0 flex-1 rounded border border-line-strong bg-surface px-1 py-0.5 text-xs text-ink focus:outline-none"
                    />
                  ) : (
                    <button type="button" onClick={() => setSessionId(s.id)} className="flex min-w-0 flex-1 items-center gap-1.5 truncate text-left text-sm text-ink" title={[s.title, s.project ? `#${s.project}` : "", s.tags ? `[${s.tags}]` : ""].filter(Boolean).join(" ")}>
                      {s.kind === "side" && <MessageSquarePlus className="size-3 shrink-0 text-ink-3" aria-label={t("Chat latéral")} />}
                      {s.kind === "fork" && <GitBranch className="size-3 shrink-0 text-ink-3" aria-label={t("Branche")} />}
                      <span className="truncate">{s.title || t("Sans titre")}</span>
                    </button>
                  )}
                  <IconButton label={t("Renommer")} size="sm" onClick={() => { setRenameId(s.id); setRenameText(s.title || ""); }} className="opacity-0 group-hover:opacity-100">
                    <Pencil className="size-3" />
                  </IconButton>
                  <IconButton label={t("Supprimer")} size="sm" onClick={() => setDeleteId(s.id)} className="opacity-0 group-hover:opacity-100">
                    <Trash2 className="size-3.5" />
                  </IconButton>
                </div>
              ))
            )}
          </div>
        </aside>

        <section className="flex min-w-0 flex-1 flex-col overflow-hidden">
          <div className="glass-card flex min-h-0 flex-1 flex-col overflow-hidden rounded-lg">
            <div className="scroll-area min-h-0 flex-1 overflow-y-auto px-5 py-4">
              {!hasConversation ? (
                <div className="flex h-full flex-col items-center justify-center text-center">
                  <div className="flex flex-col items-center gap-2">
                    <div className="flex size-16 items-center justify-center rounded-2xl bg-ink/5"><ExpressiveAvatar mood={avatarMood} size={52} label={avatarLabel} /></div>
                    <span className="text-xs font-medium text-ink-3" data-testid="avatar-status">{avatarLabel}</span>
                  </div>
                  <h2 className="mt-3 text-lg font-semibold text-ink">{t("Que voulez-vous accomplir ?")}</h2>
                  <p className="mt-1 max-w-xl text-sm text-ink-2">{t("Décrivez un objectif : Wroom planifie, utilise ses outils et vous montre chaque étape. Les actions sensibles attendent votre approbation.")}</p>
                  <div className="mt-4 grid max-w-2xl grid-cols-1 gap-2 sm:grid-cols-2">
                    {SUGGESTIONS.map((s) => (
                      <button key={s} type="button" onClick={() => void send(s)} className="glass-card rounded-[12px] px-3 py-2.5 text-left text-sm text-ink-2 transition-colors hover:text-ink">
                        <Sparkles className="mr-1.5 inline size-3.5 text-ink-3" aria-hidden />
                        {t(s)}
                      </button>
                    ))}
                  </div>
                </div>
              ) : (
                <div className="mx-auto flex max-w-3xl flex-col gap-3">
                  {plan && plan.steps?.length > 0 && (
                    <div className="glass-card rounded-lg px-4 py-3 text-sm">
                      <div className="flex flex-wrap items-center gap-2 font-medium text-ink">
                        <Sparkles className="size-3.5" aria-hidden />{t("Plan")}
                        {!activeRun && runs[0]?.status === "completed" && (
                          <Button
                            size="sm"
                            variant="primary"
                            className="ml-auto"
                            onClick={() => void send(`Exécute maintenant ce plan validé, sans le réécrire ni redemander de validation :\n${(plan.steps || []).map((s, i) => `${i + 1}. ${s}`).join("\n")}`, true)}
                          >
                            {t("Exécuter ce plan")}
                          </Button>
                        )}
                      </div>
                      <ol className="mt-2 flex flex-col gap-1">
                        {plan.steps.map((step, i) => {
                          const done = i < (plan.current ?? 0);
                          const current = i === (plan.current ?? 0);
                          return (
                            <li key={i} className={cx("flex items-start gap-2", done ? "text-ink-3 line-through" : current ? "font-medium text-ink" : "text-ink-2")}>
                              <span className={cx("mt-0.5 inline-flex size-4 shrink-0 items-center justify-center rounded-full border text-[10px]", done ? "border-ok bg-ok text-white" : current ? "border-accent text-accent" : "border-line-strong")}>{done ? "✓" : i + 1}</span>
                              <span>{step}</span>
                            </li>
                          );
                        })}
                      </ol>
                    </div>
                  )}
                  {ragSources && ragSources.items.length > 0 && (
                    <details className="glass-card rounded-[12px] px-3 py-2 text-xs text-ink-2" open={false}>
                      <summary className="flex cursor-pointer flex-wrap items-center gap-2 font-medium text-ink">
                        <Search className="size-3.5" aria-hidden />
                        {t("Contexte local utilisé : {count} source(s)", { count: ragSources.items.length })}
                        {ragSources.embedded && <Pill tone="ok">{t("vectoriel + mots-clés")}</Pill>}
                        {ragSources.runId && <span className="font-mono text-[10px] text-ink-3">{ragSources.runId}</span>}
                      </summary>
                      <ul className="mt-2 flex flex-col gap-1.5">
                        {ragSources.items.map((h, i) => (
                          <li key={`${h.kind}-${h.ref}-${i}`} className="rounded-[8px] bg-ink/[0.03] px-2 py-1.5">
                            <div className="flex flex-wrap items-center gap-1.5">
                              <span className="rounded-full bg-accent-soft px-1.5 py-0.5 text-[10px] font-medium text-accent-ink">{h.kind}</span>
                              <span className="font-mono text-[10px] text-ink-3">{h.ref}</span>
                              {h.semantic && <span className="text-[10px] text-ok-ink">{t("sémantique")}</span>}
                              {h.score != null && <span className="ml-auto font-mono text-[10px] text-ink-3">{Number(h.score).toFixed(2)}</span>}
                            </div>
                            {h.snippet && <p className="mt-1 line-clamp-2 text-[11px] text-ink-2">{h.snippet}</p>}
                          </li>
                        ))}
                      </ul>
                    </details>
                  )}
                  {runs[0] && (
                    <div className="flex flex-wrap items-center gap-2 rounded-[10px] border border-line/60 bg-ink/[0.025] px-3 py-1.5 text-xs text-ink-2">
                      <span className={cx("inline-flex items-center gap-1.5 font-medium", runs[0].status === "completed" ? "text-ok-ink" : ["failed", "cancelled"].includes(runs[0].status) ? "text-danger-ink" : runs[0].status === "running" ? "text-accent-ink" : "text-ink-2")}>
                        <Activity className="size-3.5" aria-hidden />
                        {t("Dernière exécution :")} {runs[0].status === "completed" ? t("terminée") : runs[0].status === "failed" ? t("échouée") : runs[0].status === "cancelled" ? t("annulée") : runs[0].status === "running" ? t("en cours") : runs[0].status}
                      </span>
                      <span>· {t("{count} étape(s)", { count: runs[0].steps })}</span>
                      {runs[0].model && <span className="truncate font-mono text-[11px]">· {runs[0].model}</span>}
                      {runs[0].hasCheckpoint && <Pill tone="attention">{t("Checkpoint disponible")}</Pill>}
                      <Button size="sm" variant="ghost" icon={<ListChecks className="size-3.5" />} onClick={() => void openRunSteps(runs[0].id)}>
                        {t("Voir les étapes")}
                      </Button>
                      {runs[0].status === "completed" && (
                        <Button size="sm" variant="ghost" icon={<Sparkles className="size-3.5" />} loading={learning} onClick={() => void learnProcedure(runs[0].id)}>
                          {t("Apprendre cette procédure")}
                        </Button>
                      )}
                    </div>
                  )}
                  {messages.map((m, i) => (
                    <MessageBubble key={m.id ?? i} msg={m} calls={calls} onFork={m.id != null && m.role !== "tool" ? () => void forkAtMessage(Number(m.id)) : undefined} />
                  ))}
                  {streamText && activeRun && streamRunId === activeRun.id && (
                    <div className="flex justify-start">
                      <div className="max-w-[88%] rounded-[16px] bg-surface/80 px-4 py-2.5 text-base text-ink shadow-sm">
                        <AnswerBody text={streamText} clamp={false} />
                      </div>
                    </div>
                  )}
                  {(statusLine || activeRun) && (
                    <div className="flex items-center gap-2 text-sm text-ink-2">
                      <Spinner label={t("En cours")} />
                      <span>{statusLine || t("Réflexion…")}</span>
                      {activeRun && (
                        <Button size="sm" variant="ghost" icon={<CircleStop className="size-4" />} onClick={() => void stop()}>
                          {t("Arrêter")}
                        </Button>
                      )}
                    </div>
                  )}
                  {(activeRun?.error || (runs[0]?.status === "failed" && runs[0]?.error)) && (
                    <div className="flex flex-wrap items-center gap-2 rounded-[12px] bg-danger/10 px-3 py-2 text-sm text-danger-ink">
                      <span className="min-w-0 flex-1">{activeRun?.error ?? runs[0]?.error}</span>
                      {runs[0] && ["failed", "cancelled"].includes(runs[0].status) && (
                        <Button
                          size="sm"
                          variant="secondary"
                          icon={<RefreshCw className="size-3.5" />}
                          title={runs[0].hasCheckpoint ? t("Reprise exacte depuis le dernier checkpoint") : t("Reprise de l'exécution demandée")}
                          onClick={() => void resumeRun(runs[0].id)}
                        >
                          {t("Reprendre l'exécution")}
                        </Button>
                      )}
                      {runs[0] && (
                        <Button size="sm" variant="ghost" icon={<ListChecks className="size-3.5" />} onClick={() => void openRunSteps(runs[0].id)}>
                          {t("Voir les étapes")}
                        </Button>
                      )}
                    </div>
                  )}
                  <div ref={bottomRef} />
                </div>
              )}
            </div>

            {!embedded && (
              <div className="border-t border-line/60 px-4 py-3">
                <div className="flex items-end gap-2">
                  <textarea
                    value={prompt}
                    onChange={(e) => setPrompt(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !e.shiftKey) {
                        e.preventDefault();
                        void send();
                      }
                    }}
                    rows={2}
                    placeholder={planMode ? t("Décrivez ce que l'agent doit planifier (aucune action ne sera exécutée)…") : t("Décrivez votre objectif… (Entrée pour envoyer, Maj+Entrée pour une nouvelle ligne)")}
                    className="min-h-[52px] min-w-0 flex-1 resize-y rounded-[14px] border border-line-strong bg-surface px-3 py-2 text-base text-ink placeholder:text-ink-3 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
                  />
                  <div className="flex shrink-0 flex-col gap-1.5">
                    <Button icon={<Send className="size-4" />} loading={sending} disabled={!prompt.trim() || sending} onClick={() => void send()}>
                      {t("Envoyer")}
                    </Button>
                  </div>
                </div>
                {toolbar}
              </div>
            )}
            {embedded && <div className="border-t border-line/60 px-4 py-2">{toolbar}</div>}
          </div>
        </section>
      </div>

      {stepsOpen && (
        <Dialog
          open
          onClose={() => setStepsOpen(false)}
          title={t("Étapes de l'exécution")}
          width={820}
          footer={
            <>
              <Button variant="secondary" icon={<RefreshCw className="size-4" />} loading={replaying} disabled={!stepsData?.run.id} onClick={() => void replayRun()}>{t("Rejouer cette exécution")}</Button>
              <Button onClick={() => setStepsOpen(false)}>{t("Fermer")}</Button>
            </>
          }
        >
          {stepsLoading ? (
            <div className="flex justify-center py-8"><Spinner label={t("Chargement des étapes…")} /></div>
          ) : !stepsData ? (
            <p className="text-sm text-ink-3">{t("Aucune étape disponible pour cette exécution.")}</p>
          ) : (
            <div className="flex flex-col gap-3 text-sm">
              <div className="flex flex-wrap items-center gap-2 text-xs text-ink-2">
                <Pill tone={stepsData.run.status === "completed" ? "ok" : stepsData.run.status === "failed" ? "danger" : "attention"}>{stepsData.run.status}</Pill>
                <span>{t("Modèle :")} <span className="font-mono text-ink">{stepsData.run.model ?? "—"}</span></span>
                {stepsData.run.hasCheckpoint && <Pill tone="attention">{t("Checkpoint disponible")}</Pill>}
                {stepsData.run.error && <span className="w-full text-danger-ink">{stepsData.run.error}</span>}
              </div>
              {stepsData.summary && (
                <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
                  {[
                    [t("Étapes"), String(stepsData.summary.steps)],
                    [t("Durée"), stepsData.summary.elapsedMs >= 1000 ? `${(stepsData.summary.elapsedMs / 1000).toFixed(1)} s` : `${stepsData.summary.elapsedMs} ms`],
                    [t("Outils (durée)"), `${(stepsData.summary.toolDurationMs / 1000).toFixed(1)} s`],
                    [t("Échecs"), String(stepsData.summary.failures)],
                    [t("Tokens"), String(stepsData.summary.tokens)],
                    [t("Coût estimé"), `${Number(stepsData.summary.costUsd || 0).toFixed(4)} $`],
                  ].map(([label, value]) => (
                    <div key={label} className="rounded-[10px] border border-line/60 bg-surface/60 px-2.5 py-1.5">
                      <div className="text-[10px] uppercase tracking-wide text-ink-3">{label}</div>
                      <div className="font-mono text-sm text-ink">{value}</div>
                    </div>
                  ))}
                </div>
              )}
              {stepsData.steps.length > 0 && (() => {
                const total = Math.max(1, stepsData.steps.reduce((sum, s) => sum + (s.durationMs ?? 0), 1));
                return (
                  <div>
                    <div className="mb-1 text-[11px] text-ink-3">{t("Chronologie des outils (largeur proportionnelle à la durée)")}</div>
                    <div className="flex h-4 w-full overflow-hidden rounded-full bg-ink/8">
                      {stepsData.steps.map((s, i) => (
                        <span
                          key={s.id}
                          title={`${i + 1}. ${s.tool || s.kind} · ${s.durationMs ?? 0} ms`}
                          className={cx("h-full border-r border-surface/60 last:border-r-0", s.status === "ok" ? "bg-accent/70" : s.status === "denied" || s.status === "error" ? "bg-danger/75" : "bg-attention/75")}
                          style={{ width: `${Math.max(1.5, ((s.durationMs ?? 0) / total) * 100)}%` }}
                        />
                      ))}
                    </div>
                  </div>
                );
              })()}
              {runs.length > 1 && (
                <div className="flex flex-wrap items-center gap-2 rounded-[10px] border border-line/60 bg-ink/[0.025] px-2.5 py-2 text-xs text-ink-2">
                  <span className="font-medium text-ink">{t("Comparer avec :")}</span>
                  <select value={compareRunId} onChange={(e) => void loadCompareRun(e.target.value)} aria-label={t("Comparer avec une autre exécution")} className="h-8 rounded-[8px] border border-line-strong bg-surface px-2 text-xs text-ink">
                    <option value="">{t("Aucune")}</option>
                    {runs.filter((r) => r.id !== stepsData.run.id).map((r) => (
                      <option key={r.id} value={r.id}>{formatDateTime(r.createdAt)} · {r.status} · {r.steps} {t("étape(s)")}</option>
                    ))}
                  </select>
                  {compareData && (
                    <span className="font-mono text-[11px] text-ink-3">
                      {t("Écart durée :")} {(((stepsData.summary?.elapsedMs ?? 0) - (compareData.summary?.elapsedMs ?? 0)) / 1000).toFixed(1)} s · {t("tokens :")} {(stepsData.summary?.tokens ?? 0) - (compareData.summary?.tokens ?? 0)} · {t("coût :")} {((stepsData.summary?.costUsd ?? 0) - (compareData.summary?.costUsd ?? 0)).toFixed(4)} $
                    </span>
                  )}
                </div>
              )}
              {stepsData.steps.length === 0 ? (
                <p className="rounded-[12px] border border-dashed border-line-strong p-3 text-xs text-ink-3">{t("Cette exécution n'a enregistré aucune action d'outil ou événement d'audit.")}</p>
              ) : (
                <ol className="scroll-area flex max-h-[360px] flex-col gap-2 pr-1">
                  {stepsData.steps.map((s, i) => (
                    <li key={s.id} className="flex flex-col gap-1 rounded-[10px] border border-line/60 bg-surface/60 p-2.5 text-xs">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="inline-flex size-5 shrink-0 items-center justify-center rounded-full bg-ink/8 font-mono text-[10px] text-ink-2">{i + 1}</span>
                        <span className="font-medium text-ink">{s.tool || s.kind}</span>
                        <span className="rounded-full bg-ink/6 px-1.5 py-0.5 text-[10px] text-ink-3">{s.kind}</span>
                        <Pill tone={s.status === "ok" ? "ok" : s.status === "denied" || s.status === "error" ? "danger" : "attention"}>{s.status}</Pill>
                        {s.durationMs != null && <span className="font-mono text-[10px] text-ink-3">{s.durationMs} ms</span>}
                        <span className="ml-auto font-mono text-[10px] text-ink-3">{formatDateTime(s.ts)}</span>
                      </div>
                      {s.decision && <div className="text-[11px] text-ink-3">{t("Décision :")} {s.decision}</div>}
                      {s.result && <div className="whitespace-pre-wrap break-words text-[11px] text-ink-2">{String(s.result).slice(0, 600)}</div>}
                    </li>
                  ))}
                </ol>
              )}
              {compareData && compareData.steps.length > 0 && (
                <details className="rounded-[10px] border border-line/60 p-2 text-xs text-ink-2">
                  <summary className="cursor-pointer font-medium text-ink">{t("Étapes de l'exécution comparée ({count})", { count: compareData.steps.length })}</summary>
                  <ol className="mt-2 flex flex-col gap-1">
                    {compareData.steps.slice(0, 40).map((s, i) => (
                      <li key={s.id} className="flex flex-wrap items-center gap-2">
                        <span className="font-mono text-[10px] text-ink-3">{i + 1}.</span>
                        <span className="font-medium text-ink">{s.tool || s.kind}</span>
                        <Pill tone={s.status === "ok" ? "ok" : "danger"}>{s.status}</Pill>
                        <span className="font-mono text-[10px] text-ink-3">{s.durationMs ?? 0} ms</span>
                      </li>
                    ))}
                  </ol>
                </details>
              )}
            </div>
          )}
        </Dialog>
      )}
      <Confirm
        open={!!deleteId}
        title={t("Supprimer cette conversation ?")}
        body={t("Les messages et l'historique d'exécution associés seront effacés.")}
        confirmLabel={t("Supprimer")}
        danger
        onCancel={() => setDeleteId(null)}
        onConfirm={() => deleteId && void removeSession(deleteId)}
      />
    </div>
  );
}
