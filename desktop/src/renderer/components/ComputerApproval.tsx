import { Camera, Keyboard, MousePointer2, MousePointerClick, ShieldAlert } from "lucide-react";
import { useEffect, useState } from "react";
import { isComputerTool } from "@shared/computer";
import type { AgentApproval } from "@shared/agent";
import { t } from "@shared/i18n";
import { act, call } from "../lib/api";
import { setState, useUi } from "../lib/store";
import { Dialog } from "./Overlay";
import { Button, Spinner } from "./ui";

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
  library_search: "Rechercher dans la Bibliothèque",
  generate_image: "Générer une image",
  generate_video: "Générer une vidéo",
  media_job_status: "Suivre une génération",
  edit_image: "Retoucher une image",
  library_publish: "Publier un média",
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

const RISK_HINT: Record<string, string> = {
  run_shell: "Commande exécutée dans la sandbox (réseau coupé par défaut, fichiers limités au dossier de travail).",
  run_python: "Script Python exécuté dans la sandbox (réseau coupé, fichiers limités au dossier de travail).",
  write_file: "Écriture dans le dossier de travail de Wroom.",
  delete_file: "Suppression dans le dossier de travail de Wroom.",
  browser_click: "Interaction dans le navigateur piloté (session et profil Wroom).",
  browser_type: "Saisie de texte dans le navigateur piloté (session et profil Wroom).",
  browser_key: "Envoi d'une touche au navigateur piloté.",
  email_send: "Envoi d'un e-mail en votre nom.",
  telegram_send_message: "Envoi d'un message Telegram en votre nom.",
  discord_send_message: "Envoi d'un message sur Discord.",
  slack_send_message: "Envoi d'un message sur Slack.",
  whatsapp_send_message: "Envoi d'un message WhatsApp en votre nom.",
  webhook_post: "Requête HTTP sortante vers un webhook configuré.",
  github_create_issue: "Création d'une issue sur GitHub.",
  notion_create_page: "Création d'une page dans Notion.",
  skill_create: "Création d'un outil personnalisé exécutable par l'agent.",
  generate_image: "Lance une génération d'image auprès du fournisseur configuré (des crédits peuvent être consommés).",
  generate_video: "Lance une génération de vidéo auprès du fournisseur configuré (des crédits peuvent être consommés et cela peut prendre plusieurs minutes).",
  library_publish: "Publie un média sur Instagram ou une Page Facebook en votre nom : action externe et irréversible.",
};

function riskHint(tool: string): string {
  if (tool.startsWith("computer_")) return "Contrôle réel du clavier/pointeur ou capture de votre écran Wayland.";
  return RISK_HINT[tool] ?? "";
}

function formatArguments(args: AgentApproval["arguments"]): string {
  if (!args || Object.keys(args).length === 0) return "";
  return JSON.stringify(args, null, 2);
}

/** Global modal shown when Computer Use runs with the « ask » approval scope. */
export function ComputerApprovalDialog() {
  const approval = useUi((s) => s.approval);
  const [busy, setBusy] = useState(false);
  const [preview, setPreview] = useState<string | null>(null);
  const [previewError, setPreviewError] = useState(false);

  useEffect(() => {
    setPreview(null);
    setPreviewError(false);
    if (!approval || approval.kind === "agent" || approval.tool === "screenshot") return;
    let live = true;
    call<{ dataUrl: string }>("computer.preview", {}, { quiet: true }).then(
      (r) => live && r?.dataUrl && setPreview(r.dataUrl),
      () => live && setPreviewError(true),
    );
    return () => {
      live = false;
    };
  }, [approval]);

  const decide = async (current: AgentApproval, allow: boolean, scope?: "once" | "task" | "site" | "always") => {
    setBusy(true);
    const payload = scope && allow ? { id: current.id, allow, scope } : { id: current.id, allow };
    await act("computer.resolveApproval", payload);
    setBusy(false);
    setState((s) => (s.approval?.id === current.id ? { approval: null } : {}));
  };

  if (!approval) return null;
  const args = formatArguments(approval.arguments);
  const isAgent = approval.kind === "agent";
  const hint = riskHint(approval.tool);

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
          {isAgent && (
            <>
              <Button variant="ghost" onClick={() => void decide(approval, true, "task")} disabled={busy} title={t("Autoriser cet outil pour la tâche en cours uniquement")}>
                {t("Pour cette tâche")}
              </Button>
              {approval.site && (
                <Button variant="ghost" onClick={() => void decide(approval, true, "site")} disabled={busy} title={t("Autoriser cet outil pour {site} uniquement", { site: approval.site })}>
                  {t("Pour ce site")}
                </Button>
              )}
              <Button variant="ghost" onClick={() => void decide(approval, true, "always")} disabled={busy} title={t("Autorise cet outil pour les prochaines exécutions de l'agent")}>
                {t("Toujours autoriser cet outil")}
              </Button>
            </>
          )}
          <span className="flex-1" />
          <Button variant="ghost" onClick={() => void decide(approval, false)} disabled={busy} data-autofocus>
            {t("Refuser")}
          </Button>
          <Button variant="primary" onClick={() => void decide(approval, true, isAgent ? "once" : undefined)} loading={busy} title={isAgent ? t("Autoriser cette action une seule fois") : undefined}>
            {isAgent ? t("Une fois") : t("Autoriser")}
          </Button>
        </>
      }
    >
      <p className="leading-relaxed">{isAgent ? t("L'agent Wroom veut exécuter cet outil. Vérifiez les arguments avant d'autoriser.") : t("Wroom veut utiliser Computer Use. Vérifiez les arguments avant d'autoriser.")}</p>
      {hint && (
        <p className="mt-2 rounded-[10px] bg-attention/10 px-3 py-2 text-sm text-ink-2" role="note">
          {t(hint)}
        </p>
      )}
      {isAgent && (
        <p className="mt-2 text-xs text-ink-3">{t("Astuce : pour un usage autonome borné (quota + expiration), créez une capacité Sentinel dans Objectifs.")}</p>
      )}
      {!isAgent && approval.tool !== "screenshot" && (
        <div className="mt-3 overflow-hidden rounded-[12px] border border-line bg-ink/5">
          {preview ? (
            <img src={preview} alt={t("Aperçu de l'écran")} className="max-h-44 w-full object-contain" />
          ) : previewError ? (
            <div className="px-3 py-2 text-xs text-ink-3" role="status">{t("Aperçu indisponible (capture d'écran impossible).")}</div>
          ) : (
            <div className="flex items-center gap-2 px-3 py-2 text-xs text-ink-3" role="status"><Spinner className="size-3.5" /> {t("Chargement de l'aperçu…")}</div>
          )}
        </div>
      )}
      <dl className="mt-4 flex flex-col gap-3 text-sm">
        {isAgent && approval.site && (
          <div>
            <dt className="text-ink-3">{t("Site concerné")}</dt>
            <dd className="mt-1 font-mono text-xs text-ink">{approval.site}</dd>
          </div>
        )}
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
