import { AGENT_VIA_LABEL } from "@shared/api/domain";
import type { AgentUrl } from "@shared/types";
import { cx } from "../lib/ui";
import { t } from "@shared/i18n";

/** R38 — address picker for the agent configuration snippets. */
export function AddressPicker({ urls, value, onChange }: { urls: AgentUrl[]; value: string; onChange: (url: string) => void }) {
  return (
    <div role="radiogroup" aria-label={t("Địa chỉ cho agent")} className="flex flex-wrap gap-1.5">
      {urls.map((u) => {
        const on = u.url === value;
        const status = u.internet ? (u.online ? t("Trực tuyến") : t("chưa trực tuyến")) : null;
        return (
          <button
            key={`${u.via}-${u.url}`}
            type="button"
            role="radio"
            aria-checked={on}
            onClick={() => onChange(u.url)}
            title={u.url}
            className={cx(
              "inline-flex h-8 items-center gap-1.5 rounded-full border px-3 text-sm font-medium transition-colors",
              on ? "border-accent bg-accent-soft text-ink" : "border-line bg-ink/5 text-ink-2 hover:text-ink",
            )}
          >
            <span className={cx("size-2 rounded-full", u.online ? "bg-ok" : "bg-attention")} aria-hidden />
            {t(AGENT_VIA_LABEL[u.via])}
            {status && <span className="text-ink-3">· {status}</span>}
          </button>
        );
      })}
    </div>
  );
}

export const UNREACHABLE_NOTE = "Địa chỉ này chưa trực tuyến — agent ở xa chưa gọi được.";
