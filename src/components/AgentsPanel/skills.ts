// Skills and imported agent definitions for one open folder. They are what the owner imported.
// Nothing here is invented, and Dream Studio's database is not read.

export const MAX_ROLE_BYTES = 8000;
const MAX_IMPORT_CHARS = 32_000;
const MAX_SKILL_BODY = 6_000;
const MAX_ITEMS = 40;

export interface SkillRecord {
  id: string;
  name: string;
  description: string;
  body: string;
}

export interface AgentTemplate {
  id: string;
  name: string;
  backend: string;
  model: string | null;
  role: string;
  /** reviewer, builder, research, custom, or null for the app profile. */
  profile: string | null;
}

export interface FolderLibrary {
  skills: SkillRecord[];
  templates: AgentTemplate[];
  /** Agent id to the skill ids equipped on it. */
  equipped: Record<string, string[]>;
}

export const emptyLibrary = (): FolderLibrary => ({ skills: [], templates: [], equipped: {} });

const text = (value: unknown) => (typeof value === "string" ? value.trim() : "");

export function instructionBytes(value: string): number {
  return new TextEncoder().encode(value).length;
}

export function roleWithSkills(role: string, skills: SkillRecord[]): string {
  if (skills.length === 0) return role;
  const block = skills.map((skill) => {
    const description = skill.description.trim();
    return [`# Skill: ${skill.name}`, description, skill.body.trim()].filter((part) => part !== "").join("\n");
  }).join("\n\n");
  return role.trim() === "" ? block : `${role.replace(/\s+$/, "")}\n\n${block}`;
}

function newId(prefix: string, name: string): string {
  const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 40) || prefix;
  return `${slug}-${Math.random().toString(36).slice(2, 8)}`;
}

function matterFields(source: string): { fields: Record<string, string>; body: string } | null {
  if (!source.startsWith("---")) return null;
  const end = source.indexOf("\n---", 3);
  if (end === -1) return null;
  const header = source.slice(3, end).replace(/^\r?\n/, "");
  const body = source.slice(end + 4).replace(/^\r?\n/, "").trim();
  const fields: Record<string, string> = {};
  for (const line of header.split(/\r?\n/)) {
    const match = /^([A-Za-z][A-Za-z0-9_-]*):\s*(.*)$/.exec(line);
    if (!match) continue;
    fields[match[1].toLowerCase()] = match[2].trim().replace(/^["']|["']$/g, "");
  }
  return { fields, body };
}

function frontMatter(source: string): { name: string; description: string; body: string } | null {
  const matter = matterFields(source);
  if (!matter) return null;
  return { name: matter.fields.name ?? "", description: matter.fields.description ?? "", body: matter.body };
}

export function parseSkillFile(fileName: string, source: string): SkillRecord {
  if (source.length > MAX_IMPORT_CHARS) throw new Error(`${fileName} is too large to import.`);
  const trimmed = source.trim();
  if (trimmed === "") throw new Error(`${fileName} is empty.`);
  if (trimmed.startsWith("{") || trimmed.startsWith("[")) {
    const data = JSON.parse(trimmed) as unknown;
    const row = Array.isArray(data) ? data[0] : (data && typeof data === "object" && "skills" in data && Array.isArray((data as { skills: unknown }).skills) ? (data as { skills: unknown[] }).skills[0] : data);
    if (!row || typeof row !== "object") throw new Error(`${fileName} has no skill.`);
    const record = row as Record<string, unknown>;
    const name = text(record.name);
    if (name === "") throw new Error(`${fileName} needs a name.`);
    const body = text(record.body ?? record.instructions ?? record.content);
    if (body === "") throw new Error(`${name} needs a body.`);
    return { id: newId("skill", name), name: name.slice(0, 80), description: text(record.description).slice(0, 400), body: body.slice(0, MAX_SKILL_BODY) };
  }
  const matter = frontMatter(trimmed);
  const fallback = fileName.replace(/\.(md|markdown|txt)$/i, "").trim() || "Skill";
  const name = (matter?.name || fallback).slice(0, 80);
  const body = (matter ? matter.body : trimmed).slice(0, MAX_SKILL_BODY);
  if (body.trim() === "") throw new Error(`${fileName} needs the skill text after its name.`);
  return { id: newId("skill", name), name, description: (matter?.description ?? "").slice(0, 400), body };
}

const PROFILES = new Set(["reviewer", "builder", "research", "custom"]);

function oneAgent(row: unknown, index: number): AgentTemplate {
  if (!row || typeof row !== "object") throw new Error(`Agent ${index + 1} is not an object.`);
  const record = row as Record<string, unknown>;
  const name = text(record.name);
  if (name === "") throw new Error(`Agent ${index + 1} needs a name.`);
  const backend = text(record.backend ?? record.provider);
  if (backend === "") throw new Error(`${name} needs a provider.`);
  const profileText = text(record.profile);
  if (profileText !== "" && !PROFILES.has(profileText)) throw new Error(`${name} has a profile this app does not use.`);
  const modelText = record.model === null || record.model === undefined ? "" : text(record.model);
  return {
    id: newId("agent", name),
    name: name.slice(0, 80),
    backend: backend.slice(0, 40),
    model: modelText === "" ? null : modelText.slice(0, 120),
    role: text(record.role ?? record.instructions).slice(0, MAX_ROLE_BYTES),
    profile: profileText === "" ? null : profileText
  };
}

export function parseAgentImport(source: string): AgentTemplate[] {
  if (source.length > MAX_IMPORT_CHARS) throw new Error("That file is too large to import.");
  let data: unknown;
  try {
    data = JSON.parse(source);
  } catch {
    throw new Error("That file is not JSON.");
  }
  const rows = Array.isArray(data) ? data : (data && typeof data === "object" && Array.isArray((data as { agents?: unknown }).agents) ? (data as { agents: unknown[] }).agents : [data]);
  if (rows.length === 0) throw new Error("That file has no agents.");
  if (rows.length > MAX_ITEMS) throw new Error(`Import at most ${MAX_ITEMS} agents at a time.`);
  return rows.map(oneAgent);
}

function markdownAgent(fileName: string, source: string): AgentTemplate {
  if (source.length > MAX_IMPORT_CHARS) throw new Error(`${fileName} is too large to import.`);
  const trimmed = source.trim();
  if (trimmed === "") throw new Error(`${fileName} is empty.`);
  const matter = matterFields(trimmed);
  const body = matter ? matter.body : trimmed;
  const heading = /^#\s+(.+)$/m.exec(body)?.[1]?.trim() ?? "";
  const fallback = fileName.replace(/\.(md|markdown|txt)$/i, "").trim();
  const name = (matter?.fields.name || heading || fallback).slice(0, 80);
  if (name === "") throw new Error(`${fileName} needs a name.`);
  const description = matter?.fields.description ?? "";
  const role = [description, body].filter((part) => part.trim() !== "").join("\n\n").slice(0, MAX_ROLE_BYTES);
  const backend = (matter?.fields.provider || matter?.fields.backend || "").toLowerCase();
  const profileText = matter?.fields.profile ?? "";
  if (profileText !== "" && !PROFILES.has(profileText)) throw new Error(`${name} has a profile this app does not use.`);
  const modelText = matter?.fields.model ?? "";
  return {
    id: newId("agent", name),
    name,
    backend: backend.slice(0, 40),
    model: modelText === "" ? null : modelText.slice(0, 120),
    role,
    profile: profileText === "" ? null : profileText
  };
}

/** JSON stays a list of agents that each name a provider. Markdown is one agent: the name and the instructions, with the provider optional. */
export function parseAgentFile(fileName: string, source: string): AgentTemplate[] {
  const trimmed = source.trim();
  const json = /\.json$/i.test(fileName) || trimmed.startsWith("{") || trimmed.startsWith("[");
  return json ? parseAgentImport(source) : [markdownAgent(fileName, source)];
}

export function normalizeLibrary(value: unknown): FolderLibrary {
  const empty = emptyLibrary();
  if (!value || typeof value !== "object") return empty;
  const record = value as Partial<FolderLibrary>;
  const skills = Array.isArray(record.skills) ? record.skills.filter((skill): skill is SkillRecord => !!skill && typeof skill.id === "string" && typeof skill.name === "string" && typeof skill.body === "string").slice(0, MAX_ITEMS) : [];
  const templates = Array.isArray(record.templates) ? record.templates.filter((item): item is AgentTemplate => !!item && typeof item.id === "string" && typeof item.name === "string" && typeof item.backend === "string").slice(0, MAX_ITEMS) : [];
  const equipped: Record<string, string[]> = {};
  if (record.equipped && typeof record.equipped === "object") {
    for (const [agentId, ids] of Object.entries(record.equipped)) {
      if (Array.isArray(ids)) equipped[agentId] = ids.filter((id): id is string => typeof id === "string" && skills.some((skill) => skill.id === id));
    }
  }
  return { skills: skills.map((skill) => ({ ...skill, description: typeof skill.description === "string" ? skill.description : "" })), templates, equipped };
}
