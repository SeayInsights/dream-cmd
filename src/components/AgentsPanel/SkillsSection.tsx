import { useRef, useState, type FormEvent } from "react";
import type { Agent } from "./agents";
import { classifyImport, type AgentTemplate, type ClassifiedImport, type FolderLibrary, type ImportKind, type SkillRecord } from "./skills";

export function SkillsSection({
  folder,
  agents,
  library,
  busy,
  onLibrary,
  onBuild,
  onAdd
}: {
  folder: string;
  agents: Agent[];
  library: FolderLibrary;
  busy: boolean;
  onLibrary: (next: FolderLibrary) => void;
  onBuild: (template: AgentTemplate) => void;
  onAdd: (template: AgentTemplate) => void;
}) {
  const fileInput = useRef<HTMLInputElement>(null);
  const [kind, setKind] = useState<ImportKind>("folder");
  const [preview, setPreview] = useState<ClassifiedImport | null>(null);
  const [chosenPackages, setChosenPackages] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<SkillRecord | null>(null);
  const [agentId, setAgentId] = useState("");
  const selected = agents.some((agent) => agent.id === agentId) ? agentId : (agents[0]?.id ?? "");
  const equipped = new Set(library.equipped[selected] ?? []);

  const readFiles = async (files: FileList | null) => {
    if (!files || files.length === 0) return;
    setError(null);
    setPreview(null);
    try {
      const sources = [];
      for (const file of files) {
        const named = file as File & { webkitRelativePath?: string };
        sources.push({ path: named.webkitRelativePath || file.name, text: await file.text() });
      }
      const found = classifyImport(kind, sources);
      if (found.packages.length + found.templates.length + found.skills.length === 0) {
        setError(found.skipped[0] ?? "Nothing in that choice is an agent or a skill.");
        return;
      }
      setChosenPackages(found.packages.map((item) => item.id));
      setPreview(found);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    }
  };

  const applyPreview = () => {
    if (!preview) return;
    const picked = new Set(chosenPackages);
    const packages = preview.packages.filter((item) => picked.has(item.id));
    const templateIds = new Set(packages.map((item) => item.templateId).filter((id) => id !== ""));
    const skillIds = new Set(packages.flatMap((item) => item.skillIds));
    const looseTemplates = preview.packages.length > 0 ? [] : preview.templates;
    const looseSkills = preview.packages.length > 0 ? [] : preview.skills;
    onLibrary({
      ...library,
      templates: [...library.templates, ...preview.templates.filter((item) => templateIds.has(item.id)), ...looseTemplates].slice(0, 40),
      skills: [...library.skills, ...preview.skills.filter((item) => skillIds.has(item.id)), ...looseSkills].slice(0, 40),
      packages: [...library.packages, ...packages].slice(0, 40)
    });
    setPreview(null);
  };

  const toggle = (skillId: string) => {
    if (selected === "") return;
    const current = library.equipped[selected] ?? [];
    const next = current.includes(skillId) ? current.filter((id) => id !== skillId) : [...current, skillId];
    onLibrary({ ...library, equipped: { ...library.equipped, [selected]: next } });
  };

  const saveSkill = (event: FormEvent) => {
    event.preventDefault();
    if (!editing || editing.name.trim() === "" || editing.body.trim() === "") return;
    onLibrary({
      ...library,
      skills: library.skills.map((skill) => skill.id === editing.id ? { ...editing, name: editing.name.trim(), description: editing.description.trim(), body: editing.body } : skill)
    });
    setEditing(null);
  };

  const removeSkill = (skill: SkillRecord) => {
    const equippedNext: Record<string, string[]> = {};
    for (const [id, ids] of Object.entries(library.equipped)) equippedNext[id] = ids.filter((item) => item !== skill.id);
    onLibrary({ ...library, skills: library.skills.filter((item) => item.id !== skill.id), equipped: equippedNext });
    if (editing?.id === skill.id) setEditing(null);
  };

  return (
    <div className="ap-library" role="region" aria-label="Imported agents and skills">
      <div className="ap-head">
        <h3>Imported agents and skills</h3>
        <span className="ap-actions">
          <button type="button" onClick={() => fileInput.current?.click()} disabled={busy || folder === ""}>Choose {kind === "folder" ? "folder" : "files"}</button>
        </span>
      </div>
      <label className="ap-equip-agent">
        What are you bringing in?
        <select aria-label="What are you bringing in?" value={kind} disabled={busy || folder === ""} onChange={(event) => { setKind(event.target.value as ImportKind); setPreview(null); setError(null); }}>
          <option value="folder">A folder</option>
          <option value="json">JSON</option>
          <option value="markdown">Markdown</option>
          <option value="other">Other files</option>
        </select>
      </label>
      <p className="ap-note">Choose a folder, JSON, Markdown, or other files. A catalog folder becomes packages you can pick when you create an agent, and each package brings the skills named with it. A Markdown agent with no provider waits until you choose one. Equipping a skill adds it the next time that agent's session starts.</p>
      <input
        ref={fileInput}
        type="file"
        hidden
        aria-label="Import source"
        multiple={kind !== "folder"}
        accept={kind === "json" ? ".json,application/json" : kind === "markdown" ? ".md,.markdown,text/markdown" : undefined}
        {...(kind === "folder" ? { webkitdirectory: "", directory: "" } as Record<string, string> : {})}
        onChange={(event) => { void readFiles(event.target.files); event.target.value = ""; }}
      />
      {error ? <p className="ap-error" role="alert">{error}</p> : null}
      {preview ? (
        <div className="ap-library" role="region" aria-label="Import preview">
          {preview.packages.length > 0 ? (
            <ul className="ap-list" aria-label="Packages in this folder">
              {preview.packages.map((item) => (
                <li key={item.id} className="ap-agent">
                  <label className="ap-equip">
                    <input type="checkbox" checked={chosenPackages.includes(item.id)} onChange={() => setChosenPackages((ids) => ids.includes(item.id) ? ids.filter((id) => id !== item.id) : [...ids, item.id])} />
                    {item.id}
                  </label>
                  {item.description ? <p className="ap-role">{item.description}</p> : null}
                </li>
              ))}
            </ul>
          ) : <p className="ap-note">{preview.templates.length} agents and {preview.skills.length} skills.</p>}
          {preview.skipped.length > 0 ? <p className="ap-note">{preview.skipped.slice(0, 4).join(" ")}</p> : null}
          <span className="ap-actions">
            <button type="button" onClick={applyPreview} disabled={busy || (preview.packages.length > 0 && chosenPackages.length === 0)}>Bring these in</button>
            <button type="button" onClick={() => setPreview(null)} disabled={busy}>Cancel import</button>
          </span>
        </div>
      ) : null}

      {library.templates.length === 0 ? <p className="ap-note">No imported agents yet.</p> : (
        <ul className="ap-list" aria-label="Imported agents">
          {library.templates.map((template) => (
            <li key={template.id} className="ap-agent">
              <div className="ap-agent-head">
                <strong className="ap-name">{template.name}</strong>
                <span className="ap-provider">{template.backend === "" ? "No provider yet" : template.backend}{template.model ? ` · ${template.model}` : ""}{template.profile ? ` · ${template.profile}` : ""}</span>
              </div>
              {template.role ? <p className="ap-role">{template.role}</p> : null}
              <span className="ap-actions">
                <button type="button" onClick={() => onBuild(template)} disabled={busy}>Build from this</button>
                <button type="button" onClick={() => onAdd(template)} disabled={busy || folder === "" || template.backend === ""}>Add to this project</button>
                <button type="button" onClick={() => onLibrary({ ...library, templates: library.templates.filter((item) => item.id !== template.id) })} disabled={busy}>Remove import</button>
              </span>
            </li>
          ))}
        </ul>
      )}

      {library.skills.length === 0 ? <p className="ap-note">No imported skills yet.</p> : (
        <>
          {agents.length === 0 ? <p className="ap-note">Save an agent in this project, then equip a skill on it.</p> : (
            <label className="ap-equip-agent">
              Equip to agent
              <select aria-label="Equip to agent" value={selected} onChange={(event) => setAgentId(event.target.value)} disabled={busy}>
                {agents.map((agent) => <option key={agent.id} value={agent.id}>{agent.name}</option>)}
              </select>
            </label>
          )}
          <ul className="ap-list" aria-label="Imported skills">
            {library.skills.map((skill) => (
              <li key={skill.id} className="ap-agent">
                <div className="ap-agent-head">
                  <strong className="ap-name">{skill.name}</strong>
                  {selected !== "" ? (
                    <label className="ap-equip">
                      <input type="checkbox" checked={equipped.has(skill.id)} disabled={busy} onChange={() => toggle(skill.id)} aria-label={`Equip ${skill.name}`} />
                      Equipped
                    </label>
                  ) : null}
                </div>
                {skill.description ? <p className="ap-role">{skill.description}</p> : null}
                <pre className="ap-text">{skill.body}</pre>
                <span className="ap-actions">
                  <button type="button" onClick={() => setEditing(skill)} disabled={busy}>Edit {skill.name}</button>
                  <button type="button" onClick={() => removeSkill(skill)} disabled={busy}>Remove {skill.name}</button>
                </span>
              </li>
            ))}
          </ul>
        </>
      )}

      {editing ? (
        <form className="ap-form" onSubmit={saveSkill} aria-label={`Edit ${editing.name}`}>
          <label htmlFor="skill-name">Skill name</label>
          <input id="skill-name" value={editing.name} onChange={(event) => setEditing({ ...editing, name: event.target.value })} />
          <label htmlFor="skill-description">Description</label>
          <input id="skill-description" value={editing.description} onChange={(event) => setEditing({ ...editing, description: event.target.value })} />
          <label htmlFor="skill-body">Skill text</label>
          <textarea id="skill-body" rows={8} value={editing.body} onChange={(event) => setEditing({ ...editing, body: event.target.value })} />
          <div className="ap-form-foot">
            <button type="button" onClick={() => setEditing(null)}>Cancel</button>
            <button type="submit" disabled={editing.name.trim() === "" || editing.body.trim() === ""}>Save skill</button>
          </div>
        </form>
      ) : null}
    </div>
  );
}
