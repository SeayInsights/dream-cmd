// Skills and imported agent definitions for one open folder. They are what the owner imported.
// Nothing here is invented, and Dream Studio's database is not read.

export const MAX_ROLE_BYTES = 8000;
const MAX_IMPORT_CHARS = 32_000;
const MAX_SKILL_BODY = 6_000;
const MAX_ITEMS = 80;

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

/** A package from a catalog folder: the agent definitions and the skills that belong with it. */
export interface ImportPackage {
  id: string;
  description: string;
  /** The first agent in the package, kept so an older saved library still opens. */
  templateId: string;
  templateIds: string[];
  skillIds: string[];
}

export interface FolderLibrary {
  skills: SkillRecord[];
  templates: AgentTemplate[];
  packages: ImportPackage[];
  /** Agent id to the skill ids equipped on it. */
  equipped: Record<string, string[]>;
}

export const blankSkill = (): SkillRecord => ({ id: newId("skill", "new skill"), name: "", description: "", body: "" });
export const blankTemplate = (): AgentTemplate => ({ id: newId("agent", "new agent"), name: "", backend: "", model: null, role: "", profile: null });

/** The agents and skills in this folder's library as one JSON file the owner can keep or bring into another project. Which skills are equipped on which agent stays behind: those ids belong to this project. */
export function exportLibrary(library: FolderLibrary): string {
  return JSON.stringify({ agents: library.templates.map(({ id: _id, ...rest }) => rest), skills: library.skills.map(({ id: _id, ...rest }) => rest) }, null, 2);
}

export const emptyLibrary = (): FolderLibrary => ({ skills: [], templates: [], packages: [], equipped: {} });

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

export type ImportKind = "folder" | "json" | "markdown" | "other";

export interface ImportSource {
  path: string;
  text: string;
}

/** A directory the folder picker returns. Tests pass a stand-in with the same shape. */
export interface ImportDirectory {
  entries(): AsyncIterable<[string, ImportNode]>;
}

export interface ImportNode {
  kind: "file" | "directory";
  getFile?: () => Promise<{ size: number; text: () => Promise<string> }>;
  entries?: () => AsyncIterable<[string, ImportNode]>;
}

const SKIP_IMPORT_DIRS = new Set([".git", "node_modules", "target", "build", ".pytest_cache", "__pycache__"]);
const IMPORT_TEXT = /\.(md|markdown|txt|yml|yaml|json)$/i;
const MAX_IMPORT_FILES = 4000;
const MAX_IMPORT_FILE_BYTES = 256_000;

/** Every text file under a chosen folder. The browser folder input returns one file in this window, so the folder is read here instead. Reading a file while the folder listing is still open drops the rest of the names, so the names are taken first. */
export async function filesFromDirectory(root: ImportDirectory): Promise<ImportSource[]> {
  const out: ImportSource[] = [];
  const walk = async (node: ImportDirectory, prefix: string) => {
    const listed: [string, ImportNode][] = [];
    for await (const pair of node.entries()) {
      listed.push(pair);
      if (listed.length + out.length >= MAX_IMPORT_FILES) break;
    }
    for (const [name, entry] of listed) {
      if (out.length >= MAX_IMPORT_FILES) return;
      const path = prefix ? `${prefix}/${name}` : name;
      if (entry.kind === "directory") {
        if (SKIP_IMPORT_DIRS.has(name) || !entry.entries) continue;
        await walk({ entries: entry.entries.bind(entry) }, path);
        continue;
      }
      if (!IMPORT_TEXT.test(name) || !entry.getFile) continue;
      const file = await entry.getFile();
      if (file.size > MAX_IMPORT_FILE_BYTES) continue;
      out.push({ path, text: (await file.text()).replace(/^\uFEFF/, "") });
    }
  };
  await walk(root, "");
  return out;
}

export interface ClassifiedImport {
  packages: ImportPackage[];
  templates: AgentTemplate[];
  skills: SkillRecord[];
  skipped: string[];
}

interface PackIndexEntry {
  id: string;
  description: string;
  skills: string[];
  agents: string[];
}

const normPath = (path: string) => path.replace(/\\/g, "/").replace(/^\.?\//, "");

function skillIdentity(path: string, source: string, id?: string): SkillRecord {
  const fileName = normPath(path).split("/").pop() || "skill.md";
  const skill = parseSkillFile(fileName, source);
  if (skill.name.toLowerCase() === "skill") {
    const parent = normPath(path).split("/").filter(Boolean).at(-2);
    if (parent) skill.name = parent.slice(0, 80);
  }
  if (id && /^[A-Za-z0-9-]{1,80}$/.test(id)) skill.id = id;
  return skill;
}

/** The pack list in a catalog's distribution-packs.yaml. Other YAML is left unread. */
export function parsePackIndex(source: string): PackIndexEntry[] {
  const packs: PackIndexEntry[] = [];
  let current: PackIndexEntry | null = null;
  let list: "skills" | "agents" | null = null;
  let folding = false;
  for (const raw of source.split(/\r?\n/)) {
    const line = raw.replace(/\s+$/, "");
    if (line.trim() === "" || line.trim().startsWith("#")) continue;
    const pack = /^ {2}([^ #][^:]*):\s*$/.exec(line);
    if (pack && !line.startsWith("    ")) {
      current = { id: pack[1].trim(), description: "", skills: [], agents: [] };
      packs.push(current);
      list = null;
      folding = false;
      continue;
    }
    if (!current) continue;
    const description = /^ {4}description:\s*(.*)$/.exec(line);
    if (description) {
      current.description = description[1].trim();
      list = null;
      folding = true;
      continue;
    }
    if (/^ {4}skills:\s*$/.test(line)) { list = "skills"; folding = false; continue; }
    if (/^ {4}agents:\s*$/.test(line)) { list = "agents"; folding = false; continue; }
    const item = /^ {4,}- (\S+)\s*$/.exec(line);
    if (item && list) { current[list].push(item[1]); folding = false; continue; }
    if (folding && /^ {6}\S/.test(line)) {
      current.description = `${current.description} ${line.trim()}`.trim();
      continue;
    }
    if (/^ {4}[A-Za-z]/.test(line)) { list = null; folding = false; }
  }
  return packs.filter((pack) => pack.id !== "");
}

function findText(files: ImportSource[], suffix: string): ImportSource | undefined {
  const wanted = suffix.toLowerCase();
  return files.find((file) => normPath(file.path).toLowerCase().endsWith(wanted));
}

const skillDoc = (path: string) => /(^|\/)SKILL\.md$/i.test(path);
const ignoredPath = (path: string) => /(^|\/)(build|node_modules|\.git)\//i.test(path);
const plainText = (path: string) => /\.(md|markdown|txt|yml|yaml)$/i.test(path);
const sameSkill = (skills: SkillRecord[], id: string) => skills.some((item) => item.id.replace(/^ds-/, "") === id.replace(/^ds-/, ""));
const sameAgent = (templates: AgentTemplate[], name: string) => templates.some((item) => item.name.toLowerCase() === name.toLowerCase());
/** A role file, or a markdown file sitting directly in a folder named agents. Nested notes are not agents. */
const isAgentMarkdown = (path: string) => {
  const base = path.split("/").pop() ?? path;
  if (!/\.(md|markdown)$/i.test(base) || /^readme\./i.test(base)) return false;
  if (/^role-/i.test(base)) return true;
  return (path.split("/").at(-2) ?? "").toLowerCase() === "agents";
};

/** One skill directory is one skill: SKILL.md plus the other text in that folder, including nested mode files. */
function skillFromFolder(root: ImportSource, dir: string, files: ImportSource[], used: Set<string>, skipped: string[], id: string): SkillRecord {
  const rootPath = normPath(root.path);
  let skill: SkillRecord;
  try {
    skill = skillIdentity(root.path, root.text.replace(/\r\n/g, "\n"), id);
  } catch {
    const name = (id || dir.split("/").filter(Boolean).pop() || "skill").slice(0, 80);
    skill = { id: name, name, description: "", body: "" };
  }
  const parts: string[] = [];
  const owned = files.filter((file) => {
    const path = normPath(file.path);
    if (ignoredPath(path)) return false;
    return dir === "" ? true : path === dir || path.startsWith(`${dir}/`);
  }).sort((left, right) => normPath(left.path).localeCompare(normPath(right.path)));
  for (const file of owned) {
    used.add(file.path);
    const path = normPath(file.path);
    if (path === rootPath || !plainText(path)) continue;
    if (file.text.includes("\u0000")) { skipped.push(`${path} is not text.`); continue; }
    const relative = dir === "" ? path : path.slice(dir.length + 1);
    parts.push(`# ${relative}\n${file.text.replace(/\r\n/g, "\n").trim()}`);
  }
  const extra = parts.join("\n\n");
  if (extra) {
    const room = MAX_SKILL_BODY - skill.body.length - 2;
    if (room > 0) skill.body = `${skill.body}\n\n${extra.slice(0, room)}`.slice(0, MAX_SKILL_BODY);
  }
  if (skill.body.trim() === "") throw new Error(`${rootPath} needs the skill text.`);
  return skill;
}

function classifyOne(kind: ImportKind, file: ImportSource): { templates: AgentTemplate[]; skills: SkillRecord[] } {
  const path = normPath(file.path);
  const base = path.split("/").pop() ?? path;
  const markdown = /\.(md|markdown)$/i.test(base);
  const json = /\.json$/i.test(base);
  if (kind === "json" && !json) throw new Error(`${base} is not JSON.`);
  if (kind === "markdown" && !markdown) throw new Error(`${base} is not Markdown.`);
  if (json || (kind !== "other" && file.text.trim().startsWith("{")) || file.text.trim().startsWith("[")) {
    let data: unknown;
    try { data = JSON.parse(file.text); } catch { throw new Error(`${base} is not JSON.`); }
    const record = data && typeof data === "object" && !Array.isArray(data) ? data as Record<string, unknown> : null;
    const first = Array.isArray(data) ? data[0] as Record<string, unknown> | undefined : (Array.isArray(record?.agents) ? record.agents[0] as Record<string, unknown> : record);
    const agentShaped = !!first && typeof first === "object" && ("provider" in first || "backend" in first || Array.isArray(record?.agents));
    return agentShaped ? { templates: parseAgentImport(file.text), skills: [] } : { templates: [], skills: [skillIdentity(path, file.text)] };
  }
  const agentShaped = /\/agents\//i.test(path) || /^role-/i.test(base) || /^(provider|backend):/m.test(file.text);
  return agentShaped ? { templates: parseAgentFile(base, file.text), skills: [] } : { templates: [], skills: [skillIdentity(path, file.text)] };
}

/** Reads the files the user picked. A catalog folder becomes packages. Anything else becomes agents or skills, and a file that does not fit is named in `skipped`. */
export function classifyImport(kind: ImportKind, files: ImportSource[]): ClassifiedImport {
  const skipped: string[] = [];
  const templates: AgentTemplate[] = [];
  const skills: SkillRecord[] = [];
  const packages: ImportPackage[] = [];
  const used = new Set<string>();
  const packFile = kind === "folder" ? files.find((file) => normPath(file.path).toLowerCase().endsWith("/distribution-packs.yaml") || normPath(file.path).toLowerCase().endsWith("distribution-packs.yaml")) : undefined;
  if (packFile) {
    used.add(packFile.path);
    let index: PackIndexEntry[] = [];
    try { index = parsePackIndex(packFile.text); } catch (reason) { skipped.push(`${normPath(packFile.path)}: ${reason instanceof Error ? reason.message : String(reason)}`); }
    for (const pack of index) {
      const templateIds: string[] = [];
      for (const name of pack.agents) {
        const agentFile = findText(files, `/canonical/agents/${name}.md`) ?? findText(files, `/${name}.md`);
        if (!agentFile) { skipped.push(`${pack.id} is missing ${name}`); continue; }
        if (used.has(agentFile.path)) {
          const existing = templates.find((item) => item.name === name || item.name.startsWith(name));
          if (existing) templateIds.push(existing.id);
          continue;
        }
        try {
          const parsed = parseAgentFile(normPath(agentFile.path).split("/").pop() || agentFile.path, agentFile.text);
          for (const item of parsed) {
            if (sameAgent(templates, item.name)) {
              const existing = templates.find((template) => template.name.toLowerCase() === item.name.toLowerCase());
              if (existing) templateIds.push(existing.id);
              continue;
            }
            templates.push(item);
            templateIds.push(item.id);
          }
          used.add(agentFile.path);
        } catch (reason) {
          skipped.push(`${pack.id}: ${reason instanceof Error ? reason.message : String(reason)}`);
        }
      }
      const templateId = templateIds[0] ?? "";
      const skillIds: string[] = [];
      for (const skillId of pack.skills) {
        const bare = skillId.replace(/^ds-/, "");
        const skillFile = findText(files, `/dist/plugin/skills/${skillId}/SKILL.md`) ?? findText(files, `/canonical/skills/${bare}/SKILL.md`) ?? findText(files, `/skills/${skillId}/SKILL.md`);
        if (!skillFile) { skipped.push(`${pack.id} is missing ${skillId}`); continue; }
        const skillDir = normPath(skillFile.path).replace(/\/?SKILL\.md$/i, "");
        try {
          const skill = skillFromFolder(skillFile, skillDir, files, used, skipped, skillId);
          if (!sameSkill(skills, skill.id)) skills.push(skill);
          skillIds.push(skill.id);
        } catch (reason) {
          skipped.push(`${skillId}: ${reason instanceof Error ? reason.message : String(reason)}`);
        }
      }
      packages.push({ id: pack.id, description: pack.description.slice(0, 400), templateId, templateIds, skillIds });
    }
  }
  const skillRootDirs = [...new Set(files.map((file) => normPath(file.path)).filter((path) => skillDoc(path) && !ignoredPath(path)).map((path) => path.replace(/\/?SKILL\.md$/i, "")))];
  const roots = skillRootDirs.filter((dir) => !skillRootDirs.some((other) => other !== dir && (other === "" ? dir !== "" : dir.startsWith(`${other}/`))));
  for (const dir of roots) {
    const root = files.find((file) => {
      const path = normPath(file.path);
      return path.replace(/\/?SKILL\.md$/i, "") === dir && skillDoc(path);
    });
    if (!root || used.has(root.path)) continue;
    const folderName = dir.split("/").filter(Boolean).pop() ?? "";
    try {
      const skill = skillFromFolder(root, dir, files, used, skipped, folderName.replace(/^ds-/, ""));
      if (!sameSkill(skills, skill.id)) skills.push(skill);
    } catch (reason) {
      skipped.push(`${normPath(root.path)}: ${reason instanceof Error ? reason.message : String(reason)}`);
    }
  }
  const roleFiles = files.filter((file) => isAgentMarkdown(normPath(file.path)) && !ignoredPath(normPath(file.path)))
    .sort((left, right) => {
      const rank = (filePath: string) => /\/canonical\/agents\//i.test(filePath) ? 0 : 1;
      return rank(normPath(left.path)) - rank(normPath(right.path)) || normPath(left.path).localeCompare(normPath(right.path));
    });
  for (const file of roleFiles) {
    const path = normPath(file.path);
    const base = path.split("/").pop() ?? path;
    if (used.has(file.path)) continue;
    try {
      for (const item of parseAgentFile(base, file.text)) {
        if (!sameAgent(templates, item.name)) templates.push(item);
      }
      used.add(file.path);
    } catch (reason) {
      skipped.push(`${path}: ${reason instanceof Error ? reason.message : String(reason)}`);
    }
  }
  const structured = kind === "folder" && (packages.length > 0 || templates.length > 0 || skills.length > 0);
  for (const file of files) {
    if (used.has(file.path)) continue;
    const path = normPath(file.path);
    if (kind === "folder" && (ignoredPath(path) || structured || !/\.(md|markdown|json|txt)$/i.test(path))) continue;
    if (file.text.includes("\u0000")) { skipped.push(`${path} is not text.`); continue; }
    try {
      const found = classifyOne(kind === "folder" ? "other" : kind, file);
      templates.push(...found.templates);
      skills.push(...found.skills);
    } catch (reason) {
      skipped.push(`${path}: ${reason instanceof Error ? reason.message : String(reason)}`);
    }
  }
  return {
    packages: packages.slice(0, MAX_ITEMS),
    templates: templates.slice(0, MAX_ITEMS),
    skills: skills.slice(0, MAX_ITEMS),
    skipped
  };
}

export function normalizeLibrary(value: unknown): FolderLibrary {
  const empty = emptyLibrary();
  if (!value || typeof value !== "object") return empty;
  const record = value as Partial<FolderLibrary>;
  const skills = Array.isArray(record.skills) ? record.skills.filter((skill): skill is SkillRecord => !!skill && typeof skill.id === "string" && typeof skill.name === "string" && typeof skill.body === "string").slice(0, MAX_ITEMS) : [];
  const templates = Array.isArray(record.templates) ? record.templates.filter((item): item is AgentTemplate => !!item && typeof item.id === "string" && typeof item.name === "string" && typeof item.backend === "string").slice(0, MAX_ITEMS) : [];
  const packages = Array.isArray(record.packages) ? record.packages.filter((item): item is ImportPackage => !!item && typeof item.id === "string" && typeof item.templateId === "string" && Array.isArray(item.skillIds)).slice(0, MAX_ITEMS).map((item) => {
    const skillIds = item.skillIds.filter((id): id is string => typeof id === "string");
    const templateIds = Array.isArray(item.templateIds) ? item.templateIds.filter((id): id is string => typeof id === "string") : (item.templateId ? [item.templateId] : []);
    return { id: item.id, description: typeof item.description === "string" ? item.description : "", templateId: item.templateId, templateIds, skillIds };
  }) : [];
  const equipped: Record<string, string[]> = {};
  if (record.equipped && typeof record.equipped === "object") {
    for (const [agentId, ids] of Object.entries(record.equipped)) {
      if (Array.isArray(ids)) equipped[agentId] = ids.filter((id): id is string => typeof id === "string" && skills.some((skill) => skill.id === id));
    }
  }
  return { skills: skills.map((skill) => ({ ...skill, description: typeof skill.description === "string" ? skill.description : "" })), templates, packages, equipped };
}
