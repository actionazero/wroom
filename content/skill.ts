import skillMd from "../agent-kit/wroom/SKILL.md?raw";
import setupMd from "../agent-kit/wroom/references/setup.md?raw";
import toolsMd from "../agent-kit/wroom/references/tools.md?raw";
import employeesMd from "../agent-kit/wroom/references/employees.md?raw";
import workflowsMd from "../agent-kit/wroom/references/workflows.md?raw";
import troubleshootingMd from "../agent-kit/wroom/references/troubleshooting.md?raw";
import { FACTS } from "./facts";
import { SKILL_FILES, zipStore } from "./zip";

/**
 * The Wroom Agent Skill (R3-SKILL). One source for the website download,
 * the app's "Download skill" / "Install for Claude Code" buttons and the MCP
 * resource `wroom://guide`, so the three never drift apart.
 */
export type SkillFile = (typeof SKILL_FILES)[number];

/**
 * A Windows checkout can hand these files over with CRLF line ends (git's autocrlf). The skill is the same bytes
 * wherever the app or the website is built, so line ends are settled here, once, for every reader.
 */
const lf = (text: string): string => text.replace(/\r\n/g, "\n");

export const SKILL_SOURCES: Record<SkillFile, string> = {
  "wroom/SKILL.md": lf(skillMd),
  "wroom/references/setup.md": lf(setupMd),
  "wroom/references/tools.md": lf(toolsMd),
  "wroom/references/employees.md": lf(employeesMd),
  "wroom/references/workflows.md": lf(workflowsMd),
  "wroom/references/troubleshooting.md": lf(troubleshootingMd),
};

/** File name of the downloadable skill (R3-SKILL.5). */
export const SKILL_ZIP_NAME = `wroom-skill-${FACTS.appVersion}.zip`;

/** The skill as a stored ZIP whose entries are byte-identical to the sources (AC-SKILL-04). */
export function skillZip(): Uint8Array<ArrayBuffer> {
  const enc = new TextEncoder();
  return zipStore(SKILL_FILES.map((name) => ({ name, data: enc.encode(SKILL_SOURCES[name]) })));
}

/** SKILL.md without its YAML front matter: the text agents read (R3-SKILL.8). */
export function skillBody(): string {
  const src = SKILL_SOURCES["wroom/SKILL.md"];
  const m = /^---\n[\s\S]*?\n---\n+/.exec(src);
  return m ? src.slice(m[0].length) : src;
}

/** MCP resource that carries the skill body (AC-MCP-02). */
export const GUIDE_RESOURCE = {
  uri: "wroom://guide",
  name: "wroom-guide",
  title: "Wroom guide for agents",
  description: "How to use the Wroom tools well: check status first, unique request_id, waiting, retries and usage limits.",
  mimeType: "text/markdown",
} as const;
