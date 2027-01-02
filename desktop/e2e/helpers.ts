import type { Page } from "@playwright/test";

/**
 * Deterministic in-memory Tauri bridge for Playwright E2E tests.
 * The real renderer bundle, React components, i18n and routing run in Chromium; only the
 * `muse_cmd` boundary is replaced by this mock (injected before the bundle starts).
 */

export interface MockOptions {
  route?: string;
  connectors?: Record<string, unknown>[];
  spaces?: Record<string, unknown>[];
  audit?: Record<string, unknown>[];
  backups?: Record<string, unknown>[];
  sessions?: Record<string, unknown>[];
  assets?: Record<string, unknown>[];
  collections?: Record<string, unknown>[];
  workflows?: Record<string, unknown>[];
  memories?: Record<string, unknown>[];
  messages?: Record<string, Record<string, unknown>[]>;
  runs?: Record<string, Record<string, unknown>[]>;
  browserStatus?: Record<string, unknown>;
  voiceStatus?: Record<string, unknown>;
  serviceStatus?: Record<string, unknown>;
  agentSettings?: Record<string, unknown>;
  approvals?: Record<string, unknown>[];
  ideas?: Record<string, unknown>[];
  goals?: Record<string, unknown>[];
  sentinelCapabilities?: Record<string, unknown>[];
  skills?: Record<string, unknown>[];
  agentProfiles?: Record<string, unknown>[];
  evalCases?: Record<string, unknown>[];
  evalResults?: Record<string, unknown>[];
  vaultStatus?: Record<string, unknown>;
  vaultSecrets?: Record<string, unknown>[];
  vaultPassphrase?: string;
}

const SETTINGS = {
  onboardingStep: 4,
  riskAccepted: true,
  libraryDir: "/home/test/Pictures/Wroom",
  perAccountConcurrency: 1,
  globalConcurrency: 2,
  preSubmitRetries: 2,
  notifications: false,
  launchAtLogin: false,
  displayMode: "auto",
  theme: "system",
  lastRoute: "/studio",
  closeToTrayExplained: true,
  apiEnabled: true,
  apiPort: 47821,
  apiAccess: "local",
  apiNamedHost: "",
  apiDomainEnabled: false,
  apiDomainHost: "",
  apiDomainProxy: "managed",
  extendMaxSteps: 6,
  bridgeHttpEnabled: true,
  concurrencyUiPages: 2,
  language: "fr",
  updateCheck: false,
  computerEnabled: false,
  computerScope: "ask",
};

const CONNECTOR_KINDS = [
  {
    kind: "webhook",
    label: "Webhook",
    description: "Poster un message vers un webhook (n8n, Make, Zapier…).",
    fields: [
      { name: "url", label: "URL du webhook", required: true, type: "text" },
      { name: "secret", label: "Secret (optionnel)", secret: true, type: "text" },
    ],
  },
  {
    kind: "telegram",
    label: "Telegram",
    description: "Bot Telegram (BotFather).",
    fields: [
      { name: "token", label: "Jeton du bot", secret: true, required: true },
      { name: "chatId", label: "Chat ID par défaut" },
    ],
  },
];

const AGENT_SETTINGS = {
  maxSteps: 30,
  heartbeatEnabled: false,
  heartbeatIntervalMin: 60,
  heartbeatQuietStart: "22:00",
  heartbeatQuietEnd: "08:00",
  searxUrl: "",
  modelRouting: "auto",
  ragAutoContext: true,
  autoResumeInterrupted: true,
  embeddingModel: "nomic-embed-text",
  voiceModelPath: "",
  voicePiperModel: "",
  voiceLang: "fr",
  voiceRate: "1.0",
  voiceName: "",
  browserPort: 9333,
  allowUnsandboxed: false,
  allowPrivateNetwork: false,
  retentionDays: 90,
  memoryReflection: true,
  autoLearnSkills: true,
  maxTokensPerRun: 120000,
  contextCompaction: true,
  contextMaxTokens: 24000,
  utilityModel: "",
  purchaseGuard: true,
  blockedDomains: "",
  egressAllowedDomains: "",
  egressBlockedMethods: "",
  egressDomainMethods: "",
  egressMaxResponseMb: 64,
  egressBlockExecutables: true,
  injectionStrict: false,
  injectionExtraPatterns: "",
  injectionWatchedTools: "",
  budgetRules: "",
  egressProxyUrl: "http://127.0.0.1:39833",
  egressProxyRunning: true,
  assistantName: "Wroom",
  assistantPersonality: "",
  userLocation: "",
  userLat: "",
  userLon: "",
  userLocationSource: "",
  userLocationResolvedAt: "",
  userPreferences: "",
  userInterests: "",
  notifyPush: true,
  notifyTelegram: false,
  notifyWhatsapp: false,
  reasoningEffort: "auto",
  pricingOverrides: "",
  autoBackup: true,
  backupIntervalHours: 24,
  backupRetentionDays: 14,
  backupMaxCount: 20,
  autoRepair: true,
  sessionMaxTokens: 0,
  sessionMaxCostUsd: 0,
  workspaceMaxFileMb: 64,
  workspaceMaxTotalMb: 512,
  auditCheckpointEnabled: true,
  auditCheckpointIntervalHours: 24,
  backupHasPassphrase: false,
  inboundWebhookSecret: "whsec_e2e_test",
};

function buildOptions(opts: MockOptions) {
  const route = opts.route ?? "/studio";
  const now = Date.now();
  return {
    route,
    snapshot: {
      accounts: [],
      proxies: [],
      batches: [],
      settings: { ...SETTINGS, lastRoute: route },
      engine: {
        connected: true,
        uiChangedKinds: [],
        vibesUiChanged: false,
        diskFreeBytes: 100 * 1024 * 1024 * 1024,
        diskState: "ok",
        gpuCompositing: true,
        osTransparency: true,
        osReducedMotion: false,
        version: "0.24.0",
        secretStore: { level: "os", backend: "gnome_libsecret", unreadable: 0 },
      },
      capabilities: {
        "image.text": true,
        "image.reference": true,
        "video.text": true,
        "video.reference": true,
        "chat.text": true,
        "muse.video.extend": true,
        "vibes.video.text": false,
        "vibes.video.reference": false,
        "vibes.video.extend": false,
      },
      counts: { unfinished: 0, review: 0, failedUnseen: 0 },
      chains: [],
      recovered: null,
      rev: 1,
      providers: [
        {
          id: "ollama",
          kind: "ollama",
          label: "Ollama (local)",
          baseUrl: "http://127.0.0.1:11434",
          hasKey: false,
          keyHint: null,
          chatModel: "gemma4:e2b",
          imageModel: "",
          videoModel: "",
          availableModels: ["gemma4:e2b"],
          enabled: true,
          state: "ready",
          lastCheckAt: now,
          lastError: null,
          latencyMs: 12,
          rev: 1,
        },
      ],
      employees: [],
      characters: [],
      promptPresets: [],
      savedViews: [],
      api: {
        enabled: true,
        port: 47821,
        access: "local",
        listening: true,
        localUrl: "http://127.0.0.1:47821/v1",
        lanUrls: [],
        error: null,
        suggestedPort: null,
        namedHost: "",
        tunnel: { state: "off", progress: null, url: null, error: null, since: null, attempt: 0, hasToken: false },
        domain: { enabled: false, host: "", state: "off", steps: [], error: null },
        urls: [],
        keys: [],
        oauth: { clients: [], pending: [] },
      },
    },
    connectors: opts.connectors ?? [],
    spaces: opts.spaces ?? [],
    audit: opts.audit ?? [],
    backups: opts.backups ?? [],
    collections: opts.collections ?? [],
    workflows: opts.workflows ?? [],
    memories: opts.memories ?? [],
    sessions: opts.sessions ?? [],
    assets: opts.assets ?? [],
    messages: opts.messages ?? {},
    runs: opts.runs ?? {},
    approvals: opts.approvals ?? [],
    ideas: opts.ideas ?? [],
    goals: opts.goals ?? [],
    sentinelCaps: opts.sentinelCapabilities ?? [],
    agentProfiles: opts.agentProfiles ?? [],
    evalCases: opts.evalCases ?? [],
    evalResults: opts.evalResults ?? [],
    vaultConnections: {
      available: true,
      mode: "standard",
      locked: false,
      autoLockMinutes: 15,
      backend: "os",
      keyring: true,
      path: "/home/test/.config/wroom/connections-vault.json",
      entries: (opts.vaultSecrets ?? []).length,
      vaultEntries: (opts.vaultSecrets ?? []).filter((v) => v.scope !== "system").length,
      systemEntries: (opts.vaultSecrets ?? []).filter((v) => v.scope === "system").length,
      updatedAt: Date.now(),
      warning: null,
      ...(opts.vaultStatus ?? {}),
    },
    vaultSecrets: opts.vaultSecrets ?? [],
    vaultPassphrase: opts.vaultPassphrase ?? "phrase-de-test",
    jobs: [] as Record<string, unknown>[],
    tools: [
      { name: "web_fetch", description: "Lire une page web", policy: "allow" },
      { name: "run_shell", description: "Exécuter une commande", policy: "ask" },
    ],
    skills: opts.skills ?? [],
    mcpServers: [] as Record<string, unknown>[],
    connectorKinds: CONNECTOR_KINDS,
    agentSettings: { ...AGENT_SETTINGS, ...(opts.agentSettings ?? {}) },
    browserStatus: opts.browserStatus ?? {
      running: false,
      paused: false,
      visible: false,
      port: 9333,
      binary: "chromium",
      browser: null,
      url: null,
      title: null,
      hasChromium: true,
    },
    voiceStatus: opts.voiceStatus ?? {
      whisperBinary: "whisper-cli",
      ttsBinary: "espeak-ng",
      recorderBinary: "pw-record",
      piperBinary: null,
      piperModel: null,
      canSpeakPiper: false,
      canSpeak: true,
      canRecord: true,
      canTranscribe: true,
      modelPath: "/models/ggml-base.bin",
      defaultModelPath: "/models/ggml-base.bin",
      bargeInAvailable: true,
    },
    serviceStatus: opts.serviceStatus ?? {
      installed: true,
      enabled: true,
      active: true,
      state: "active",
      enabledState: "enabled",
      unitPath: "/home/test/.config/systemd/user/wroom.service",
      background: true,
    },
    tunnelStatus: { running: false, url: "", kind: "", note: "", hasCloudflared: true, hasTailscale: false },
    spacesState: {},
    workspaceFiles: [
      { path: "docs/note.txt", bytes: 42, updatedAt: now, versions: 2 },
      { path: "rapport.md", bytes: 84, updatedAt: now, versions: 1 },
    ],
    workspaceHistory: {
      "docs/note.txt": [
        { id: 2, bytes: 42, sha256: "abcdef1234567890abcdef", createdAt: now },
        { id: 1, bytes: 30, sha256: "123456abcdef7890abcdef", createdAt: now - 60000 },
      ],
    },
    vaultEnabled: false,
    characters: [],
    promptPresets: [],
    savedViews: [],
  };
}

export type E2EStateOptions = ReturnType<typeof buildOptions>;

export async function installMock(page: Page, opts: MockOptions = {}): Promise<void> {
  const options = buildOptions(opts);
  await page.addInitScript((initial) => {
    type Any = any;
    const w = window as Any;
    // Keep a mutable copy; test code can inspect/mutate it via window.__WROOM_E2E__.state.
    const state: Any = JSON.parse(JSON.stringify(initial));
    const calls: Any[] = [];
    const listeners = new Set<(batch: Any[]) => void>();
    let seq = 1;
    const ok = (data: Any) => ({ ok: true, data });
    const fail = (error: string) => ({ ok: false, error });
    const clone = (v: Any) => JSON.parse(JSON.stringify(v));

    function baseSettings() {
      return { ...state.agentSettings };
    }

    function newJob(input: Any) {
      const now = Date.now();
      return {
        id: `job_e2e_${seq++}`,
        batchId: null,
        kind: input.kind ?? "image",
        mode: input.mode ?? "text",
        prompt: input.prompt ?? "",
        referenceIds: input.referenceIds ?? [],
        accountPref: input.accountPref ?? "",
        accountId: null,
        state: "queued",
        stateUntil: null,
        priority: 0,
        attemptNo: 0,
        downloadAttempts: 0,
        errorClass: null,
        errorMessage: null,
        remoteRef: null,
        submitIntentAt: null,
        acceptedAt: null,
        clientRequestId: input.clientRequestId ?? null,
        apiKeyId: null,
        site: "muse",
        operation: "generate",
        boundAccountId: null,
        sourceAssetId: null,
        chainId: null,
        stepIndex: null,
        extendMode: null,
        directive: null,
        execPath: null,
        resultText: null,
        resultTextTruncated: false,
        outputsTruncated: false,
        conversationId: null,
        compareId: input.compareId ?? null,
        providerId: input.providerId ?? null,
        model: input.model ?? null,
        createdAt: now,
        updatedAt: now,
        startedAt: null,
        completedAt: null,
        seq: seq++,
        rev: 1,
      };
    }

    function handle(command: string, input: Any): Any {
      const inp = input ?? {};
      switch (command) {
        case "app.snapshot":
          return ok(clone(state.snapshot));
        case "app.setRoute":
          state.snapshot.settings.lastRoute = inp.route ?? "/studio";
          return ok({});
        case "app.markReady":
          return ok({});
        case "job.query":
          return ok({ items: clone(state.jobs), nextCursor: null, total: state.jobs.length });
        case "library.query": {
          let list = (state.assets as Any[]).filter((a) => !a.trashedAt);
          if (inp.kind) list = list.filter((a) => a.kind === inp.kind);
          if (inp.collectionId) list = list.filter((a) => inp.collectionId === "__none" ? !a.collectionId : a.collectionId === inp.collectionId);
          if (inp.tag) list = list.filter((a) => (a.tags ?? []).some((x: string) => x.toLowerCase() === String(inp.tag).toLowerCase()));
          if (inp.search) list = list.filter((a) => String(a.prompt ?? "").toLowerCase().includes(String(inp.search).toLowerCase()));
          const byNewest = (a: Any, b: Any) => Number(b.createdAt ?? 0) - Number(a.createdAt ?? 0);
          switch (inp.sort) {
            case "oldest": list = [...list].sort((a, b) => byNewest(b, a)); break;
            case "largest": list = [...list].sort((a, b) => Number(b.bytes ?? 0) - Number(a.bytes ?? 0) || byNewest(a, b)); break;
            case "smallest": list = [...list].sort((a, b) => Number(a.bytes ?? 0) - Number(b.bytes ?? 0) || byNewest(a, b)); break;
            case "longest": list = [...list].sort((a, b) => Number(b.durationMs ?? 0) - Number(a.durationMs ?? 0) || byNewest(a, b)); break;
            case "shortest": list = [...list].sort((a, b) => Number(a.durationMs ?? 0) - Number(b.durationMs ?? 0) || byNewest(a, b)); break;
            default: list = [...list].sort(byNewest);
          }
          return ok({ items: clone(list), nextCursor: null, total: list.length });
        }
        case "library.facets": {
          const tags: Record<string, number> = {};
          for (const a of (state.assets as Any[]).filter((x) => !x.trashedAt)) {
            for (const tg of (a.tags ?? [])) tags[tg] = (tags[tg] ?? 0) + 1;
          }
          return ok({
            batches: [], accounts: [],
            collections: (state.collections as Any[]).map((c) => ({ ...c, count: (state.assets as Any[]).filter((a) => !a.trashedAt && a.collectionId === c.id).length })),
            tags: Object.entries(tags).map(([tag, count]) => ({ tag, count })),
          });
        }
        case "library.get":
          return ok(clone(state.assets.find((a: Any) => a.id === inp.assetId) ?? null));
        case "library.collections":
          return ok({ items: clone(state.collections) });
        case "library.collectionSave": {
          const name = String(inp.name ?? "").trim();
          const existing = (state.collections as Any[]).find((c) => c.id === inp.id);
          if (existing) { existing.name = name; return ok({ collection: clone(existing) }); }
          const c = { id: `col_e2e_${seq++}`, name, createdAt: Date.now(), updatedAt: Date.now() };
          state.collections.push(c);
          return ok({ collection: clone(c) });
        }
        case "library.collectionDelete":
          state.collections = (state.collections as Any[]).filter((c) => c.id !== inp.id);
          for (const a of state.assets as Any[]) if (a.collectionId === inp.id) a.collectionId = null;
          return ok({ deleted: true, assetsUpdated: 0 });
        case "library.setMeta": {
          const ids = new Set(inp.assetIds ?? []);
          const updated: Any[] = [];
          for (const a of state.assets as Any[]) {
            if (!ids.has(a.id)) continue;
            if (Array.isArray(inp.tags)) a.tags = inp.tags;
            if (Object.prototype.hasOwnProperty.call(inp, "collectionId")) a.collectionId = inp.collectionId || null;
            updated.push(clone(a));
            emit("asset", clone(a));
          }
          return ok({ updated: updated.length, assets: updated });
        }
        case "library.duplicates": {
          const map = new Map<string, Any[]>();
          for (const a of (state.assets as Any[]).filter((x) => !x.trashedAt)) {
            if (!a.sha256) continue;
            map.set(a.sha256, [...(map.get(a.sha256) ?? []), a]);
          }
          const groups = [...map.entries()].filter(([, list]) => list.length > 1).map(([sha256, items]) => ({ sha256, count: items.length, items: clone(items) }));
          return ok({ groups, duplicateCount: groups.reduce((n, g) => n + g.count - 1, 0) });
        }
        case "library.metadata": {
          const a = (state.assets as Any[]).find((x) => x.id === inp.assetId);
          return ok({ asset: clone(a ?? null), file: { filename: a?.path?.split("/").pop() ?? "fichier.png", bytes: a?.bytes ?? 0, width: a?.width ?? 0, height: a?.height ?? 0, sha256: a?.sha256 ?? "", exists: true }, exif: [{ tag: "Make", value: "WroomCam" }, { tag: "Model", value: "E2E-1" }] });
        }
        case "library.exportZip":
          return ok({ path: "/home/test/.local/share/wroom/exports/wroom-export-e2e.zip", count: (inp.assetIds ?? []).length, bytes: 4096 });
        case "image.edit": {
          const a = (state.assets as Any[]).find((x) => x.id === inp.assetId) ?? {};
          const edited = { ...clone(a), id: `ast_edit_${seq++}`, sha256: `edited-sha-${seq}`, prompt: `Image éditée — ${a.prompt ?? ""}`, width: inp.width ?? a.width ?? 100, height: inp.height ?? a.height ?? 100, parentAssetId: a.id };
          state.assets.push(edited);
          emit("asset", clone(edited));
          return ok({ asset: clone(edited) });
        }
        case "image.retouch": {
          const a = (state.assets as Any[]).find((x) => x.id === inp.assetId) ?? {};
          const edited = { ...clone(a), id: `ast_retouch_${seq++}`, sha256: `retouch-sha-${seq}`, prompt: `Retouche — ${a.prompt ?? ""}`, parentAssetId: a.id };
          state.assets.push(edited);
          emit("asset", clone(edited));
          return ok({ asset: clone(edited) });
        }
        case "image.upscale": {
          const a = (state.assets as Any[]).find((x) => x.id === inp.assetId) ?? {};
          const f = Number(inp.factor) || 2;
          const edited = { ...clone(a), id: `ast_up_${seq++}`, sha256: `up-sha-${seq}`, prompt: `Upscale — ${a.prompt ?? ""}`, width: Math.round((a.width ?? 100) * f), height: Math.round((a.height ?? 100) * f), parentAssetId: a.id };
          state.assets.push(edited);
          emit("asset", clone(edited));
          return ok({ asset: clone(edited) });
        }
        case "image.socialPreset": {
          const a = (state.assets as Any[]).find((x) => x.id === inp.assetId) ?? {};
          const dims: Record<string, [number, number]> = { instagram_post: [1080, 1080], instagram_story: [1080, 1920], instagram_reel: [1080, 1920], tiktok: [1080, 1920], youtube_thumb: [1280, 720], youtube_video: [1920, 1080], x_post: [1600, 900], facebook_post: [1200, 630], linkedin_post: [1200, 627], pinterest_pin: [1000, 1500] };
          const [w, h] = dims[String(inp.preset)] ?? [1080, 1080];
          const edited = { ...clone(a), id: `ast_social_${seq++}`, sha256: `social-sha-${seq}`, prompt: `Format réseau (${inp.preset}) — ${a.prompt ?? ""}`, width: w, height: h, mime: "image/jpeg", parentAssetId: a.id };
          state.assets.push(edited);
          emit("asset", clone(edited));
          return ok({ asset: clone(edited), preset: { key: inp.preset, width: w, height: h } });
        }
        case "reference.fromAsset": {
          const a = (state.assets as Any[]).find((x) => x.id === inp.assetId) ?? {};
          return ok({ id: `ref_e2e_${seq++}`, url: `/ref/${a.id ?? "x"}`, name: String(a.path ?? "image.png").split("/").pop(), width: a.width ?? 100, height: a.height ?? 80, mime: a.mime ?? "image/png" });
        }
        case "character.list":
          return ok({ items: clone(state.characters ?? []) });
        case "character.save": {
          const existing = (state.characters as Any[]).find((c) => c.id === inp.id);
          const now = Date.now();
          let saved: Any;
          if (existing) {
            Object.assign(existing, { name: inp.name, description: inp.description ?? "", style: inp.style ?? "", negative: inp.negative ?? "", referenceAssetId: inp.referenceAssetId ?? null, updatedAt: now });
            saved = existing;
          } else {
            saved = { id: `chr_e2e_${seq++}`, name: inp.name, description: inp.description ?? "", style: inp.style ?? "", negative: inp.negative ?? "", referenceAssetId: inp.referenceAssetId ?? null, createdAt: now, updatedAt: now };
            state.characters.push(saved);
          }
          emit("characters", clone(state.characters));
          return ok({ character: clone(saved), items: clone(state.characters) });
        }
        case "character.delete":
          state.characters = (state.characters as Any[]).filter((c) => c.id !== inp.id);
          emit("characters", clone(state.characters));
          return ok({ deleted: true, items: clone(state.characters) });
        case "promptPreset.list":
          return ok({ items: clone(state.promptPresets ?? []) });
        case "promptPreset.save": {
          const existing = (state.promptPresets as Any[]).find((p) => p.id === inp.id);
          const now = Date.now();
          let saved: Any;
          if (existing) {
            Object.assign(existing, { title: inp.title, prompt: inp.prompt, kind: inp.kind ?? "image", tags: inp.tags ?? "", favorite: inp.favorite ?? existing.favorite ?? false, updatedAt: now });
            saved = existing;
          } else {
            saved = { id: `prs_e2e_${seq++}`, title: inp.title, prompt: inp.prompt, kind: inp.kind ?? "image", tags: inp.tags ?? "", favorite: !!inp.favorite, createdAt: now, updatedAt: now };
            state.promptPresets.push(saved);
          }
          emit("promptPresets", clone(state.promptPresets));
          return ok({ preset: clone(saved), items: clone(state.promptPresets) });
        }
        case "promptPreset.delete":
          state.promptPresets = (state.promptPresets as Any[]).filter((p) => p.id !== inp.id);
          emit("promptPresets", clone(state.promptPresets));
          return ok({ deleted: true, items: clone(state.promptPresets) });
        case "promptPreset.favorite": {
          const p = (state.promptPresets as Any[]).find((x) => x.id === inp.id);
          if (p) { p.favorite = !!inp.value; p.updatedAt = Date.now(); }
          emit("promptPresets", clone(state.promptPresets));
          return ok({ preset: clone(p ?? null), items: clone(state.promptPresets) });
        }
        case "library.views": {
          const items = [...(state.savedViews as Any[])].sort((a, b) => Number(b.updatedAt ?? 0) - Number(a.updatedAt ?? 0));
          return ok({ items: clone(items) });
        }
        case "library.viewSave": {
          const existing = (state.savedViews as Any[]).find((v) => v.id === inp.id);
          const now = Date.now();
          let saved: Any;
          if (existing) {
            Object.assign(existing, { name: inp.name, filter: clone(inp.filter ?? {}), updatedAt: now });
            saved = existing;
          } else {
            saved = { id: `view_e2e_${seq++}`, name: inp.name, filter: clone(inp.filter ?? {}), createdAt: now, updatedAt: now };
            state.savedViews.push(saved);
          }
          const items = [...(state.savedViews as Any[])].sort((a, b) => Number(b.updatedAt ?? 0) - Number(a.updatedAt ?? 0));
          emit("savedViews", clone(items));
          return ok({ view: clone(saved), items: clone(items) });
        }
        case "library.viewDelete":
          state.savedViews = (state.savedViews as Any[]).filter((v) => v.id !== inp.id);
          emit("savedViews", clone(state.savedViews));
          return ok({ deleted: true, items: clone(state.savedViews) });
        case "library.reveal":
          return ok({});
        case "agent.runResume":
          return ok({ runId: `run_resume_${seq++}`, sessionId: inp.sessionId ?? "ses_e2e_1", resumedFrom: inp.runId });
        case "agent.runSteps": {
          let found: Any = null;
          for (const list of Object.values((state.runs as Any) ?? {})) {
            const hit = (list as Any[]).find((r) => r.id === inp.runId);
            if (hit) found = hit;
          }
          const sid = found?.sessionId ?? "ses_e2e_1";
          const steps = state.audit?.length
            ? clone(state.audit)
            : [{ id: 1, ts: Date.now(), runId: inp.runId, sessionId: sid, kind: "tool", tool: "web_search", arguments: { query: "test" }, decision: "allow", status: "ok", result: "Résultat de recherche", durationMs: 120 }];
          const summary = { steps: steps.length, toolDurationMs: 120, elapsedMs: 1500, failures: steps.filter((s: Any) => s.status !== "ok").length, tokens: found?.tokens ?? 420, costUsd: 0.0012, model: found?.model ?? "modele-test" };
          return ok({ run: found ?? { id: inp.runId, sessionId: sid, goal: "", status: "failed", steps: 1, createdAt: Date.now() }, steps, hasCheckpoint: !!found?.hasCheckpoint, summary });
        }
        case "agent.routingStatus": {
          const providers = ((state.snapshot as Any)?.providers ?? []).filter((p: Any) => p.enabled).map((p: Any, i: number) => ({ id: p.id, label: p.label, kind: p.kind, model: p.chatModel ?? "modele-test", state: "ready", rank: i + 1, inCooldown: false, failures: 0, calls: 2, avgLatencyMs: 420 + i * 100, lastLatencyMs: 400, probeLatencyMs: 380 }));
          return ok({ preference: state.agentSettings.modelRouting ?? "auto", providers: providers.length ? providers : [{ id: "p_local", label: "Ollama local", kind: "ollama", model: "gemma4:e2b", state: "ready", rank: 1, inCooldown: false, failures: 0, calls: 2, avgLatencyMs: 420 }] });
        }
        case "agent.localSearch":
          return ok({ items: [{ kind: "workspace", ref: "notes/plan.md", title: "notes/plan.md", snippet: "Budget projet Alpha", score: 0.8 }], count: 1 });
        case "agent.ragStatus":
          return ok({ total: 3, workspace: 2, library: 1, embeddingModel: "nomic-embed-text", lastIndexedAt: Date.now() - 60000, autoIndex: true, autoContext: true, lastIndexed: { indexed: 2, removed: 0, pending: 0, total: 3, embedded: true, chunks: 3 } });
        case "agent.ragIndex":
          return ok({ indexed: 2, removed: 0, pending: 0, total: 5, embedded: true, chunks: 5 });
        case "agent.learnSkill": {
          const name = inp.name ? String(inp.name) : "proc_test_e2e";
          const id = `skl_proc_${seq++}`;
          const now = Date.now();
          const skill = { id, name, description: "Procédure apprise — test", language: "procedure", code: "## Objectif\nTest", enabled: true, source: "learned", sourceRunId: inp.runId ?? null, usageCount: 0, successCount: 0, failureCount: 0, lastUsedAt: null, version: 1, createdAt: now, updatedAt: now };
          state.skills.push(skill);
          emit("skill", { action: "learned", skill: clone(skill) });
          return ok({ id, name, language: "procedure", usedModel: false, instructions: "## Objectif\nTest", skill: clone(skill) });
        }
        case "goal.list":
          return ok({ items: clone(state.goals) });
        case "goal.save": {
          const now = Date.now();
          let goal = (state.goals as Any[]).find((g) => g.id === inp.id);
          if (!goal) {
            goal = { id: `goal_e2e_${seq++}`, createdAt: now, autonomy: "manual", orchestrating: false, tasks: [], milestones: (inp.milestones ?? []).map((m: Any) => ({ text: String(m), done: false })) };
            state.goals.push(goal);
          }
          Object.assign(goal, { title: inp.title, description: inp.description ?? "", status: inp.status ?? "active", progress: inp.progress ?? 0, updatedAt: now });
          if (Array.isArray(inp.milestones)) goal.milestones = inp.milestones.map((m: Any) => ({ text: String(m), done: false }));
          return ok({ id: goal.id, goal: clone(goal) });
        }
        case "goal.remove":
          state.goals = (state.goals as Any[]).filter((g) => g.id !== inp.id);
          return ok({ deleted: true });
        case "goal.run": {
          const sid = `ses_goal_${seq++}`;
          return ok({ runId: `run_${seq++}`, sessionId: sid });
        }
        case "goal.tasks":
          return ok({ items: clone((state.goals as Any[]).find((g) => g.id === inp.id)?.tasks ?? []) });
        case "goal.plan": {
          const goal = (state.goals as Any[]).find((g) => g.id === inp.id);
          if (!goal) return fail("Objectif introuvable.");
          const ids = [0, 1, 2].map(() => `gt_e2e_${seq++}`);
          goal.tasks = [
            { id: ids[0], goalId: goal.id, title: "Rechercher les visuels existants", prompt: "Lister les visuels Aube dans la Bibliothèque", dependsOn: [], status: "todo", agentId: null, runId: null, sessionId: null, result: null, error: null, position: 0, createdAt: Date.now(), updatedAt: Date.now() },
            { id: ids[1], goalId: goal.id, title: "Générer le packshot Aube", prompt: "Créer un packshot doré et le retoucher au format Instagram", dependsOn: [ids[0]], status: "todo", agentId: null, runId: null, sessionId: null, result: null, error: null, position: 1, createdAt: Date.now(), updatedAt: Date.now() },
            { id: ids[2], goalId: goal.id, title: "Préparer la publication", prompt: "Rédiger la légende et demander accord avant publication", dependsOn: [ids[1]], status: "todo", agentId: null, runId: null, sessionId: null, result: null, error: null, position: 2, createdAt: Date.now(), updatedAt: Date.now() },
          ];
          goal.progress = 0;
          emit("goal.task", { goalId: goal.id, action: "planned" });
          return ok({ items: clone(goal.tasks), goal: clone(goal) });
        }
        case "goal.tasksSet": {
          const goal = (state.goals as Any[]).find((g) => g.id === inp.id);
          if (!goal) return fail("Objectif introuvable.");
          if ((goal.tasks ?? []).some((t: Any) => t.status === "running")) return fail("Impossible de replanifier : une tâche est en cours d'exécution.");
          const raw = Array.isArray(inp.tasks) ? (inp.tasks as Any[]) : [];
          const ids = raw.map(() => `gt_e2e_${seq++}`);
          goal.tasks = raw.map((t, i) => ({
            id: ids[i], goalId: goal.id, title: String(t.title ?? ""), prompt: String(t.prompt || t.title || ""),
            dependsOn: (t.dependsOn ?? []).map((n: Any) => ids[Number(n)]).filter(Boolean),
            agentId: t.agentId ?? null,
            status: "todo", runId: null, sessionId: null, result: null, error: null, position: i, createdAt: Date.now(), updatedAt: Date.now(),
          }));
          goal.progress = 0;
          emit("goal.task", { goalId: goal.id, action: "planned" });
          return ok({ items: clone(goal.tasks), goal: clone(goal) });
        }
        case "goal.orchestrate": {
          const goal = (state.goals as Any[]).find((g) => g.id === inp.id);
          if (!goal) return fail("Objectif introuvable.");
          const autonomy = inp.autonomy === "auto" ? "auto" : "manual";
          const orchestrating = inp.orchestrating !== undefined ? !!inp.orchestrating : !!goal.orchestrating;
          if (orchestrating && !(goal.tasks ?? []).length) return fail("Ajoutez d'abord un plan de tâches à cet objectif.");
          if (orchestrating && goal.status !== "active") return fail("Réactivez l'objectif avant de l'orchestrer.");
          goal.autonomy = autonomy;
          goal.orchestrating = orchestrating;
          emit("goal.task", { goalId: goal.id, action: "orchestration" });
          return ok({ goal: clone(goal), orchestrating, autonomy });
        }
        case "goal.taskRun": {
          let goal: Any = null; let task: Any = null;
          for (const g of state.goals as Any[]) {
            const hit = (g.tasks ?? []).find((t: Any) => t.id === inp.id);
            if (hit) { goal = g; task = hit; break; }
          }
          if (!goal || !task) return fail("Tâche introuvable.");
          const sid = task.sessionId ?? `ses_goal_${seq++}`;
          const rid = `run_goal_${seq++}`;
          task.status = "running";
          task.runId = rid;
          task.sessionId = sid;
          task.error = null;
          emit("goal.task", { goalId: goal.id, action: "started", task: clone(task), goal: clone(goal) });
          return ok({ runId: rid, sessionId: sid, task: clone(task), goal: clone(goal) });
        }
        case "goal.taskRetry": {
          let goal: Any = null; let task: Any = null;
          for (const g of state.goals as Any[]) {
            const hit = (g.tasks ?? []).find((t: Any) => t.id === inp.id);
            if (hit) { goal = g; task = hit; break; }
          }
          if (!goal || !task) return fail("Tâche introuvable.");
          task.status = "todo";
          task.runId = null;
          task.error = null;
          task.result = null;
          emit("goal.task", { goalId: goal.id, action: "retry", task: clone(task), goal: clone(goal) });
          return ok({ task: clone(task), goal: clone(goal) });
        }
        case "sentinel.list":
          return ok({ items: clone(state.sentinelCaps) });
        case "sentinel.create": {
          const now = Date.now();
          const tool = String(inp.tool ?? "");
          const ttlHours = inp.ttlHours === null || inp.ttlHours === undefined ? null : Number(inp.ttlHours);
          const cap = {
            id: `cap_e2e_${seq++}`, tool, site: String(inp.site ?? "").replace(/^https?:\/\//, "").replace(/^www\./, "").replace(/\/.*$/, "").toLowerCase(),
            label: String(inp.label ?? "") || `Capacité ${tool}`, maxUses: Number(inp.maxUses ?? 0), used: 0,
            remaining: Number(inp.maxUses ?? 0) === 0 ? null : Number(inp.maxUses ?? 0),
            expiresAt: ttlHours ? now + ttlHours * 3600000 : null, revokedAt: null, createdAt: now, active: true,
            risk: tool === "*" ? "external" : ["web_fetch", "library_search", "media_job_status", "read_file"].includes(tool) ? "read" : ["run_shell", "run_python"].includes(tool) ? "system" : ["generate_image", "generate_video", "write_file"].includes(tool) ? "write" : "external",
            sensitive: tool !== "web_fetch" && tool !== "library_search" && tool !== "media_job_status" && tool !== "read_file",
          };
          state.sentinelCaps.unshift(cap);
          emit("capability", { action: "created", capability: clone(cap) });
          return ok({ capability: clone(cap), items: clone(state.sentinelCaps) });
        }
        case "sentinel.revoke": {
          const cap = (state.sentinelCaps as Any[]).find((c) => c.id === inp.id);
          if (!cap) return ok({ revoked: false, items: clone(state.sentinelCaps) });
          cap.revokedAt = Date.now();
          cap.active = false;
          emit("capability", { action: "revoked", id: cap.id });
          return ok({ revoked: true, items: clone(state.sentinelCaps) });
        }
        case "workflow.list":
          return ok({ items: clone(state.workflows) });
        case "memory.search":
          return ok({ items: (state.memories as Any[]).slice(0, 5).map((m, i) => ({ ...m, score: 0.9 - i * 0.1 })), embedded: true });
        case "memory.export":
          return ok({ path: "/home/test/.local/share/wroom/exports/wroom-memories-e2e.json", count: (state.memories as Any[]).length });
        case "memory.import":
          return ok({ imported: (inp.items ?? []).length, skipped: 0 });
        case "memory.cleanup":
          return ok({ removed: 1 });
        case "workflow.dryRun": {
          const wf = ((state as Any).workflows ?? []).find((w: Any) => w.id === inp.id);
          return ok({ ok: true, name: wf?.name ?? "Test", triggerKind: wf?.triggerKind ?? "interval", estimatedTokens: 42, wouldRun: true, nextRunAt: Date.now() + 3600000, prompt: wf?.prompt ?? "Prompt de test", summary: "Test à blanc validé" });
        }
        case "workflow.history":
          return ok({ items: [{ id: 1, ts: Date.now(), status: "ok", result: "Exécution automatique réussie" }] });
        case "agent.backupVerifyAll":
          return ok({ ok: true, count: state.backups.length, invalid: 0, items: (state.backups as Any[]).map((b) => ({ name: b.name, ok: true })) });
        case "agent.backupRestoreLive":
          return ok({ restored: true, live: true, backup: inp.name, safetyBackup: "wroom-backup-safety.zip", workspaceFiles: 1 });
        case "diagnostics.testAll":
          return ok({ ok: true, failed: 0, providers: [{ id: "ollama", label: "Ollama (local)", ok: true, latencyMs: 12 }], connectors: [] });
        case "job.create": {
          const job = newJob(inp);
          state.jobs.push(job);
          emit("job", job);
          return ok([job.id]);
        }
        case "chat.compare": {
          const comparisonId = `cmp_e2e_${seq++}`;
          const mk = (providerId: string, model: string) => {
            const j = newJob({ ...inp, kind: "chat", providerId, model, compareId: comparisonId, conversationId: `mc_e2e_${seq++}` });
            state.jobs.push(j);
            emit("job", j);
            return j;
          };
          const a = mk(String(inp.providerIdA ?? "ollama"), String(inp.modelA ?? "gemma4:e2b"));
          const b = mk(String(inp.providerIdB ?? "openrouter"), String(inp.modelB ?? "google/gemini-3.5-flash-lite"));
          return ok({ comparisonId, a: a.id, b: b.id });
        }
        case "chat.comparison":
          return ok({ comparisonId: inp.comparisonId, jobs: clone((state.jobs as Any[]).filter((j) => j.compareId === inp.comparisonId)) });
        case "agent.placesStatus":
          return ok({ configured: !!state.placesKey, keyHint: state.placesKey ? `…${String(state.placesKey).slice(-4)}` : null, provider: state.placesKey ? "google_places" : "openstreetmap" });
        case "agent.placesSetKey":
          state.placesKey = String(inp.apiKey ?? "");
          return ok({ configured: !!state.placesKey, keyHint: state.placesKey ? `…${state.placesKey.slice(-4)}` : null, provider: state.placesKey ? "google_places" : "openstreetmap" });
        case "agent.profileExport":
          if (inp.format === "text") return ok({ filename: "wroom-profil.md", mime: "text/markdown", text: "# Profil Wroom\n\n## Identité\nWroom\n", files: {} });
          return ok({ filename: "wroom-profil.zip", mime: "application/zip", dataBase64: "UEsDBA==", files: {} });
        case "agent.profileImport": {
          const files = ["IDENTITY.md", "SOUL.md", "MEMORY.md", "INTERESTS.md"];
          state.agentSettings.userPreferences = "Préférence importée";
          return ok({ imported: files, skipped: [], settings: baseSettings() });
        }
        case "job.get":
          return ok({ job: state.jobs.find((j: Any) => j.id === inp.jobId) ?? null, attempts: [], events: [] });
        case "job.cancel":
          return ok({ cancelled: true });
        case "agent.sessions":
          return ok({ items: clone(state.sessions) });
        case "agent.session": {
          const id = inp.sessionId;
          const session = state.sessions.find((s: Any) => s.id === id) ?? { id, title: "Session", kind: "main", createdAt: Date.now(), updatedAt: Date.now() };
          return ok(clone({ session, messages: state.messages[id] ?? [], runs: state.runs[id] ?? [] }));
        }
        case "agent.start": {
          let sid = inp.sessionId;
          if (!sid) {
            sid = `ses_e2e_${seq++}`;
            state.sessions.unshift({ id: sid, title: String(inp.prompt ?? "Session").slice(0, 40), kind: "main", createdAt: Date.now(), updatedAt: Date.now() });
          }
          const rid = `run_e2e_${seq++}`;
          emit("agent.rag", { runId: rid, sessionId: sid, hits: 1, embedded: true, semanticCount: 1, items: [{ kind: "workspace", ref: "notes/plan.md", title: "notes/plan.md", snippet: "Budget projet Alpha", score: 0.91, semantic: true }] });
          const result = `Réponse de test : ${inp.prompt ?? ""}`;
          const messages = state.messages[sid] ?? [];
          messages.push({ id: seq++, role: "user", content: inp.prompt ?? "", createdAt: Date.now() });
          messages.push({ id: seq++, role: "assistant", content: result, createdAt: Date.now() });
          state.messages[sid] = messages;
          const runs = state.runs[sid] ?? [];
          runs.unshift({ id: rid, sessionId: sid, status: "completed", result, goal: inp.prompt ?? "", steps: 1, tokens: 10, createdAt: Date.now(), endedAt: Date.now() });
          state.runs[sid] = runs;
          return ok({ runId: rid, sessionId: sid });
        }
        case "agent.settings":
          return ok(baseSettings());
        case "agent.settingsSet": {
          if (inp.key === "userLocation") {
            const loc = String(inp.value ?? "").trim();
            if (loc !== String(state.agentSettings.userLocation ?? "").trim()) {
              state.agentSettings.userLocation = loc;
              state.agentSettings.userLat = "";
              state.agentSettings.userLon = "";
              state.agentSettings.userLocationResolvedAt = "";
              state.agentSettings.userLocationSource = loc ? "manual" : "";
            }
          } else {
            state.agentSettings[inp.key] = inp.value;
          }
          return ok(baseSettings());
        }
        case "agent.rotateWebhookSecret":
          state.agentSettings.inboundWebhookSecret = `whsec_${seq++}`;
          return ok({});
        case "agent.tools":
          return ok({ items: clone(state.tools) });
        case "agent.policySet": {
          const tool = state.tools.find((t: Any) => t.name === inp.tool);
          if (tool) tool.policy = inp.policy;
          return ok({ ok: true });
        }
        case "agent.grantTool":
          return ok({ granted: true, tool: inp.tool, scope: inp.scope, expiresAt: null });
        case "agent.audit":
          return ok({ items: clone(state.audit) });
        case "agent.auditExport":
          return ok({ path: "/home/test/.local/share/wroom/audit.csv", count: state.audit.length });
        case "agent.auditDelete": {
          const before = state.audit.length;
          state.audit = state.audit.filter((a: Any) => a.id !== inp.id);
          return ok({ deleted: state.audit.length < before });
        }
        case "agent.auditDeleteMany": {
          const ids = new Set(inp.ids ?? []);
          const before = state.audit.length;
          state.audit = state.audit.filter((a: Any) => !ids.has(a.id));
          return ok({ deleted: before - state.audit.length });
        }
        case "agent.auditClear": {
          const n = state.audit.length;
          state.audit = [];
          return ok({ deleted: n });
        }
        case "agent.selfTest":
          return ok({
            ok: true,
            items: [
              { name: "base_de_donnees", ok: true, detail: "SQLite accessible", critical: true },
              { name: "proxy_egress_local", ok: true, detail: "Proxy egress local actif", critical: false },
            ],
          });
        case "agent.backup":
          return ok({ path: "/home/test/.local/share/wroom/agent.db.bak", bytes: 4096 });
        case "agent.backupList":
          return ok({ items: clone(state.backups) });
        case "agent.backupCreate": {
          const name = `wroom-backup-e2e-${seq++}.zip`;
          const backup = { name, bytes: 2048, modifiedAt: Date.now(), encrypted: !!state.agentSettings.backupHasPassphrase };
          state.backups.unshift(backup);
          return ok({ backup });
        }
        case "agent.backupRestore":
          return ok({ message: "Restauration préparée (appliquée au prochain démarrage)." });
        case "agent.setBackupPassphrase":
          state.agentSettings.backupHasPassphrase = !!String(inp.passphrase ?? "").trim();
          return ok({ ok: true });
        case "connector.kinds":
          return ok({ items: clone(state.connectorKinds) });
        case "connector.list":
          return ok({ items: clone(state.connectors) });
        case "connector.save": {
          const existing = state.connectors.find((c: Any) => c.id === inp.id);
          if (existing) {
            Object.assign(existing, {
              label: inp.label ?? existing.label,
              config: inp.config ?? existing.config,
              enabled: inp.enabled ?? existing.enabled,
            });
            if (inp.secrets) {
              const set = new Set(existing.secretsSet ?? []);
              Object.keys(inp.secrets).forEach((k) => set.add(k));
              existing.secretsSet = Array.from(set);
            }
            return ok({ connector: clone(existing) });
          }
          const connector = {
            id: `con_e2e_${seq++}`,
            kind: inp.kind,
            label: inp.label ?? inp.kind,
            config: inp.config ?? {},
            enabled: inp.enabled ?? true,
            secretsSet: Object.keys(inp.secrets ?? {}),
            lastCheck: null,
            lastError: null,
          };
          state.connectors.push(connector);
          return ok({ connector: clone(connector) });
        }
        case "connector.remove":
          state.connectors = state.connectors.filter((c: Any) => c.id !== inp.id);
          return ok({ deleted: true });
        case "connector.test": {
          const c = state.connectors.find((x: Any) => x.id === inp.id);
          if (c) c.lastCheck = Date.now();
          return ok({ ok: true, message: "Test réussi (mock)" });
        }
        case "connector.openApiImport":
          return ok({ baseUrl: "https://api.example.test", toolsJson: "[]", count: 1 });
        case "mcpServer.list":
          return ok({ items: clone(state.mcpServers) });
        case "mcpServer.save": {
          const id = inp.id || `mcp_e2e_${seq++}`;
          const existing = state.mcpServers.find((m: Any) => m.id === id);
          const server = { id, label: inp.label, transport: inp.transport, url: inp.url ?? null, command: inp.command ?? null, args: inp.args ?? [], env: inp.env ?? {}, enabled: inp.enabled ?? true, hasHeaders: !!inp.headers && Object.keys(inp.headers).length > 0, toolCount: 0, status: "ok" };
          if (existing) Object.assign(existing, server);
          else state.mcpServers.push(server);
          return ok({ id, tools: 0 });
        }
        case "mcpServer.remove":
          state.mcpServers = state.mcpServers.filter((m: Any) => m.id !== inp.id);
          return ok({});
        case "mcpServer.toggle":
        case "mcpServer.refresh":
          return ok({});
        case "eval.list": {
          const results: Any[] = clone(state.evalResults as Any[]);
          const cases: Any[] = clone(state.evalCases as Any[]);
          const finished = results.filter((r: Any) => r.status !== "running");
          const passed = finished.filter((r: Any) => r.passed).length;
          const totalCost = finished.reduce((n: number, r: Any) => n + Number(r.costUsd ?? 0), 0);
          const totalDuration = finished.reduce((n: number, r: Any) => n + Number(r.durationMs ?? 0), 0);
          return ok({
            cases,
            results,
            summary: {
              cases: cases.length,
              enabledCases: cases.filter((c: Any) => c.enabled !== false).length,
              results: finished.length,
              passed,
              failed: finished.length - passed,
              running: results.filter((r: Any) => r.status === "running").length,
              passRate: finished.length ? Math.round((passed * 100) / finished.length) : 0,
              totalCostUsd: totalCost,
              avgDurationMs: finished.length ? Math.round(totalDuration / finished.length) : 0,
            },
          });
        }
        case "eval.caseSave": {
          const now = Date.now();
          let c = inp.id ? (state.evalCases as Any[]).find((x) => x.id === inp.id) : null;
          if (!c) {
            c = { id: `eval_e2e_${seq++}`, createdAt: now };
            state.evalCases.unshift(c);
          }
          Object.assign(c, {
            name: inp.name, prompt: inp.prompt, expectTools: [...(inp.expectTools ?? [])],
            forbidTools: [...(inp.forbidTools ?? [])], expectText: inp.expectText ?? "",
            profileId: inp.profileId ?? null, providerId: inp.providerId ?? null, model: inp.model ?? null,
            enabled: inp.enabled !== false, updatedAt: now,
          });
          emit("eval", { action: "case", case: clone(c) });
          return ok({ id: c.id, case: clone(c), cases: clone(state.evalCases) });
        }
        case "eval.caseDelete":
          state.evalCases = (state.evalCases as Any[]).filter((c) => c.id !== inp.id);
          emit("eval", { action: "caseDeleted", id: inp.id });
          return ok({ deleted: true });
        case "eval.runCase": {
          const c = (state.evalCases as Any[]).find((x) => x.id === inp.id);
          if (!c) return fail("Scénario d'évaluation introuvable.");
          const now = Date.now();
          const rid = `run_eval_${seq++}`;
          const sid = `ses_eval_${seq++}`;
          const result = {
            id: `evr_e2e_${seq++}`, caseId: c.id, caseName: c.name, runId: rid, sessionId: sid,
            profileId: c.profileId ?? null, providerId: c.providerId ?? null, model: c.model ?? "modele-test",
            status: "completed", passed: true,
            checks: [{ name: "completed", ok: true, detail: "Exécution terminée" }, ...(c.expectTools ?? []).map((tool: string) => ({ name: `tool:${tool}`, ok: true, detail: `Outil « ${tool} » appelé` }))],
            error: null, tokens: 640, costUsd: 0.0024, durationMs: 1800, createdAt: now, endedAt: now + 1800,
          };
          state.evalResults.unshift(result);
          state.sessions.unshift({ id: sid, title: `Évaluation · ${c.name}`, kind: "main", createdAt: now, updatedAt: now });
          emit("eval", { action: "finished", result: clone(result) });
          return ok({ started: true, caseId: c.id });
        }
        case "eval.runAll": {
          const enabled = (state.evalCases as Any[]).filter((c) => c.enabled !== false);
          if (!enabled.length) return fail("Aucun scénario actif à évaluer.");
          for (const c of enabled) {
            const now = Date.now();
            const rid = `run_eval_${seq++}`;
            const sid = `ses_eval_${seq++}`;
            state.evalResults.unshift({
              id: `evr_e2e_${seq++}`, caseId: c.id, caseName: c.name, runId: rid, sessionId: sid,
              profileId: c.profileId ?? null, providerId: null, model: "modele-test", status: "completed", passed: true,
              checks: [{ name: "completed", ok: true, detail: "Exécution terminée" }],
              error: null, tokens: 500, costUsd: 0.0015, durationMs: 1200, createdAt: now, endedAt: now + 1200,
            });
          }
          emit("eval", { action: "batchDone" });
          return ok({ started: true, count: enabled.length });
        }
        case "eval.replayRun": {
          const now = Date.now();
          const rid = `run_replay_${seq++}`;
          const sid = `ses_replay_${seq++}`;
          state.sessions.unshift({ id: sid, title: "Rejeu", kind: "main", createdAt: now, updatedAt: now });
          return ok({ runId: rid, sessionId: sid, run: { id: rid, sessionId: sid, status: "running", createdAt: now } });
        }
        case "audio.briefing": {
          return ok({
            title: "Briefing audio", script: "Bonjour, voici votre briefing Wroom. Deux objectifs sont actifs : Campagne Aube et Veille marché. Priorité du jour : préparer le packshot et demander votre accord avant publication.",
            path: "/home/test/.local/share/wroom/audio/briefing-e2e.wav", mime: "audio/wav",
            audioBase64: "UklGRmQGAABXQVZFZm10IBAAAAABAAEAQB8AAIA+AAACABAAZGF0YUAGAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            durationMs: 12000, engine: "espeak", usedModel: true, createdAt: Date.now(),
          });
        }
        case "agentProfile.list":
          return ok({ items: clone(state.agentProfiles) });
        case "agentProfile.get": {
          const profile = (state.agentProfiles as Any[]).find((p) => p.id === inp.id);
          return profile ? ok({ profile: clone(profile) }) : fail("Profil d'agent introuvable.");
        }
        case "agentProfile.save": {
          const now = Date.now();
          let profile = inp.id ? (state.agentProfiles as Any[]).find((p) => p.id === inp.id) : null;
          if ((state.agentProfiles as Any[]).some((p) => p.name === inp.name && p.id !== inp.id)) return fail("Un profil d'agent porte déjà ce nom.");
          if (!profile) {
            profile = { id: `prof_e2e_${seq++}`, createdAt: now };
            state.agentProfiles.push(profile);
          }
          Object.assign(profile, {
            name: inp.name, role: inp.role ?? "", instructions: inp.instructions ?? "",
            providerId: inp.providerId ?? null, model: inp.model ?? null,
            tools: Array.isArray(inp.tools) ? [...inp.tools] : [], maxSteps: Number(inp.maxSteps ?? 12),
            color: String(inp.color ?? "#7c6cff"), enabled: inp.enabled !== false, updatedAt: now,
          });
          emit("agentProfile", { action: "saved", profile: clone(profile) });
          return ok({ id: profile.id, profile: clone(profile), items: clone(state.agentProfiles) });
        }
        case "agentProfile.toggle": {
          const profile = (state.agentProfiles as Any[]).find((p) => p.id === inp.id);
          if (!profile) return fail("Profil d'agent introuvable.");
          profile.enabled = !!inp.enabled;
          profile.updatedAt = Date.now();
          emit("agentProfile", { action: "toggled", profile: clone(profile) });
          return ok({ id: profile.id, enabled: profile.enabled, profile: clone(profile) });
        }
        case "agentProfile.delete": {
          state.agentProfiles = (state.agentProfiles as Any[]).filter((p) => p.id !== inp.id);
          for (const g of state.goals as Any[]) {
            for (const t of g.tasks ?? []) if (t.agentId === inp.id) t.agentId = null;
          }
          emit("agentProfile", { action: "deleted", id: inp.id });
          return ok({ deleted: true });
        }
        case "skill.list":
          return ok({ items: clone(state.skills) });
        case "skill.get": {
          const skill = (state.skills as Any[]).find((s) => s.id === inp.id);
          return skill ? ok({ skill: clone(skill) }) : fail("Compétence introuvable.");
        }
        case "skill.save": {
          const now = Date.now();
          let skill = (state.skills as Any[]).find((s) => s.name === inp.name);
          if (!skill) {
            skill = { id: `skill_e2e_${seq++}`, name: inp.name, enabled: true, source: "manual", sourceRunId: null, usageCount: 0, successCount: 0, failureCount: 0, lastUsedAt: null, version: 1, createdAt: now };
            state.skills.push(skill);
          }
          Object.assign(skill, { description: inp.description ?? "", language: inp.language ?? "python", code: inp.code ?? "", source: "manual", updatedAt: now });
          emit("skill", { action: "saved", skill: clone(skill) });
          return ok({ id: skill.id, name: skill.name, skill: clone(skill) });
        }
        case "skill.toggle": {
          const skill = (state.skills as Any[]).find((s) => s.id === inp.id);
          if (!skill) return fail("Compétence introuvable.");
          skill.enabled = !!inp.enabled;
          skill.updatedAt = Date.now();
          emit("skill", { action: "toggled", skill: clone(skill) });
          return ok({ id: skill.id, enabled: skill.enabled, skill: clone(skill) });
        }
        case "skill.delete": {
          state.skills = (state.skills as Any[]).filter((s) => s.id !== inp.id);
          return ok({ deleted: true });
        }
        case "memory.list":
          return ok({ items: clone(state.memories) });
        case "memory.overview": {
          const st = state.agentSettings;
          const lat = Number(st.userLat || NaN);
          const lon = Number(st.userLon || NaN);
          const hasCoordinates = Number.isFinite(lat) && Number.isFinite(lon);
          return ok({
            preferences: st.userPreferences ?? "",
            interests: st.userInterests ?? "",
            location: {
              label: st.userLocation ?? "",
              lat: Number.isFinite(lat) ? lat : null,
              lon: Number.isFinite(lon) ? lon : null,
              source: st.userLocationSource ?? "",
              resolvedAt: st.userLocationResolvedAt ? Number(st.userLocationResolvedAt) : null,
              hasCoordinates,
            },
            memories: clone(state.memories),
          });
        }
        case "memory.clear": {
          const target = String(inp.target ?? "all");
          if (target === "preferences" || target === "all") state.agentSettings.userPreferences = "";
          if (target === "interests" || target === "all") state.agentSettings.userInterests = "";
          if (target === "location" || target === "all") {
            state.agentSettings.userLocation = "";
            state.agentSettings.userLat = "";
            state.agentSettings.userLon = "";
            state.agentSettings.userLocationSource = "";
            state.agentSettings.userLocationResolvedAt = "";
          }
          const before = state.memories.length;
          if (target === "memories" || target === "all") state.memories = [];
          return ok({ cleared: target, memoriesDeleted: before - state.memories.length });
        }
        case "memory.clearAll": {
          state.agentSettings.userPreferences = "";
          state.agentSettings.userInterests = "";
          state.agentSettings.userLocation = "";
          state.agentSettings.userLat = "";
          state.agentSettings.userLon = "";
          state.agentSettings.userLocationSource = "";
          state.agentSettings.userLocationResolvedAt = "";
          const removed = state.memories.length;
          state.memories = [];
          return ok({ cleared: "all", memoriesDeleted: removed });
        }
        case "memory.add": {
          const item = { id: seq++, text: inp.text, tags: inp.tags ?? "", ts: Date.now(), embedded: true };
          state.memories.push(item);
          return ok({ item });
        }
        case "memory.update": {
          const m = state.memories.find((x: Any) => x.id === inp.id);
          if (m) Object.assign(m, { text: inp.text, tags: inp.tags });
          return ok({});
        }
        case "memory.delete":
          state.memories = state.memories.filter((m: Any) => m.id !== inp.id);
          return ok({});
        case "space.list":
          return ok({ items: clone(state.spaces.map((s: Any) => ({ id: s.id, title: s.title, description: s.description, icon: s.icon, updatedAt: s.updatedAt, createdAt: s.createdAt, shareToken: s.shareToken ?? null, editToken: s.editToken ?? null, refreshMinutes: s.refreshMinutes ?? 0, lastRefreshAt: s.lastRefreshAt ?? null }))) });
        case "space.get": {
          const s = state.spaces.find((x: Any) => x.id === inp.id);
          return s ? ok({ space: clone(s) }) : fail("Espace introuvable.");
        }
        case "space.save": {
          const existing = state.spaces.find((s: Any) => s.id === inp.id);
          if (existing) {
            Object.assign(existing, { title: inp.title, description: inp.description ?? "", icon: inp.icon ?? "📊", html: inp.html ?? existing.html, updatedAt: Date.now() });
            return ok({ space: clone(existing) });
          }
          const space = {
            id: `spc_e2e_${seq++}`,
            title: inp.title,
            description: inp.description ?? "",
            icon: inp.icon ?? "📊",
            html: inp.html ?? "",
            state: {},
            createdAt: Date.now(),
            updatedAt: Date.now(),
            shareToken: null,
            editToken: null,
            refreshMinutes: 0,
            lastRefreshAt: null,
          };
          state.spaces.unshift(space);
          return ok({ space: clone(space) });
        }
        case "space.share": {
          const s = state.spaces.find((x: Any) => x.id === inp.id);
          if (!s) return fail("Espace introuvable.");
          s.shareToken = s.shareToken || `shr_e2e_${seq++}`;
          if (inp.editable) s.editToken = s.editToken || `edit_e2e_${seq++}`;
          return ok({ token: s.shareToken, editToken: s.editToken ?? null, path: `/v1/spaces/share/${s.shareToken}` });
        }
        case "space.unshare": {
          const s = state.spaces.find((x: Any) => x.id === inp.id);
          if (s) { s.shareToken = null; s.editToken = null; }
          return ok({ ok: true });
        }
        case "space.refreshNow":
          return ok({ ok: true });
        case "space.setRefresh": {
          const s = state.spaces.find((x: Any) => x.id === inp.id);
          if (s) s.refreshMinutes = inp.minutes ?? 0;
          return ok({ ok: true });
        }
        case "space.setState": {
          const s = state.spaces.find((x: Any) => x.id === inp.id);
          if (s) s.state = inp.state ?? {};
          return ok({ ok: true });
        }
        case "space.versions":
          return ok({ items: [{ id: 1, title: "Version précédente", author: "user", createdAt: Date.now() - 60000, bytes: 1234 }] });
        case "space.restoreVersion":
          return ok({ ok: true });
        case "space.delete":
          state.spaces = state.spaces.filter((s: Any) => s.id !== inp.id);
          return ok({ deleted: true });
        case "browser.status":
          return ok(clone(state.browserStatus));
        case "browser.start": {
          state.browserStatus.running = true;
          if (inp.visible) state.browserStatus.visible = true;
          if (inp.url) state.browserStatus.url = inp.url;
          return ok({ running: true, port: 9333, visible: !!state.browserStatus.visible });
        }
        case "browser.stop":
          state.browserStatus.running = false;
          state.browserStatus.paused = false;
          return ok({ stopped: true });
        case "browser.pause":
          state.browserStatus.paused = true;
          return ok({ paused: true });
        case "browser.resume":
          state.browserStatus.paused = false;
          return ok({ paused: false });
        case "browser.open":
          state.browserStatus.url = inp.url;
          return ok({ ok: true });
        case "voice.status":
          return ok(clone(state.voiceStatus));
        case "voice.speak":
          return ok({ message: "Texte lu à voix haute.", interrupted: false, userText: null, bargeInAvailable: true, sentences: 2 });
        case "voice.stopSpeak":
          return ok({ stopped: true });
        case "voice.downloadModel":
        case "voice.downloadPiper":
        case "voice.recordStart":
        case "voice.recordStop":
        case "voice.recordCancel":
          return ok({});
        case "agent.serviceStatus":
          return ok(clone(state.serviceStatus));
        case "agent.serviceInstall":
        case "agent.serviceUninstall":
          state.serviceStatus.installed = command === "agent.serviceInstall";
          return ok({ message: command === "agent.serviceInstall" ? "Service activé" : "Service désactivé", status: clone(state.serviceStatus) });
        case "tunnel.status":
          return ok(clone(state.tunnelStatus));
        case "tunnel.start":
          state.tunnelStatus.running = true;
          state.tunnelStatus.url = "https://e2e.trycloudflare.com";
          return ok(clone(state.tunnelStatus));
        case "tunnel.stop":
          state.tunnelStatus.running = false;
          return ok({ running: false });
        case "computer.preview":
          return ok({ dataUrl: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==" });
        case "media.storyboard": {
          const n = Math.max(2, Math.min(6, Number(inp.scenes) || 3));
          return ok({
            idea: inp.prompt ?? "",
            kind: inp.kind ?? "video",
            continuity: "Cohérence stricte",
            summary: `${n} scènes cohérentes`,
            modelUsed: !!inp.useModel,
            scenes: Array.from({ length: n }, (_, i) => ({
              index: i + 1,
              title: `Scène ${i + 1}`,
              shot: "plan",
              prompt: `Scène ${i + 1} : ${inp.prompt ?? ""}`,
              durationS: 5,
              transition: "coupe franche",
            })),
          });
        }
        case "video.trim":
        case "video.frame": {
          const derived = {
            id: `ast_derived_${seq++}`,
            jobId: "job_e2e_1",
            kind: command === "video.trim" ? "video" : "image",
            prompt: "Dérivé",
            createdAt: Date.now(),
            bytes: 1234,
          };
          return ok({ asset: derived });
        }
        case "image.batchEdit": {
          const assets = (inp.assetIds ?? []).map((id: string) => {
            const a = (state.assets as Any[]).find((x) => x.id === id) ?? {};
            const edited = { ...clone(a), id: `ast_batch_${seq++}`, prompt: `Lot — ${a.prompt ?? ""}`, width: inp.width ?? a.width ?? 100, height: a.height ?? a.height ?? 100, parentAssetId: a.id };
            state.assets.push(edited);
            emit("asset", clone(edited));
            return clone(edited);
          });
          return ok({ assets, failed: [], processed: assets.length });
        }
        case "video.extractAudio":
          return ok({ path: "uploads/audio-test.mp3", absolute: "/tmp/audio-test.mp3", format: inp.format ?? "mp3", bytes: 2048, durationMs: 4000 });
        case "video.replaceAudio": {
          const a = (state.assets as Any[]).find((x) => x.id === inp.assetId) ?? {};
          const derived = { ...clone(a), id: `ast_audio_${seq++}`, prompt: "Bande-son remplacée", parentAssetId: a.id };
          state.assets.push(derived);
          emit("asset", clone(derived));
          return ok({ asset: clone(derived) });
        }
        case "update.status":
          return ok({
            current: "0.34.0", checking: false, checkedAt: Date.now(), error: null,
            latest: { version: "0.35.0", url: "file:///tmp/wroom-0.35.0-1-x86_64.pkg.tar.zst", sha256: "deadbeef", bytes: 100, notes: [{ en: "Notes de test", vi: "Notes de test" }], page: null },
            available: true, installable: true, signatureVerified: true,
            download: { state: "done", received: 100, total: 100, error: null, path: "/tmp/wroom-0.35.0-1-x86_64.pkg.tar.zst" },
            config: { manifestUrl: "file:///tmp/update-manifest.json", hasToken: false, publicKey: "aa".repeat(32), hasPublicKey: true },
            rollback: { ok: true, version: "0.34.0", reason: null }, justUpdated: null,
          });
        case "update.config":
          return ok({ manifestUrl: "file:///tmp/update-manifest.json", hasToken: false, publicKey: "aa".repeat(32), hasPublicKey: true });
        case "update.rollback":
          return ok({ rolledBack: true, version: "0.34.0", restartRequired: true });
        case "media.voiceover":
          return ok({ path: "uploads/voiceover-e2e.wav", engine: "espeak", durationMs: 2400, bytes: 2048 });
        case "timeline.list":
          return ok({ items: clone(state.timelines ?? []) });
        case "timeline.save": {
          state.timelines ??= [];
          const now = Date.now();
          let item = state.timelines.find((x: Any) => inp.id && x.id === inp.id);
          if (item) {
            item.name = inp.name ?? item.name;
            item.data = clone(inp.data ?? {});
            item.updatedAt = now;
          } else {
            item = { id: `tl_${seq++}`, name: inp.name ?? "Montage", data: clone(inp.data ?? {}), createdAt: now, updatedAt: now };
            state.timelines.push(item);
          }
          emit("timeline", clone(item));
          return ok({ item: clone(item) });
        }
        case "timeline.duplicate": {
          state.timelines ??= [];
          const src = state.timelines.find((x: Any) => x.id === inp.id);
          if (!src) return fail("Projet introuvable");
          const now = Date.now();
          const item = { id: `tl_${seq++}`, name: `Copie de ${src.name}`, data: clone(src.data), createdAt: now, updatedAt: now };
          state.timelines.push(item);
          return ok({ item: clone(item) });
        }
        case "timeline.delete":
          state.timelines = (state.timelines ?? []).filter((x: Any) => x.id !== inp.id);
          return ok({ deleted: true });
        case "video.batchExport": {
          const assets: Any[] = [];
          for (const id of inp.assetIds ?? []) {
            const a = (state.assets as Any[]).find((x) => x.id === id) ?? {};
            const derived = { ...clone(a), id: `ast_export_${seq++}`, prompt: `Export vidéo ${inp.exportPreset ?? "youtube-1080"}`, parentAssetId: id };
            state.assets.push(derived);
            emit("asset", clone(derived));
            assets.push(clone(derived));
          }
          return ok({ assets, failed: [], processed: (inp.assetIds ?? []).length, preset: inp.exportPreset ?? "youtube-1080" });
        }
        case "video.subtitles": {
          const srt = "1\n00:00:00,000 --> 00:00:01,000\nBonjour Wroom\n";
          return ok({ srt, srtPath: "/tmp/video.srt", language: inp.language ?? "auto", burned: false, asset: null });
        }
        case "video.subtitlesApply": {
          const a = (state.assets as Any[]).find((x) => x.id === inp.assetId) ?? {};
          if (inp.burn) {
            const derived = { ...clone(a), id: `ast_subs_${seq++}`, prompt: "Sous-titres incrustés", parentAssetId: a.id };
            state.assets.push(derived);
            emit("asset", clone(derived));
            return ok({ srt: inp.srt, srtPath: "/tmp/video.srt", language: inp.language ?? "auto", burned: true, asset: clone(derived) });
          }
          return ok({ srt: inp.srt, srtPath: "/tmp/video.srt", language: inp.language ?? "auto", burned: false, asset: null });
        }
        case "video.batchProcess": {
          const assets: Any[] = [];
          const files: Any[] = [];
          for (const id of inp.assetIds ?? []) {
            const a = (state.assets as Any[]).find((x) => x.id === id) ?? {};
            if (inp.action === "extractAudio") {
              files.push({ assetId: id, path: `uploads/audio-${id}.${inp.format ?? "mp3"}`, bytes: 2048, durationMs: 4000 });
            } else if (inp.action === "trim" || (inp.action === "subtitles" && inp.burn !== false)) {
              const derived = { ...clone(a), id: `ast_batchv_${seq++}`, prompt: inp.action === "trim" ? "Découpe par lot" : "Sous-titres par lot", parentAssetId: id };
              state.assets.push(derived);
              emit("asset", clone(derived));
              assets.push(clone(derived));
            } else if (inp.action === "subtitles") {
              files.push({ assetId: id, path: `/tmp/${id}.srt` });
            }
          }
          return ok({ assets, files, failed: [], processed: (inp.assetIds ?? []).length, action: inp.action });
        }
        case "video.timeline":
        case "video.frames": {
          if (command === "video.frames" && Array.isArray(inp.times)) {
            const assets = inp.times.map(() => ({ id: `ast_kf_${seq++}`, jobId: "job_e2e_1", kind: "image", prompt: "Keyframe", createdAt: Date.now(), bytes: 1024 }));
            return ok({ assets });
          }
          const derived = { id: `ast_tl_${seq++}`, jobId: "job_e2e_1", kind: command === "video.timeline" ? "video" : "image", prompt: "Timeline", createdAt: Date.now(), bytes: 2048 };
          return ok(command === "video.timeline" ? { asset: derived } : { assets: [derived] });
        }
        case "provenance.status":
          return ok({ configured: !!state.provenanceConfigured, subject: state.provenanceConfigured ? "CN=Wroom Test" : null });
        case "provenance.setCertificate":
          state.provenanceConfigured = true;
          return ok({ configured: true, subject: "CN=Wroom Test" });
        case "provenance.clearCertificate":
          state.provenanceConfigured = false;
          return ok({ configured: false, subject: null });
        case "asset.provenance":
          return ok({
            manifest: { spec: "c2pa-compatible-local-provenance/0.1", signed: false, asset: { sha256: "abc123" } },
            verified: true,
            signed: false,
            sidecarPath: "/home/test/Pictures/Wroom/test.png.c2pa.json",
          });
        case "usage.summary":
          return ok({
            days: Number(inp.days) || 30,
            total: { count: 2, totalTokens: 450, costUsd: 0.0036 },
            byModel: [{ providerId: "openrouter", model: "model-a", kind: "run", count: 2, totalTokens: 450, costUsd: 0.0036 }],
          });
        case "agent.auditVerify":
          return ok({ ok: true, checked: state.audit.length, brokenId: null });
        case "search.global":
          return ok({ items: [{ kind: "session", ref: state.sessions[0]?.id ?? "ses_e2e", title: state.sessions[0]?.title ?? "Conversation", snippet: "Résultat de recherche" }] });
        case "agent.sessionMeta": {
          const s = state.sessions.find((x: Any) => x.id === inp.sessionId);
          if (s) { s.project = inp.project ?? ""; s.tags = inp.tags ?? ""; }
          return ok({ session: s ?? null });
        }
        case "vaultConnections.status": {
          const st = state.vaultConnections as Any;
          const secrets = state.vaultSecrets as Any[];
          return ok(clone({
            ...st,
            entries: secrets.length,
            vaultEntries: secrets.filter((x) => x.scope !== "system").length,
            systemEntries: secrets.filter((x) => x.scope === "system").length,
          }));
        }
        case "vaultConnections.list":
          return ok({ items: clone(state.vaultSecrets) });
        case "vaultConnections.unlock": {
          const st = state.vaultConnections as Any;
          if (st.mode === "passphrase" && String(inp.passphrase ?? "") !== state.vaultPassphrase) {
            return fail("Phrase secrète incorrecte.");
          }
          st.locked = false;
          return ok(clone(st));
        }
        case "vaultConnections.lock": {
          const st = state.vaultConnections as Any;
          if (st.mode === "passphrase") st.locked = true;
          return ok(clone(st));
        }
        case "vaultConnections.enablePassphrase": {
          const st = state.vaultConnections as Any;
          if (String(inp.passphrase ?? "").length < 8) return fail("La phrase secrète du coffre doit contenir au moins 8 caractères.");
          state.vaultPassphrase = String(inp.passphrase);
          st.mode = "passphrase";
          st.locked = false;
          st.autoLockMinutes = st.autoLockMinutes || 15;
          return ok(clone(st));
        }
        case "vaultConnections.disablePassphrase": {
          const st = state.vaultConnections as Any;
          if (String(inp.passphrase ?? "") !== state.vaultPassphrase) return fail("Phrase secrète incorrecte.");
          st.mode = "standard";
          st.locked = false;
          return ok(clone(st));
        }
        case "vaultConnections.setAutoLock": {
          const st = state.vaultConnections as Any;
          st.autoLockMinutes = Number(inp.minutes ?? 15);
          return ok(clone(st));
        }
        case "vaultConnections.verify": {
          const secrets = state.vaultSecrets as Any[];
          const st = state.vaultConnections as Any;
          const locked = !!st.locked;
          const verified = secrets.filter((x) => !locked || x.scope === "system").length;
          return ok({ ok: true, checked: verified, vaultChecked: verified, skippedLocked: locked ? secrets.filter((x) => x.scope !== "system").length : 0, complete: !locked, errors: [] });
        }
        case "vaultConnections.setSecret": {
          const secrets = state.vaultSecrets as Any[];
          const existing = secrets.find((x) => x.id === inp.id);
          const now = Date.now();
          if (existing) {
            existing.present = true;
            existing.updatedAt = now;
            existing.createdAt = existing.createdAt ?? now;
            existing.bytes = String(inp.value ?? "").length;
          } else {
            secrets.push({ id: inp.id, scope: "vault", kind: "connector", ownerId: "", field: "", label: String(inp.id), present: true, createdAt: now, updatedAt: now, lastUsedAt: null, useCount: 0, bytes: String(inp.value ?? "").length });
          }
          return ok({ id: inp.id, status: clone(state.vaultConnections) });
        }
        case "vaultConnections.deleteSecret": {
          state.vaultSecrets = (state.vaultSecrets as Any[]).filter((x) => x.id !== inp.id);
          return ok({ id: inp.id, deleted: true, status: clone(state.vaultConnections) });
        }
        case "vaultConnections.export": {
          const secrets = state.vaultSecrets as Any[];
          const data = JSON.stringify({ format: "wroom-connections-vault", version: 1, createdAt: Date.now(), kdf: "argon2id", salt: "c2FsdA==", nonce: "bm9uY2U=", ciphertext: "Y2lwaGVy", mCostKib: 19456, tCost: 2, pCost: 1 });
          return ok({ filename: `wroom-connections-vault-${Date.now()}.json`, mime: "application/json", data, bytes: data.length, count: secrets.length });
        }
        case "vaultConnections.import": {
          if (String(inp.passphrase ?? "").length < 8) return fail("Mot de passe d'export incorrect ou fichier altéré.");
          const st = state.vaultConnections as Any;
          return ok({ result: { imported: 1, updated: 0, skipped: 0, total: 1 }, status: clone(st) });
        }
        case "vault.status":
          return ok({ enabled: true, continuous: true, lockedOnDisk: false, note: "Chiffrement continu actif." });
        case "vault.enable":
          state.vaultEnabled = true;
          return ok({ enabled: true, lockedOnDisk: false });
        case "vault.disable":
          state.vaultEnabled = false;
          return ok({ enabled: false, lockedOnDisk: false });
        case "vault.rotateKeys":
          return ok({ rotated: true, status: { enabled: true, continuous: true } });
        case "agent.backupVerify":
          return ok({ ok: true, name: inp.name, entries: 3, workspaceFiles: 1 });
        case "media.waveform":
          return ok({ peaks: Array.from({ length: 24 }, (_, i) => 0.2 + 0.6 * Math.abs(Math.sin(i / 3))) });
        case "computer.resolveApproval":
        case "agent.resolveApproval": {
          const id = String(inp.id ?? "");
          const before = state.approvals.length;
          state.approvals = state.approvals.filter((a: Any) => a.id !== id);
          emit("approval.resolved", { id });
          return ok({ resolved: state.approvals.length < before || before === 0, scope: inp.scope ?? null });
        }
        case "agent.cancel": {
          const rid = String(inp.runId ?? "");
          for (const list of Object.values(state.runs ?? {})) {
            for (const r of list as Any[]) if (r.id === rid) r.status = "cancelled";
          }
          return ok({ cancelled: true });
        }
        case "agent.mission": {
          const now = Date.now();
          const sessions = state.sessions as Any[];
          const sessionOf = (sid: string) => sessions.find((x) => x.id === sid);
          const allRuns: Any[] = [];
          for (const [sid, list] of Object.entries(state.runs ?? {})) {
            for (const r of list as Any[]) allRuns.push({ ...r, sessionId: r.sessionId ?? sid });
          }
          const enrich = (r: Any) => {
            const ses = sessionOf(r.sessionId);
            const prof = (state.agentProfiles as Any[]).find((p) => p.id === r.agentId);
            return {
              ...r, sessionTitle: ses?.title ?? null, project: ses?.project ?? "", tags: ses?.tags ?? "", sessionKind: ses?.kind ?? "main",
              agentName: prof?.name ?? null, agentColor: prof?.color ?? null,
              costUsd: r.costUsd ?? 0.0021, stepsPreview: Array.isArray(r.stepsPreview) ? r.stepsPreview : [], lastTool: r.lastTool ?? "generate_image", lastStatus: r.lastStatus ?? "ok",
            };
          };
          const sorted = allRuns.map(enrich).sort((a, b) => Number(b.createdAt ?? 0) - Number(a.createdAt ?? 0));
          const activeRuns = sorted.filter((r) => r.status === "running");
          const recentRuns = sorted.filter((r) => r.status !== "running");
          const approvals = (state.approvals as Any[]).map((a) => {
            const run = allRuns.find((r) => r.id === (a.taskId ?? a.runId));
            const ses = run ? sessionOf(run.sessionId) : undefined;
            return { ...a, runId: a.taskId ?? a.runId ?? "", goal: run?.goal ?? null, sessionId: run?.sessionId ?? "", sessionTitle: ses?.title ?? null, project: ses?.project ?? "" };
          });
          const inbox: Any[] = [];
          for (const a of approvals) inbox.push({ id: `approval:${a.id}`, kind: "approval", ts: a.createdAt ?? now, approvalId: a.id, tool: a.tool, arguments: a.arguments ?? {}, site: a.site ?? null, runId: a.runId, sessionId: a.sessionId, goal: a.goal, sessionTitle: a.sessionTitle, project: a.project });
          for (const r of recentRuns.slice(0, 6)) inbox.push({ id: `run:${r.id}`, kind: r.status === "failed" || r.status === "cancelled" ? "alert" : "result", ts: r.endedAt ?? r.createdAt ?? now, runId: r.id, sessionId: r.sessionId, status: r.status, goal: r.goal, sessionTitle: r.sessionTitle, project: r.project, result: r.result ?? null, error: r.error ?? null, steps: r.steps ?? 0, tokens: r.tokens ?? 0, costUsd: r.costUsd });
          const ideas = (state.ideas as Any[]).filter((i) => i.status === "new").slice(0, 3);
          for (const i of ideas) inbox.push({ id: `idea:${i.id}`, kind: "suggestion", ts: i.updatedAt ?? now, ideaId: i.id, title: i.title, body: i.description ?? "", source: i.source ?? "agent" });
          const recentSkills = (state.skills as Any[]).filter((s) => ["auto", "learned"].includes(String(s.source)) && now - Number(s.updatedAt ?? s.createdAt ?? 0) <= 48 * 3600000).slice(0, 3);
          for (const s of recentSkills) inbox.push({ id: `skill:${s.id}`, kind: "skill", ts: s.updatedAt ?? s.createdAt ?? now, skillId: s.id, title: s.name, body: s.description ?? "", source: s.source, version: s.version ?? 1 });
          inbox.sort((a, b) => Number(b.kind === "approval") - Number(a.kind === "approval") || Number(b.ts) - Number(a.ts));
          const startOfDay = new Date(); startOfDay.setHours(0, 0, 0, 0);
          const recentAssets = (state.assets as Any[]).filter((a) => !a.trashedAt).sort((a, b) => Number(b.createdAt ?? 0) - Number(a.createdAt ?? 0)).slice(0, 8).map((a) => ({ id: a.id, kind: a.kind, prompt: a.prompt, width: a.width, height: a.height, durationMs: a.durationMs ?? null, createdAt: a.createdAt, favorite: !!a.favorite }));
          const usage = state.snapshot.usage24h ?? { count: 3, totalTokens: 18400, costUsd: 0.0124 };
          return ok({
            now,
            metrics: {
              active: activeRuns.length, approvals: approvals.length,
              completedToday: recentRuns.filter((r) => r.status === "completed" && Number(r.endedAt ?? r.createdAt ?? 0) >= startOfDay.getTime()).length,
              failedToday: recentRuns.filter((r) => r.status === "failed" && Number(r.endedAt ?? r.createdAt ?? 0) >= startOfDay.getTime()).length,
              usage24h: usage, ideas: ideas.length,
            },
            activeRuns, recentRuns, approvals, inbox, recentAssets,
            browser: { running: state.browserStatus?.running ?? false, paused: state.browserStatus?.paused ?? false, url: state.browserStatus?.url ?? null, title: state.browserStatus?.title ?? null },
            computerEnabled: !!state.snapshot.settings.computer_enabled,
          });
        }
        case "agent.auditCheckpoint":
          return ok({ path: "/home/test/.local/share/wroom/audit-checkpoints/audit-checkpoint-e2e.json", count: state.audit.length, lastId: state.audit.length, lastHash: "abc123", hmac: "deadbeef" });
        case "agent.auditCheckpointVerify":
          return ok({ ok: true, count: state.audit.length, lastId: state.audit.length, lastHash: "abc123" });
        case "agent.backupAutoRepair":
          return ok({ repaired: true, backup: state.backups[0]?.name ?? "wroom-backup-e2e.zip" });
        case "usage.export":
          return ok({ path: `/home/test/.local/share/wroom/usage-e2e.${inp.format === "csv" ? "csv" : "json"}`, format: inp.format ?? "json", days: inp.days ?? 30 });
        case "vault.exportRecovery":
          return ok({ path: "/home/test/.config/wroom/recovery/wroom-recovery-e2e.wroom", blob: "WROOM-RECOVERY-1:mockblob", createdAt: Date.now() });
        case "vault.importRecovery":
          return ok({ restored: true, agentDb: true, workspaceDb: true, restoredAt: Date.now() });
        case "workspace.files":
          return ok({ items: clone(state.workspaceFiles) });
        case "workspace.history":
          return ok({ items: clone(state.workspaceHistory[inp.path] ?? state.workspaceHistory["docs/note.txt"] ?? []) });
        case "workspace.diff":
          return ok({ path: inp.path, fromId: 1, toId: inp.toId ?? 2, added: 2, removed: 1, lines: [" ligne 1", "-ancienne ligne", "+nouvelle ligne", "+ligne 3"], truncated: false });
        case "workspace.restoreVersion":
          return ok({ restored: true, path: inp.path, versionId: inp.versionId, bytes: 42 });
        case "diagnostics.status":
          return ok({
            version: "0.31.0",
            pid: 1234,
            uptimeSecs: 120,
            worker: { running: true, pid: 1235, version: "0.31.0" },
            egress: { running: true, url: "http://127.0.0.1:39833" },
            vault: { enabled: true, continuous: true, lockedOnDisk: false },
            connectionsVault: clone(state.vaultConnections),
            agentDb: { ok: true, bytes: 4096, path: "/home/test/.local/share/wroom/agent.db" },
            workspace: { encrypted: true, files: state.workspaceFiles.length, bytes: 84, versions: 3, skipped: 0, conflicts: 0, maxFileBytes: 67108864, maxTotalBytes: 536870912 },
            backups: { count: state.backups.length, latest: state.backups[0] ?? null, lastAutoBackup: Date.now(), hasPassphrase: false },
            audit: { integrity: { ok: true, checked: state.audit.length }, head: { count: state.audit.length, lastId: state.audit.length, lastHash: "abc123" } },
            connectors: state.connectors.length,
            providers: 1,
            api: { enabled: true, port: 47821 },
            diskFreeBytes: 100 * 1024 * 1024 * 1024,
          });
        case "diagnostics.health":
          return ok({
            generatedAt: Date.now(),
            score: 92,
            status: "attention",
            checks: [
              { id: "database", status: "ok", critical: true, bytes: 4096, freeRatio: 0.02, quickCheck: "ok" },
              { id: "audit", status: "ok", critical: true, checked: state.audit.length },
              { id: "backups", status: "ok", critical: false, count: state.backups.length, latestAgeHours: 3 },
              { id: "disk", status: "ok", critical: true, freeBytes: 100 * 1024 * 1024 * 1024 },
              { id: "workspace", status: "ok", critical: false, files: state.workspaceFiles.length, bytes: 84, skipped: 0, conflicts: 0, encrypted: true },
              { id: "worker", status: "ok", critical: false, running: true },
              { id: "connectionsVault", status: "ok", critical: false, available: true, mode: "standard", locked: false, backend: "os", entries: (state.vaultSecrets as Any[]).length },
              { id: "maintenance", status: "warn", critical: false, lastOptimizeAt: 0, lastVacuumAt: 0, lastCleanupAt: 0, freeRatio: 0.02 },
              { id: "memory", status: "ok", critical: false, rssBytes: 256 * 1024 * 1024 },
              { id: "providers", status: "ok", critical: false, providers: 1 },
            ],
            storage: {
              totalBytes: 200 * 1024 * 1024,
              totalFiles: 42,
              cacheBytes: 4096,
              items: [
                { key: "databases", files: 2, bytes: 4096 },
                { key: "backups", files: state.backups.length, bytes: 80 * 1024 * 1024 },
                { key: "models", files: 0, bytes: 0 },
                { key: "browserProfile", files: 1, bytes: 100 * 1024 * 1024 },
                { key: "caches", files: 2, bytes: 4096 },
                { key: "logs", files: 0, bytes: 0 },
                { key: "other", files: 37, bytes: 20 * 1024 * 1024 },
              ],
            },
            runtime: {
              pid: 1234,
              uptimeSecs: 120,
              startupMs: 210,
              uiReadyMs: 340,
              uiScriptMs: 120,
              uiSnapshotMs: 80,
              process: { rssBytes: 256 * 1024 * 1024, peakRssBytes: 300 * 1024 * 1024, threads: 24, openFds: 48, cpuPercent: 1.5, loadAvg: [0.4, 0.2, 0.1] },
              dbPool: { opened: 3, idle: 2 },
              slowCommands: [
                { command: "job.query", count: 12, totalMs: 42, avgMs: 3.5, maxMs: 12, lastMs: 2 },
                { command: "diagnostics.status", count: 2, totalMs: 18, avgMs: 9, maxMs: 11, lastMs: 7 },
              ],
            },
            database: { ok: true, quickCheck: "ok", pageSize: 4096, pageCount: 64, freelistCount: 1, freeRatio: 0.02 },
            maintenance: { lastOptimizeAt: 0, lastVacuumAt: 0, lastCleanupAt: 0, lastCleanupBytes: 0, lastCleanupFiles: 0, lastBenchmark: null, history: [] },
          });
        case "diagnostics.optimize":
          return ok({
            vacuum: !!inp.vacuum,
            beforeBytes: 1048576,
            afterBytes: 900000,
            savedBytes: 148576,
            durationMs: 42,
            quickCheck: "ok",
            ok: true,
            freelistBefore: 24,
            freelistAfter: 2,
            freeRatioBefore: 0.12,
            freeRatioAfter: 0.01,
            lastOptimizeAt: Date.now(),
            lastVacuumAt: inp.vacuum ? Date.now() : 0,
          });
        case "diagnostics.cleanup":
          return ok({
            dryRun: !!inp.dryRun,
            files: 2,
            bytes: 4096,
            categories: [
              { key: "thumbs", files: 2, bytes: 4096 },
              { key: "tmp", files: 0, bytes: 0 },
              { key: "publishCache", files: 0, bytes: 0 },
              { key: "logs", files: 0, bytes: 0 },
              { key: "screenshots", files: 0, bytes: 0 },
            ],
            scannedAt: Date.now(),
            ...(inp.dryRun ? {} : { recordedAt: Date.now() }),
          });
        case "diagnostics.benchmark":
          return ok({
            timestamp: Date.now(),
            dbReadMs: 1.2,
            dbWriteMs: 3.4,
            auditVerifyMs: 2.1,
            workspaceStatusMs: 0.8,
            totalMs: 18,
            auditEntries: state.audit.length,
            level: "ok",
          });
        case "diagnostics.selfTest":
          return ok({
            ok: true,
            items: [
              { name: "base_de_donnees", ok: true, detail: "SQLite accessible", critical: true },
              { name: "journal_audit_hmac", ok: true, detail: "Chaîne HMAC d'audit intègre", critical: true },
              { name: "workspace_chiffre", ok: true, detail: "Workspace lisible, synchronisé et chiffré", critical: true },
            ],
          });
        case "settings.set": {
          const snap = state.snapshot as Any;
          if (snap?.settings && inp.key) snap.settings[inp.key] = inp.value;
          if (snap?.settings) emit("settings", clone(snap.settings));
          return ok(clone(state.snapshot));
        }
        case "api.status": {
          const api = (state.snapshot as Any).api;
          return ok(clone(api));
        }
        case "api.setEnabled": {
          const api = (state.snapshot as Any).api;
          api.enabled = !!inp.enabled;
          api.listening = !!inp.enabled;
          return ok(clone(api));
        }
        case "library.publish": {
          const target = String(inp.target ?? "instagram");
          const label = (state.connectors as Any[]).find((c) => c.id === inp.connectorId)?.label ?? (target === "instagram" ? "IG @wroomia" : "Page Wroom Studio");
          return ok({
            published: true,
            network: target,
            connectorId: inp.connectorId,
            connectorLabel: label,
            assetId: inp.assetId,
            mediaId: target === "instagram" ? "ig_mock_1" : "fb_mock_1",
            postId: target === "facebook" ? "page_fb_post_1" : null,
            permalink: target === "facebook" ? "https://www.facebook.com/page_fb_post_1" : null,
            at: Date.now(),
          });
        }
        default:
          return ok({});
      }
    }

    function emit(type: string, payload: Any) {
      for (const cb of listeners) cb([{ type, payload, rev: 0 }]);
    }

    const bridge = {
      invoke: (command: string, input?: Any) => {
        calls.push({ command, input: input ?? {} });
        try {
          return Promise.resolve(handle(command, input));
        } catch (e) {
          return Promise.resolve(fail(e instanceof Error ? e.message : String(e)));
        }
      },
      onEvents: (cb: (batch: Any[]) => void) => {
        listeners.add(cb);
        return () => listeners.delete(cb);
      },
      pathForFile: () => "",
      platform: "linux",
    };
    w.__WROOM_E2E_BRIDGE__ = bridge;
    w.__WROOM_E2E__ = { state, calls, emit, handle };
    // The renderer treats a 1.5 s heartbeat gap as a lost engine connection.
    setInterval(() => emit("heartbeat", null), 400);
  }, options);
}

export async function calls(page: Page): Promise<{ command: string; input: Record<string, unknown> }[]> {
  return page.evaluate(() => {
    const w = window as unknown as { __WROOM_E2E__?: { calls: { command: string; input: Record<string, unknown> }[] } };
    return w.__WROOM_E2E__?.calls ?? [];
  });
}

export async function clearCalls(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as unknown as { __WROOM_E2E__?: { calls: unknown[] } };
    if (w.__WROOM_E2E__) w.__WROOM_E2E__.calls.length = 0;
  });
}

export async function emitted(page: Page, type: string, payload: unknown): Promise<void> {
  await page.evaluate(({ type, payload }) => {
    const w = window as unknown as { __WROOM_E2E__?: { emit: (t: string, p: unknown) => void } };
    w.__WROOM_E2E__?.emit(type, payload);
  }, { type, payload });
}

export async function setState(page: Page, patch: Record<string, unknown>): Promise<void> {
  await page.evaluate((patch) => {
    const w = window as unknown as { __WROOM_E2E__?: { state: Record<string, unknown> } };
    if (w.__WROOM_E2E__) Object.assign(w.__WROOM_E2E__.state, patch);
  }, patch);
}

export async function lastCall(page: Page, command: string): Promise<{ command: string; input: Record<string, unknown> } | undefined> {
  const all = await calls(page);
  return [...all].reverse().find((c) => c.command === command);
}
