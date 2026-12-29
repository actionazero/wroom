// In-app guide helper: each screen's "?" opens the guide (sections are rendered by the Guide screen itself).
export const SCREEN_HELP: readonly { prefix: string; slug: string }[] = [
  { prefix: "/studio", slug: "studio" },
  { prefix: "/queue", slug: "queue" },
  { prefix: "/batch", slug: "queue" },
  { prefix: "/library", slug: "library" },
  { prefix: "/accounts", slug: "providers" },
  { prefix: "/employees", slug: "employees" },
  { prefix: "/settings/api", slug: "api" },
  { prefix: "/settings", slug: "start" },
  { prefix: "/guide", slug: "start" },
];

export function helpSlugFor(path: string): string {
  const p = path.split("?")[0] || "/studio";
  for (const h of SCREEN_HELP) if (p === h.prefix || p.startsWith(h.prefix + "/")) return h.slug;
  return "start";
}
