import { MODEL_DETAILS, modelsOf } from "./choices";

/** One-click model choices: the specific models by name, then "Follow the latest" for the aliases that move with each release. */
export function ModelChips({ backend, model, onPick }: { backend: string; model: string; onPick: (model: string) => void }) {
  const specific = MODEL_DETAILS[backend] ?? [];
  const aliases = specific.length > 0 ? modelsOf(backend) : [];
  if (specific.length === 0) return null;
  return (
    <div className="ap-models" role="group" aria-label="Models">
      <span>Pin a model</span>
      <div>
        {specific.map((item) => (
          <button key={item.id} type="button" aria-pressed={model === item.id} title={item.id} onClick={() => onPick(item.id)}>{item.label}</button>
        ))}
      </div>
      {aliases.length > 0 ? (
        <>
          <span>Or follow the latest of a kind</span>
          <div>
            {aliases.map((name) => (
              <button key={name} type="button" aria-pressed={model === name} onClick={() => onPick(name)}>{name}</button>
            ))}
          </div>
        </>
      ) : null}
    </div>
  );
}
