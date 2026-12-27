/**
 * What a list shows while it is being read: the same words as before, and rows where the items will be, so the panel does not look empty
 * and then jump. The rows are decoration; a screen reader hears the label once.
 */
export function Skeleton({ label, rows = 3 }: { label: string; rows?: number }) {
  return (
    <div className="skeleton" role="status" aria-busy="true">
      <span className="skeleton-label">{label}</span>
      <div className="skeleton-rows" aria-hidden="true">
        {Array.from({ length: rows }, (_, index) => (
          <span className="skeleton-row" key={index} />
        ))}
      </div>
    </div>
  );
}
