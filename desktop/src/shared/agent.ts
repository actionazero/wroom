// Shared types for the agent platform (agent runs, goals, workflows, connectors, MCP, audit).
export interface AgentApproval {
  id: string;
  kind?: "computer" | "agent" | string;
  tool: string;
  arguments: Record<string, unknown>;
  /** Tâche/exécution en cours (portée « pour cette tâche »). */
  taskId?: string;
  /** Domaine concerné (portée « pour ce site »), absent si inconnu. */
  site?: string | null;
}

export interface AgentPlan {
  steps: string[];
  current?: number;
  note?: string;
}

export interface AgentToolCall {
  id: string;
  name: string;
  arguments: Record<string, unknown>;
}

export interface AgentMessage {
  id?: number;
  sessionId?: string;
  runId?: string | null;
  role: "user" | "assistant" | "tool" | "system";
  content: string;
  toolCalls?: AgentToolCall[] | null;
  toolCallId?: string | null;
  toolName?: string | null;
  ok?: boolean | null;
  createdAt?: number;
}

export interface RoutingProviderStatus {
  id: string;
  label: string;
  kind: string;
  model: string;
  state: string;
  rank?: number | null;
  inCooldown: boolean;
  failures: number;
  calls: number;
  avgLatencyMs?: number | null;
  lastLatencyMs?: number | null;
  lastError?: string | null;
  probeLatencyMs?: number | null;
}

export interface RoutingStatus {
  preference: string;
  providers: RoutingProviderStatus[];
}

export interface RagStatus {
  total: number;
  workspace: number;
  library: number;
  embeddingModel: string;
  lastIndexedAt: number;
  lastIndexed?: Record<string, unknown> | null;
  autoIndex: boolean;
  autoContext: boolean;
}

export interface RagSourceHit {
  kind: string;
  ref: string;
  title?: string;
  snippet?: string;
  score?: number;
  semantic?: boolean;
}

export interface RunSummary {
  steps: number;
  toolDurationMs: number;
  elapsedMs: number;
  failures: number;
  tokens: number;
  costUsd: number;
  model: string;
}

export interface AgentRun {
  id: string;
  sessionId: string;
  goal: string;
  status: "running" | "completed" | "failed" | "cancelled" | string;
  source: string;
  providerId?: string | null;
  model?: string | null;
  origin?: string | null;
  agentId?: string | null;
  plan?: AgentPlan | null;
  result?: string | null;
  error?: string | null;
  steps: number;
  reasoningEffort?: string | null;
  hasCheckpoint?: boolean;
  createdAt: number;
  endedAt?: number | null;
}

export interface AgentSession {
  id: string;
  title: string;
  employeeId?: string | null;
  parentId?: string | null;
  kind?: "main" | "side" | "fork" | string;
  createdAt: number;
  updatedAt: number;
  messageCount?: number;
  project?: string;
  tags?: string;
}

export interface AgentTool {
  name: string;
  description: string;
  inputSchema?: Record<string, unknown>;
  policy?: "allow" | "ask" | "deny";
  skillId?: string;
}

export interface AuditEntry {
  id: number;
  ts: number;
  runId?: string | null;
  sessionId?: string | null;
  kind: string;
  tool?: string | null;
  arguments?: unknown;
  decision?: string | null;
  status: string;
  result?: string | null;
  durationMs?: number | null;
}

export interface GoalMilestone {
  text: string;
  done?: boolean;
}

export interface AgentProfile {
  id: string;
  name: string;
  role: string;
  instructions: string;
  providerId?: string | null;
  model?: string | null;
  tools: string[];
  maxSteps: number;
  color: string;
  enabled: boolean;
  createdAt?: number;
  updatedAt?: number;
}

export interface GoalTask {
  id: string;
  goalId: string;
  title: string;
  prompt: string;
  dependsOn: string[];
  agentId?: string | null;
  status: "todo" | "running" | "done" | "failed" | "cancelled" | string;
  runId?: string | null;
  sessionId?: string | null;
  result?: string | null;
  error?: string | null;
  position: number;
  createdAt?: number;
  updatedAt?: number;
}

export interface Goal {
  id: string;
  title: string;
  description: string;
  status: "active" | "paused" | "done" | "archived" | string;
  progress: number;
  milestones: GoalMilestone[];
  autonomy?: "manual" | "auto" | string;
  orchestrating?: boolean;
  tasks?: GoalTask[];
  createdAt?: number;
  updatedAt?: number;
}

export interface SentinelCapability {
  id: string;
  tool: string;
  site: string;
  label: string;
  maxUses: number;
  used: number;
  remaining?: number | null;
  expiresAt?: number | null;
  revokedAt?: number | null;
  createdAt: number;
  active: boolean;
  risk?: "read" | "write" | "system" | "external" | string;
  sensitive?: boolean;
}

export interface Workflow {
  id: string;
  name: string;
  enabled: boolean;
  triggerKind: "manual" | "interval" | "daily" | "cron" | "rss" | "webhook" | string;
  triggerConfig: Record<string, unknown>;
  prompt: string;
  sessionId?: string | null;
  lastRunAt?: number | null;
  lastStatus?: string | null;
  lastError?: string | null;
  createdAt?: number;
  updatedAt?: number;
}

export interface ConnectorKindField {
  name: string;
  label: string;
  secret?: boolean;
  required?: boolean;
  type?: string;
}

export interface ConnectorKind {
  kind: string;
  label: string;
  description: string;
  fields: ConnectorKindField[];
}

export interface Connector {
  id: string;
  kind: string;
  label: string;
  config: Record<string, unknown>;
  enabled: boolean;
  secretsSet?: string[];
  secretsLocked?: boolean;
  lastCheck?: number | null;
  lastError?: string | null;
}

export interface McpServer {
  id: string;
  label: string;
  transport: "http" | "stdio" | string;
  url?: string | null;
  command?: string | null;
  args?: unknown;
  env?: Record<string, unknown>;
  hasHeaders?: boolean;
  enabled: boolean;
  status?: string | null;
  lastError?: string | null;
  toolCount?: number;
}

export interface SkillTool {
  id: string;
  name: string;
  description: string;
  language: string;
  code?: string;
  enabled?: boolean;
  source?: "manual" | "learned" | "auto" | string;
  sourceRunId?: string | null;
  usageCount?: number;
  successCount?: number;
  failureCount?: number;
  lastUsedAt?: number | null;
  version?: number;
  createdAt?: number;
  updatedAt?: number;
}

export interface AgentSettings {
  maxSteps: number;
  heartbeatEnabled: boolean;
  heartbeatIntervalMin: number;
  heartbeatQuietStart: string;
  heartbeatQuietEnd: string;
  searxUrl: string;
  embeddingModel: string;
  voiceModelPath: string;
  voicePiperModel: string;
  voiceLang: "fr" | "en" | string;
  voiceRate: string;
  voiceName: string;
  browserPort: number;
  allowUnsandboxed: boolean;
  allowPrivateNetwork: boolean;
  retentionDays: number;
  memoryReflection: boolean;
  autoLearnSkills?: boolean;
  maxTokensPerRun: number;
  contextCompaction: boolean;
  contextMaxTokens: number;
  utilityModel: string;
  purchaseGuard: boolean;
  blockedDomains: string;
  egressAllowedDomains: string;
  egressBlockedMethods: string;
  egressDomainMethods: string;
  egressMaxResponseMb: number;
  egressBlockExecutables: boolean;
  injectionStrict: boolean;
  injectionExtraPatterns: string;
  injectionWatchedTools: string;
  budgetRules: string;
  egressProxyUrl: string;
  egressProxyRunning: boolean;
  assistantName: string;
  assistantPersonality: string;
  /** Ville / quartier pour les recherches locales (vide = détection IP automatique). */
  userLocation: string;
  /** Latitude / longitude mises en cache pour la position enregistrée (ou détectée par IP). */
  userLat?: string;
  userLon?: string;
  userLocationSource?: string;
  /** Préférences personnelles durables (aliments, budget, style…). */
  userPreferences: string;
  /** Intérêts et contexte personnel (mémoire). */
  userInterests: string;
  notifyPush: boolean;
  notifyTelegram: boolean;
  notifyWhatsapp: boolean;
  reasoningEffort: string;
  modelRouting: string;
  ragAutoContext: boolean;
  ragAutoIndex: boolean;
  autoResumeInterrupted: boolean;
  pricingOverrides: string;
  autoBackup: boolean;
  backupIntervalHours: number;
  backupRetentionDays: number;
  backupMaxCount: number;
  autoRepair: boolean;
  sessionMaxTokens: number;
  sessionMaxCostUsd: number;
  workspaceMaxFileMb: number;
  workspaceMaxTotalMb: number;
  auditCheckpointEnabled: boolean;
  auditCheckpointIntervalHours: number;
  retentionMessagesDays?: number;
  retentionAuditDays?: number;
  retentionRunsDays?: number;
  retentionBackupsDays?: number;
  backupHasPassphrase: boolean;
  inboundWebhookSecret: string;
}

export interface BrowserStatus {
  running: boolean;
  paused?: boolean;
  port: number;
  visible?: boolean;
  browser?: string | null;
  profileDir: string;
  binary?: string | null;
  title?: string;
  url?: string;
}

export interface VoiceStatus {
  whisperBinary: string | null;
  ttsBinary: string | null;
  piperBinary?: string | null;
  piperModel?: string | null;
  canSpeakPiper?: boolean;
  recorderBinary: string | null;
  modelPath: string | null;
  defaultModelPath: string;
  canTranscribe: boolean;
  canRecord: boolean;
  canSpeak: boolean;
  bargeInAvailable?: boolean;
}

export interface AgentEvent {
  type: string;
  payload: unknown;
}

export interface SpaceSummary {
  id: string;
  title: string;
  description: string;
  icon: string;
  state?: Record<string, unknown>;
  updatedAt?: number;
  createdAt?: number;
  shareToken?: string | null;
  editToken?: string | null;
  refreshMinutes?: number;
  lastRefreshAt?: number | null;
}

export interface Space extends SpaceSummary {
  html: string;
}

export interface Idea {
  id: string;
  title: string;
  description: string;
  status: "new" | "accepted" | "done" | "dismissed" | string;
  source: string;
  createdAt?: number;
  updatedAt?: number;
}

export interface ServiceStatus {
  installed: boolean;
  enabled: boolean;
  active: boolean;
  state?: string;
  enabledState?: string;
  unitPath?: string;
  background?: boolean;
  message?: string;
}
