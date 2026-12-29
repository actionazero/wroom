// Bridge between the Studio composer (agent mode) and the embedded Agent conversation view.
type AgentSend = (text: string) => Promise<boolean>;

let currentSend: AgentSend | null = null;
let pendingSessionId: string | null = null;
let lastSessionId: string | null = null;

export function registerAgentSend(fn: AgentSend | null): () => void {
  currentSend = fn;
  return () => {
    if (currentSend === fn) currentSend = null;
  };
}

/** Sends a prompt typed in the Studio composer to the embedded agent view. Returns false if unavailable/failed. */
export async function sendAgentPrompt(text: string): Promise<boolean> {
  if (!currentSend) return false;
  return currentSend(text);
}

export function setPendingAgentSession(id: string | null): void {
  pendingSessionId = id;
}

export function takePendingAgentSession(): string | null {
  const id = pendingSessionId;
  pendingSessionId = null;
  return id;
}

export function rememberAgentSession(id: string | null): void {
  lastSessionId = id;
}

export function rememberedAgentSession(): string | null {
  return lastSessionId;
}
