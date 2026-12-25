import { useEffect, useRef, useState } from "react";
import { SkillsSection } from "../AgentsPanel/SkillsSection";
import { browserSkillStore, type SkillStore } from "../AgentsPanel/skillStore";
import { emptyLibrary, normalizeLibrary, type FolderLibrary } from "../AgentsPanel/skills";
import "../AgentsPanel/AgentsPanel.css";

/** Saved agent templates and skill templates, and the place files are brought in. */
export function TemplatesPanel({ folder, shown = true, skills = browserSkillStore }: { folder: string; shown?: boolean; skills?: SkillStore }) {
  const [library, setLibrary] = useState<FolderLibrary>(emptyLibrary);
  const [error, setError] = useState<string | null>(null);
  const folderRef = useRef(folder);
  folderRef.current = folder;

  useEffect(() => {
    if (!shown) return;
    let cancel = false;
    if (folder === "") {
      setLibrary(emptyLibrary());
      return;
    }
    void skills.read(folder).then((next) => {
      if (!cancel && folderRef.current === folder) setLibrary(normalizeLibrary(next));
    }).catch((reason) => {
      if (!cancel && folderRef.current === folder) setError(reason instanceof Error ? reason.message : String(reason));
    });
    return () => {
      cancel = true;
    };
  }, [folder, shown, skills]);

  const writeLibrary = (next: FolderLibrary) => {
    const safe = normalizeLibrary(next);
    setLibrary(safe);
    if (folder === "") return;
    void skills.write(folder, safe).then((stored) => {
      if (folderRef.current === folder) setLibrary(normalizeLibrary(stored));
    }).catch((reason) => {
      setError(reason instanceof Error ? reason.message : String(reason));
    });
  };

  return (
    <section className="agents-panel" aria-label="Templates">
      <div className="ap-head">
        <h2>Templates</h2>
      </div>
      {error ? <p className="ap-error" role="alert">{error}</p> : null}
      {folder === "" ? <p className="ap-note">Open a folder in Files first. Templates belong to the folder that is open.</p> : (
        <SkillsSection folder={folder} library={library} busy={false} onLibrary={writeLibrary} />
      )}
    </section>
  );
}
