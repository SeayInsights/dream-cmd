import { useRef, useState, type FormEvent } from "react";
import type { Agent } from "./agents";
import { parseAgentFile, parseSkillFile, type AgentTemplate, type FolderLibrary, type SkillRecord } from "./skills";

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
  const skillInput = useRef<HTMLInputElement>(null);
  const agentInput = useRef<HTMLInputElement>(null);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<SkillRecord | null>(null);
  const [agentId, setAgentId] = useState("");
  const selected = agents.some((agent) => agent.id === agentId) ? agentId : (agents[0]?.id ?? "");
  const equipped = new Set(library.equipped[selected] ?? []);

  const readFiles = async (files: FileList | null, kind: "skills" | "agents") => {
    if (!files || files.length === 0) return;
    setError(null);
    try {
      if (kind === "agents") {
        const templates = [];
        for (const file of files) templates.push(...parseAgentFile(file.name, await file.text()));
        onLibrary({ ...library, templates: [...library.templates, ...templates].slice(0, 40) });
      } else {
        const skills = [];
        for (const file of files) skills.push(parseSkillFile(file.name, await file.text()));
        onLibrary({ ...library, skills: [...library.skills, ...skills].slice(0, 40) });
      }
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    }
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
          <button type="button" onClick={() => agentInput.current?.click()} disabled={busy || folder === ""}>Import agents</button>
          <button type="button" onClick={() => skillInput.current?.click()} disabled={busy || folder === ""}>Import skills</button>
        </span>
      </div>
      <p className="ap-note">Agents import from Markdown or from a JSON file with a name and a provider. A Markdown agent uses its name and its text. When it does not name a provider, choose one with Build from this before adding it. Skills import from a markdown file or JSON with a name and a body. They show up here. Equipping a skill adds it to that agent the next time its session starts. The instructions you saved stay as you wrote them.</p>
      <input ref={agentInput} type="file" accept=".md,.markdown,.json,text/markdown,application/json" multiple hidden aria-label="Agent file" onChange={(event) => { void readFiles(event.target.files, "agents"); event.target.value = ""; }} />
      <input ref={skillInput} type="file" accept=".md,.markdown,.json,text/markdown,application/json" multiple hidden aria-label="Skill file" onChange={(event) => { void readFiles(event.target.files, "skills"); event.target.value = ""; }} />
      {error ? <p className="ap-error" role="alert">{error}</p> : null}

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
