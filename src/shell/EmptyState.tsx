import { Button } from "../ui";
/**
 * What a panel says when it has nothing to show: what happened, why when it is known, and the one thing to do next. A state that
 * only says "none" or "could not be loaded" leaves the owner at a dead end.
 */
export function EmptyState({
  message,
  cause,
  action,
  kind = "empty"
}: {
  message: string;
  /** The reason, in the words the source gave (a failed load names its route's error). */
  cause?: string;
  action?: { label: string; onClick: () => void };
  /** `error` is announced at once; `empty` is a quiet status. */
  kind?: "empty" | "error";
}) {
  return (
    <div className={`empty-state empty-state-${kind}`} role={kind === "error" ? "alert" : "status"}>
      <p>{message}</p>
      {cause ? <p className="empty-state-cause">{cause}</p> : null}
      {action ? (
        <Button onClick={action.onClick}>
          {action.label}
        </Button>
      ) : null}
    </div>
  );
}
