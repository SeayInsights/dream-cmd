/** The last two folders of a path, so the name that tells projects apart stays visible in a narrow bar. The full path is the tooltip. */
export function shortPath(path: string): string {
  const parts = path.split(/[\\/]+/).filter(Boolean);
  return parts.length > 2 ? `…\\${parts.slice(-2).join("\\")}` : path;
}

/** A thin bar along the bottom of the window. It holds the open folder's path, which used to sit in the tab strip. */
export function StatusBar({ folder }: { folder: string }) {
  return <footer className="status-bar" aria-label="Status">
    <span className="status-path" title={folder || undefined}>{folder ? shortPath(folder) : "No folder open"}</span>
  </footer>;
}
