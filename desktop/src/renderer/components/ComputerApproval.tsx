import { Camera, Keyboard, MousePointer2, MousePointerClick, ShieldAlert } from "lucide-react";
import { useState } from "react";
import { isComputerTool } from "@shared/computer";
import type { AgentApproval } from "@shared/agent";
import { t } from "@shared/i18n";
import { act } from "../lib/api";
import { setState, useUi } from "../lib/store";
import { Dialog } from "./Overlay";
import { Button } from "./ui";

const TOOL_LABEL: Record<string, string> = {
  screenshot: "Capture d'écran",
  cursor_move: "Déplacer le curseur",
  click: "Clic",
  type_text: "Saisir du texte",
  press_key: "Touche du clavier",
  read_file: "Lire un fichier",
  write_file: "Écrire un fichier",
  delete_file: "Supprimer un fichier",
  list_files: "Lister les fichiers",
  run_shell: "Exécuter une commande",
  run_python: "Exécuter du Python",
  web_fetch: "Lire une page web",
  web_search: "Recherche web",
  browser_open: "Ouvrir une page",
  browser_read: "Lire la page",
  browser_click: "Cliquer dans la page",
  browser_type: "Saisir dans la page",
  browser_key: "Touche dans la page",
  browser_screenshot: "Capture de page",
  create_document: "Créer un document",
  ocr_image: "OCR d'image",
  voice_transcribe: "Transcrire l'audio",
  voice_speak: "Lire à voix haute",
  memory_save: "Enregistrer en mémoire",
  memory_search: "Rechercher en mémoire",
  goal_add: "Créer un objectif",
  goal_update: "Mettre à jour un objectif",
  workflow_create: "Créer une automatisation",
  skill_create: "Créer un outil",
  email_send: "Envoyer un e-mail",
  email_list: "Lire les e-mails",
  email_read: "Lire un e-mail",
  telegram_send_message: "Envoyer un message Telegram",
  discord_send_message: "Envoyer sur Discord",
  slack_send_message: "Envoyer sur Slack",
  whatsapp_send_message: "Envoyer sur WhatsApp",
  github_create_issue: "Créer une issue GitHub",
  notion_create_page: "Créer une page Notion",
};

function toolLabel(tool: string): string {
  const label = TOOL_LABEL[tool];
  return label ? t(label) : tool;
}

function ToolIcon({ tool }: { tool: string }) {
  const cls = "size-4";
  if (tool === "screenshot") return <Camera className={cls} aria-hidden />;
  if (tool === "type_text" || tool === "press_key") return <Keyboard className={cls} aria-hidden />;
  if (tool === "click") return <MousePointerClick className={cls} aria-hidden />;
  return <MousePointer2 className={cls} aria-hidden />;
}

function formatArguments(args: AgentApproval["arguments"]): string {
  if (!args || Object.keys(args).length === 0) return "";
  return JSON.stringify(args, null, 2);
}

/** Global modal shown when Computer Use runs with the « ask » approval scope. */
export function ComputerApprovalDialog() {
  const approval = useUi((s) => s.approval);
  const [busy, setBusy] = useState(false);

  const decide = async (current: AgentApproval, allow: boolean) => {
    setBusy(true);
    await act("computer.resolveApproval", { id: current.id, allow });
    setBusy(false);
    setState((s) => (s.approval?.id === current.id ? { approval: null } : {}));
  };

  if (!approval) return null;
  const args = formatArguments(approval.arguments);
  const isAgent = approval.kind === "agent";

  return (
    <Dialog
      open
      onClose={() => {
        if (!busy) void decide(approval, false);
      }}
      dismissable={!busy}
      title={
        <span className="inline-flex items-center gap-2">
          <ShieldAlert className="size-5 text-attention-ink" aria-hidden />
          {isAgent ? t("Approbation d'outil") : t("Approbation Computer Use")}
        </span>
      }
      width={520}
      footer={
        <>
          <Button variant="ghost" onClick={() => void decide(approval, false)} disabled={busy} data-autofocus>
            {t("Refuser")}
          </Button>
          <Button variant="primary" onClick={() => void decide(approval, true)} loading={busy}>
            {t("Autoriser")}
          </Button>
        </>
      }
    >
      <p className="leading-relaxed">{isAgent ? t("L'agent Wroom veut exécuter cet outil. Vérifiez les arguments avant d'autoriser.") : t("Wroom veut utiliser Computer Use. Vérifiez les arguments avant d'autoriser.")}</p>
      <dl className="mt-4 flex flex-col gap-3 text-sm">
        <div>
          <dt className="text-ink-3">{t("Outil")}</dt>
          <dd className="mt-1 inline-flex items-center gap-2 font-semibold text-ink">
            <ToolIcon tool={isAgent ? "" : isComputerTool(approval.tool) ? approval.tool : ""} />
            {toolLabel(approval.tool)}
            <code className="rounded bg-ink/5 px-1.5 py-0.5 font-mono text-xs font-normal text-ink-2">{approval.tool}</code>
          </dd>
        </div>
        <div>
          <dt className="text-ink-3">{t("Arguments")}</dt>
          <dd className="mt-1">
            {args ? (
              <pre className="max-h-56 overflow-auto rounded-[10px] bg-ink/5 p-3 font-mono text-xs leading-relaxed text-ink" data-testid="computer-approval-args">
                {args}
              </pre>
            ) : (
              <span className="text-ink-3">{t("Aucun argument")}</span>
            )}
          </dd>
        </div>
      </dl>
    </Dialog>
  );
}
