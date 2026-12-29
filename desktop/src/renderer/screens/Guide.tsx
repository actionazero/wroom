import { BookOpen } from "lucide-react";
import { t } from "@shared/i18n";
import { SectionTitle } from "../components/ui";

const SECTIONS: { title: string; body: string[] }[] = [
  {
    title: "Démarrer",
    body: [
      "Wroom est une application de bureau locale-first pour générer des images et des vidéos, discuter avec des IA et faire travailler des employés IA. Elle s'appuie sur les fournisseurs que vous configurez : Ollama local pour le texte, OpenRouter pour les images et vidéos, ou toute API compatible OpenAI.",
      "Ollama local : installez un modèle (par exemple gemma4:e2b) puis cliquez sur Tester dans Fournisseurs. OpenRouter : renseignez votre clé API pour les images et vidéos.",
    ],
  },
  {
    title: "Fournisseurs",
    body: [
      "Configurez les moteurs qui font tourner Wroom : Ollama en local pour le texte, OpenRouter pour les images et vidéos, ou toute API compatible OpenAI.",
      "Les clés API sont stockées localement dans vos données Wroom.",
    ],
  },
  {
    title: "Studio",
    body: ["Studio : décrivez une image ou une vidéo, choisissez le mode (texte ou référence), puis envoyez. Le résultat arrive dans la file d'attente puis dans la bibliothèque."],
  },
  {
    title: "File d'attente",
    body: ["File d'attente : suivez les tâches en cours, relancez les échecs et ouvrez les résultats."],
  },
  {
    title: "Bibliothèque",
    body: ["Bibliothèque : retrouvez toutes les images et vidéos générées, avec leurs prompts."],
  },
  {
    title: "Employés",
    body: ["Employés : créez des employés IA (identité, âme, mémoire) et confiez-leur des tâches. Leurs réponses sont générées avec le fournisseur de chat actif."],
  },
  {
    title: "API & MCP",
    body: [
      "API & MCP : activez l'API locale pour que des agents (Claude, Cursor, n8n…) créent des tâches et lisent les résultats via REST ou MCP.",
      "REST : http://127.0.0.1:47821/v1 · MCP : http://127.0.0.1:47821/mcp",
    ],
  },
];

export function Guide({ slug }: { slug?: string }) {
  void slug;
  return (
    <div className="scroll-area h-full overflow-y-auto px-8 pb-12 pt-4">
      <SectionTitle sub={t("Guide de Wroom")} help={false}>
        <span className="inline-flex items-center gap-2">
          <BookOpen className="size-5 text-ink-2" aria-hidden />
          {t("Guide de Wroom")}
        </span>
      </SectionTitle>
      <div className="mt-5 grid gap-4">
        {SECTIONS.map((s) => (
          <section key={s.title} className="glass-card rounded-lg p-5">
            <h2 className="text-md font-semibold text-ink">{t(s.title)}</h2>
            <div className="mt-2 flex flex-col gap-2 text-sm leading-relaxed text-ink-2">
              {s.body.map((p) => (
                <p key={p}>{t(p)}</p>
              ))}
            </div>
          </section>
        ))}
      </div>
    </div>
  );
}
