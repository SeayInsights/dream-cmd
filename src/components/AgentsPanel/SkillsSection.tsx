import { useRef, useState, type FormEvent } from "react";
import { Wizard } from "../Wizard/Wizard";
import { draftSkill, SKILL_EXAMPLES } from "./skillDrafts";
import { suggestSkills } from "./suggestions";
import { blankSkill, blankTemplate, classifyImport, exportLibrary, filesFromDirectory, instructionBytes, MAX_ROLE_BYTES, type AgentTemplate, type ClassifiedImport, type FolderLibrary, type ImportDirectory, type ImportKind, type ImportSource, type SkillRecord } from "./skills";

export function SkillsSection({
  folder,
  library,
  busy,
  onLibrary
}: {
  folder: string;
  library: FolderLibrary;
  busy: boolean;
  onLibrary: (next: FolderLibrary) => void;
}) {
  const fileInput = useRef<HTMLInputElement>(null);
  const [kind, setKind] = useState<ImportKind>("folder");
  const [preview, setPreview] = useState<ClassifiedImport | null>(null);
  const [chosenPackages, setChosenPackages] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  const [editing, setEditing] = useState<SkillRecord | null>(null);
  const [about, setAbout] = useState("");
  const [editingTemplate, setEditingTemplate] = useState<AgentTemplate | null>(null);
  const [openTemplate, setOpenTemplate] = useState<string | null>(null);
  const [openSkill, setOpenSkill] = useState<string | null>(null);
  const [view, setView] = useState<"agents" | "skills">("agents");
  const [showTemplates, setShowTemplates] = useState(false);
  const [showSkills, setShowSkills] = useState(false);
  const packages = library.packages ?? [];
  const templates = library.templates ?? [];
  const skills = library.skills ?? [];

  const showFound = (sources: ImportSource[]) => {
    const found = classifyImport(kind, sources);
    if (found.packages.length + found.templates.length + found.skills.length === 0) {
      const why = found.skipped[0] ?? "Nothing in that choice is an agent or a skill.";
      setError(sources.length === 1 && kind === "folder" ? `${why} The folder picker only received ${sources[0]?.path || "one file"}.` : why);
      return;
    }
    setChosenPackages(found.packages.map((item) => item.id));
    setPreview(found);
  };

  const readFiles = async (files: FileList | null) => {
    if (!files || files.length === 0) return;
    setError(null);
    setPreview(null);
    try {
      const sources: ImportSource[] = [];
      for (const file of files) {
        const named = file as File & { webkitRelativePath?: string };
        sources.push({ path: named.webkitRelativePath || file.name, text: await file.text() });
      }
      showFound(sources);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    }
  };

  const chooseFolder = async () => {
    const picker = (window as Window & { showDirectoryPicker?: () => Promise<ImportDirectory> }).showDirectoryPicker;
    if (!picker) {
      fileInput.current?.click();
      return;
    }
    setReading(true);
    setError(null);
    setPreview(null);
    try {
      const directory = await picker.call(window);
      const sources = await filesFromDirectory(directory);
      if (sources.length === 0) {
        setError("That folder has no text files to bring in.");
        return;
      }
      showFound(sources);
    } catch (reason) {
      if (!(reason instanceof DOMException && reason.name === "AbortError")) setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setReading(false);
    }
  };

  const applyPreview = () => {
    if (!preview) return;
    const picked = new Set(chosenPackages);
    const incoming = preview.packages.filter((item) => picked.has(item.id));
    const idsOf = (item: { templateId: string; templateIds: string[] }) => item.templateIds.length > 0 ? item.templateIds : (item.templateId ? [item.templateId] : []);
    const templateIds = new Set(incoming.flatMap(idsOf));
    const skillIds = new Set(incoming.flatMap((item) => item.skillIds));
    const packagedTemplates = new Set(preview.packages.flatMap(idsOf));
    const packagedSkills = new Set(preview.packages.flatMap((item) => item.skillIds));
    const looseTemplates = preview.templates.filter((item) => !packagedTemplates.has(item.id));
    const looseSkills = preview.skills.filter((item) => !packagedSkills.has(item.id));
    const keptTemplates = preview.templates.filter((item) => templateIds.has(item.id));
    const keptSkills = preview.skills.filter((item) => skillIds.has(item.id));
    onLibrary({
      ...library,
      templates: [...templates, ...keptTemplates, ...looseTemplates].slice(0, 80),
      skills: [...skills, ...keptSkills, ...looseSkills].slice(0, 80),
      packages: [...packages, ...incoming].slice(0, 80)
    });
    setPreview(null);
  };

  const saveSkill = (event: FormEvent) => {
    event.preventDefault();
    if (!editing || editing.name.trim() === "" || editing.body.trim() === "") return;
    const saved = { ...editing, name: editing.name.trim(), description: editing.description.trim(), body: editing.body };
    onLibrary({
      ...library,
      skills: skills.some((skill) => skill.id === editing.id) ? skills.map((skill) => skill.id === editing.id ? saved : skill) : [...skills, saved].slice(0, 80)
    });
    setEditing(null);
    setAbout("");
  };

  const saveTemplate = (event: FormEvent) => {
    event.preventDefault();
    if (!editingTemplate || editingTemplate.name.trim() === "") return;
    if (instructionBytes(editingTemplate.role) > MAX_ROLE_BYTES) {
      setError(`Instructions are limited to ${MAX_ROLE_BYTES} bytes.`);
      return;
    }
    const model = editingTemplate.model?.trim() ?? "";
    const next: AgentTemplate = {
      ...editingTemplate,
      name: editingTemplate.name.trim().slice(0, 80),
      backend: editingTemplate.backend.trim().slice(0, 40),
      model: model === "" ? null : model.slice(0, 120),
      role: editingTemplate.role
    };
    onLibrary({ ...library, templates: templates.some((item) => item.id === next.id) ? templates.map((item) => item.id === next.id ? next : item) : [...templates, next].slice(0, 80) });
    setEditingTemplate(null);
    setError(null);
  };

  const exportFile = () => {
    const url = URL.createObjectURL(new Blob([exportLibrary(library)], { type: "application/json" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = "dream-command-agents-and-skills.json";
    document.body.appendChild(link);
    link.click();
    link.remove();
    URL.revokeObjectURL(url);
  };

  const removeSkill = (skill: SkillRecord) => {
    const equippedNext: Record<string, string[]> = {};
    for (const [id, ids] of Object.entries(library.equipped)) equippedNext[id] = ids.filter((item) => item !== skill.id);
    onLibrary({ ...library, skills: skills.filter((item) => item.id !== skill.id), packages, equipped: equippedNext });
    if (editing?.id === skill.id) setEditing(null);
    if (openSkill === skill.id) setOpenSkill(null);
  };

  return (
    <div className="ap-library" role="region" aria-label="Imported agents and skills">
      <div className="ap-head">
        <h3>Bring in</h3>
        <span className="ap-actions">
          <button type="button" onClick={() => { if (kind === "folder") void chooseFolder(); else fileInput.current?.click(); }} disabled={busy || reading || folder === ""}>{reading ? "Reading…" : `Choose ${kind === "folder" ? "folder" : "files"}`}</button>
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
      <p className="ap-note">Choose a folder, JSON, Markdown, or other files. A folder of agents brings in every agent file. A skill folder is one skill: its SKILL.md and the other text in that folder. A catalog folder also groups those into packages. Nothing else has to be configured first. A template with no provider uses the first provider this app can start, and you can change it on the agent form.</p>
      <input
        ref={fileInput}
        type="file"
        hidden
        aria-label="Import source"
        multiple
        accept={kind === "json" ? ".json,application/json" : kind === "markdown" ? ".md,.markdown,text/markdown" : undefined}
        {...(kind === "folder" ? { webkitdirectory: "", directory: "" } as Record<string, string> : {})}
        onChange={(event) => { void readFiles(event.target.files); event.target.value = ""; }}
      />
      {error ? <p className="ap-error" role="alert">{error}</p> : null}
      {preview ? (
        <div className="ap-library" role="region" aria-label="Import preview">
          <p className="ap-note">{preview.templates.length} {preview.templates.length === 1 ? "agent" : "agents"} and {preview.skills.length} {preview.skills.length === 1 ? "skill" : "skills"}{preview.packages.length > 0 ? ` in ${preview.packages.length} ${preview.packages.length === 1 ? "package" : "packages"}` : ""}.</p>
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
          ) : null}
          {preview.skipped.length > 0 ? <p className="ap-note">{preview.skipped.slice(0, 4).join(" ")}</p> : null}
          <span className="ap-actions">
            <button type="button" onClick={applyPreview} disabled={busy || (preview.packages.length > 0 && chosenPackages.length === 0)}>Bring these in</button>
            <button type="button" onClick={() => setPreview(null)} disabled={busy}>Cancel import</button>
          </span>
        </div>
      ) : null}

      <div className="ap-actions" role="tablist" aria-label="Template kind">
        <button type="button" role="tab" aria-selected={view === "agents"} onClick={() => setView("agents")}>Agent templates</button>
        <button type="button" role="tab" aria-selected={view === "skills"} onClick={() => setView("skills")}>Skill templates</button>
      </div>

      {view === "agents" ? (
      <section className="ap-library" aria-label="Agent templates">
        <h3>Agent templates</h3>
        <span className="ap-actions">
          <button type="button" onClick={() => { const fresh = blankTemplate(); setEditingTemplate(fresh); setOpenTemplate(fresh.id); }} disabled={busy}>New agent template</button>
          <button type="button" onClick={exportFile} disabled={busy || (templates.length === 0 && skills.length === 0)}>Export agents and skills</button>
        </span>
        {editingTemplate && !templates.some((item) => item.id === editingTemplate.id) ? (
          <form className="ap-form" onSubmit={saveTemplate} aria-label="New agent template">
            <label htmlFor="new-template-name">Name</label>
            <input id="new-template-name" value={editingTemplate.name} onChange={(event) => setEditingTemplate({ ...editingTemplate, name: event.target.value })} />
            <label htmlFor="new-template-role">Instructions</label>
            <textarea id="new-template-role" rows={8} value={editingTemplate.role} onChange={(event) => setEditingTemplate({ ...editingTemplate, role: event.target.value })} />
            <div className="ap-form-foot">
              <button type="button" onClick={() => setEditingTemplate(null)}>Cancel</button>
              <button type="submit" disabled={editingTemplate.name.trim() === ""}>Save template</button>
            </div>
          </form>
        ) : null}
        {packages.length > 0 ? (
          <ul className="ap-list" aria-label="Imported packages">
            {packages.map((item) => (
              <li key={item.id} className="ap-agent">
                <div className="ap-agent-head">
                  <strong className="ap-name">{item.id}</strong>
                </div>
                {item.description ? <p className="ap-role">{item.description}</p> : null}
                <p className="ap-note">{item.skillIds.length} skills in this package</p>
                <span className="ap-actions">
                  <button type="button" onClick={() => onLibrary({ ...library, packages: packages.filter((pack) => pack.id !== item.id) })} disabled={busy}>Remove {item.id}</button>
                </span>
              </li>
            ))}
          </ul>
        ) : null}
        {templates.length === 0 ? <p className="ap-note">No agent templates yet.</p> : (
          <ul className="ap-list" aria-label="Imported agent templates">
            {(showTemplates || templates.length <= 8 ? templates : templates.slice(0, 8).concat(templates.slice(8).filter((item) => item.id === openTemplate || item.id === editingTemplate?.id))).map((template) => {
              const open = openTemplate === template.id;
              return (
                <li key={template.id} className="ap-agent">
                  <div className="ap-agent-head">
                    <strong className="ap-name">{template.name}</strong>
                    <span className="ap-provider">{template.backend === "" ? "No provider yet" : template.backend}{template.model ? ` · ${template.model}` : ""}{template.profile ? ` · ${template.profile}` : ""}</span>
                  </div>
                  <span className="ap-actions">
                    <button type="button" onClick={() => setOpenTemplate(open ? null : template.id)} disabled={busy}>{open ? `Hide ${template.name}` : `Read ${template.name}`}</button>
                    <button type="button" onClick={() => { setEditingTemplate(template); setOpenTemplate(template.id); }} disabled={busy}>Edit {template.name}</button>
                    <button type="button" onClick={() => onLibrary({ ...library, templates: templates.filter((item) => item.id !== template.id), packages: packages.filter((item) => item.templateId !== template.id) })} disabled={busy}>Remove {template.name}</button>
                  </span>
                  {open && editingTemplate?.id !== template.id ? <pre className="ap-text">{template.role || "This template has no instructions."}</pre> : null}
                  {editingTemplate?.id === template.id ? (
                    <form className="ap-form" onSubmit={saveTemplate} aria-label={`Edit ${template.name}`}>
                      <label htmlFor={`template-name-${template.id}`}>Name</label>
                      <input id={`template-name-${template.id}`} value={editingTemplate.name} onChange={(event) => setEditingTemplate({ ...editingTemplate, name: event.target.value })} />
                      <label htmlFor={`template-role-${template.id}`}>Instructions</label>
                      <textarea id={`template-role-${template.id}`} rows={8} value={editingTemplate.role} onChange={(event) => setEditingTemplate({ ...editingTemplate, role: event.target.value })} />
                      <div className="ap-form-foot">
                        <button type="button" onClick={() => setEditingTemplate(null)}>Cancel</button>
                        <button type="submit" disabled={editingTemplate.name.trim() === ""}>Save template</button>
                      </div>
                    </form>
                  ) : null}
                </li>
              );
            })}
          </ul>
        )}
        {templates.length > 8 && !showTemplates ? <button type="button" className="ap-skill-rest" onClick={() => setShowTemplates(true)}>Show the rest</button> : null}
      </section>
      ) : (
      <section className="ap-library" aria-label="Skill templates">
        <h3>Skill templates</h3>
        <span className="ap-actions">
          <button type="button" onClick={() => { const fresh = blankSkill(); setEditing(fresh); }} disabled={busy}>New skill</button>
          <button type="button" onClick={exportFile} disabled={busy || (templates.length === 0 && skills.length === 0)}>Export agents and skills</button>
        </span>
        {editing && !skills.some((item) => item.id === editing.id) ? (
          <Wizard
            label="New skill"
            submitLabel="Save skill"
            canSubmit={editing.name.trim() !== "" && editing.body.trim() !== ""}
            onSubmit={saveSkill}
            onCancel={() => { setEditing(null); setAbout(""); }}
            preview={
              <div className="ap-preview">
                <strong>{editing.name.trim() || "Unnamed skill"}</strong>
                <span>{editing.description.trim() || "No \"use this when\" line yet"}</span>
                {editing.body.trim() ? <p>{editing.body.trim().slice(0, 160)}{editing.body.trim().length > 160 ? "…" : ""}</p> : null}
              </div>
            }
            steps={[
              {
                id: "start", title: "Start", hint: "Start from an example, describe what you want and get an outline, or skip this and write it yourself.",
                content: (
                  <>
                    {suggestSkills(skills.map((skill) => skill.name)).length > 0 ? (
                      <div className="ap-suggest" role="group" aria-label="Suggested for you">
                        <strong>Suggested for you</strong>
                        <ul>
                          {suggestSkills(skills.map((skill) => skill.name)).map(({ example, reason }) => (
                            <li key={example.id}>
                              <button type="button" aria-label={`Suggested: ${example.name}`} onClick={() => setEditing({ ...editing, name: example.name, description: example.description, body: example.body })}>{example.name}</button>
                              <small>{reason}</small>
                            </li>
                          ))}
                        </ul>
                      </div>
                    ) : null}
                    <div className="ap-presets" role="group" aria-label="Start from an example">
                      <span>Examples:</span>
                      {SKILL_EXAMPLES.map((example) => (
                        <button key={example.id} type="button" onClick={() => setEditing({ ...editing, name: example.name, description: example.description, body: example.body })}>{example.name}</button>
                      ))}
                    </div>
                    <label htmlFor="new-skill-about">What should this skill do?</label>
                    <textarea id="new-skill-about" rows={3} value={about} placeholder="For example: check that every new endpoint has a test" onChange={(event) => setAbout(event.target.value)} />
                    <div className="ap-actions">
                      <button type="button" disabled={about.trim() === ""} onClick={() => setEditing({ ...editing, ...draftSkill(about) })}>Draft an outline</button>
                    </div>
                  </>
                ),
                summary: []
              },
              {
                id: "name", title: "Name", hint: "A short name, and one line saying when an agent should reach for it.",
                ready: editing.name.trim() !== "",
                content: (
                  <>
                    <label htmlFor="new-skill-name">Skill name</label>
                    <input id="new-skill-name" value={editing.name} onChange={(event) => setEditing({ ...editing, name: event.target.value })} />
                    <label htmlFor="new-skill-description">Use this when</label>
                    <input id="new-skill-description" value={editing.description} maxLength={400} onChange={(event) => setEditing({ ...editing, description: event.target.value })} />
                  </>
                ),
                summary: [{ label: "Name", value: editing.name.trim() || "None yet" }, { label: "Use this when", value: editing.description.trim() || "Not said" }]
              },
              {
                id: "text", title: "Instructions", hint: "What the agent should do, in the order it should do it.",
                ready: editing.body.trim() !== "",
                content: (
                  <>
                    <label htmlFor="new-skill-body">Skill text</label>
                    <textarea id="new-skill-body" rows={8} value={editing.body} onChange={(event) => setEditing({ ...editing, body: event.target.value })} />
                  </>
                ),
                summary: [{ label: "Instructions", value: editing.body.trim().slice(0, 120) || "None yet" }]
              }
            ]}
          />
        ) : null}
        {skills.length === 0 ? <p className="ap-note">No skills yet.</p> : (
          <ul className="ap-list" aria-label="Imported skills">
            {(showSkills || skills.length <= 8 ? skills : skills.slice(0, 8).concat(skills.slice(8).filter((item) => item.id === openSkill || item.id === editing?.id))).map((skill) => {
              const open = openSkill === skill.id;
              return (
                <li key={skill.id} className="ap-agent">
                  <div className="ap-agent-head">
                    <strong className="ap-name">{skill.name}</strong>
                  </div>
                  {skill.description ? <p className="ap-role">{skill.description}</p> : null}
                  <span className="ap-actions">
                    <button type="button" onClick={() => setOpenSkill(open ? null : skill.id)} disabled={busy}>{open ? `Hide ${skill.name}` : `Read ${skill.name}`}</button>
                    <button type="button" onClick={() => { setEditing(skill); setOpenSkill(skill.id); }} disabled={busy}>Edit {skill.name}</button>
                    <button type="button" onClick={() => removeSkill(skill)} disabled={busy}>Remove {skill.name}</button>
                  </span>
                  {open && editing?.id !== skill.id ? <pre className="ap-text">{skill.body}</pre> : null}
                  {editing?.id === skill.id ? (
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
                </li>
              );
            })}
          </ul>
        )}
        {skills.length > 8 && !showSkills ? <button type="button" className="ap-skill-rest" onClick={() => setShowSkills(true)}>Show the rest</button> : null}
      </section>
      )}
    </div>
  );
}
