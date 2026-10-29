import "./Sidebar.css";

/**
 * Main, the threads under it, and the members beside them. Main is all there is to open today: a thread comes
 * from an ask in Main, and a member from the session supervisor, and neither exists yet. So each says what it
 * waits for and lists nothing, rather than showing names or a presence the authority did not give.
 */
export function Sidebar() {
  return (
    <div className="sidebar">
      <button type="button" className="sb-main" aria-current="page">
        Main
      </button>
      <section className="sb-section" aria-label="Threads">
        <h2>Threads</h2>
        <p>No threads yet. A thread opens for each ask in Main, and needs the conversation store, which is not built yet.</p>
      </section>
      <section className="sb-section" aria-label="Members">
        <h2>Members</h2>
        <p>No agents listed. Each agent's state comes from the session supervisor, which is not built yet.</p>
      </section>
    </div>
  );
}
