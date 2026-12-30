import { Button } from "../../ui";
import type { FolderLibrary } from "./skills";

export function SkillPicks({ library, draftId, pendingSkills, showAll, onShowAll, setPendingSkills, writeLibrary }: {
  library: FolderLibrary;
  draftId: string | null;
  pendingSkills: string[];
  showAll: boolean;
  onShowAll: () => void;
  setPendingSkills: (update: (ids: string[]) => string[]) => void;
  writeLibrary: (next: FolderLibrary) => void;
}) {
  return (
    <fieldset className="ap-skill-picks">
                <legend>Attach skills</legend>
                {(showAll || library.skills.length <= 8 ? library.skills : library.skills.slice(0, 8).concat(library.skills.slice(8).filter((skill) => (draftId === null ? pendingSkills : (library.equipped[draftId] ?? [])).includes(skill.id)))).map((skill) => {
                  const picked = draftId === null ? pendingSkills.includes(skill.id) : (library.equipped[draftId] ?? []).includes(skill.id);
                  return (
                    <label className="ap-skill-pick" key={skill.id}>
                      <input
                        type="checkbox"
                        checked={picked}
                        aria-label={`Attach ${skill.name}`}
                        onChange={() => {
                          if (draftId === null) {
                            setPendingSkills((ids) => ids.includes(skill.id) ? ids.filter((id) => id !== skill.id) : [...ids, skill.id]);
                            return;
                          }
                          const current = library.equipped[draftId] ?? [];
                          const nextIds = current.includes(skill.id) ? current.filter((id) => id !== skill.id) : [...current, skill.id];
                          writeLibrary({ ...library, equipped: { ...library.equipped, [draftId]: nextIds } });
                        }}
                      />
                      <span>
                        <strong>{skill.name}</strong>
                        {skill.description ? <small>{skill.description}</small> : null}
                      </span>
                    </label>
                  );
                })}
                {library.skills.length > 8 && !showAll ? <Button className="ap-skill-rest" onClick={() => onShowAll()}>Show the rest</Button> : null}
              </fieldset>
  );
}
