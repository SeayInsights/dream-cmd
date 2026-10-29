// What the reader of a status or a diff needs to know about how it was made (filters that were not run,
// submodules not looked into), in the words Rust gave. Nothing is shown when there is nothing to say.
export function Notices({ notices }: { notices: string[] }) {
  if (notices.length === 0) return null;
  return (
    <ul className="git-notices" aria-label="Notices">
      {notices.map((notice, i) => (
        <li key={i}>{notice}</li>
      ))}
    </ul>
  );
}