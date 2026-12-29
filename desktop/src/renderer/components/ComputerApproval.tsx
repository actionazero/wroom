import { Camera, Keyboard, MousePointer2, MousePointerClick, ShieldAlert } from "lucide-react";
import { useState } from "react";
import { isComputerTool, type ComputerApproval } from "@shared/computer";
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

function formatArguments(args: ComputerApproval["arguments"]): string {
  if (!args || Object.keys(args).length === 0) return "";
  return JSON.stringify(args, null, 2);
}

/** Global modal shown when Computer Use runs with the « ask » approval scope. */
export function ComputerApprovalDialog() {
  const approval = useUi((s) => s.approval);
  const [busy, setBusy] = useState(false);

  const decide = async (current: ComputerApproval, allow: boolean) => {
    setBusy(true);
    await act("computer.resolveApproval", { id: current.id, allow });
    setBusy(false);
    setState((s) => (s.approval?.id === current.id ? { approval: null } : {}));
  };

  if (!approval) return null;
  const args = formatArguments(approval.arguments);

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
          {t("Approbation Computer Use")}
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
      <p className="leading-relaxed">{t("Wroom veut utiliser Computer Use. Vérifiez les arguments avant d'autoriser.")}</p>
      <dl className="mt-4 flex flex-col gap-3 text-sm">
        <div>
          <dt className="text-ink-3">{t("Outil")}</dt>
          <dd className="mt-1 inline-flex items-center gap-2 font-semibold text-ink">
            <ToolIcon tool={isComputerTool(approval.tool) ? approval.tool : ""} />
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
