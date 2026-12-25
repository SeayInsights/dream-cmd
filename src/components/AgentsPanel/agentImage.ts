/** An agent's picture is kept on this computer, keyed by the agent id. It is not an agent field. */
export const AGENT_IMAGE_KEY = "dream-command.agent-image.v1:";
export const AGENT_IMAGE_EVENT = "dream-command-agent-image";

export function agentImageOf(id: string): string | null {
  try {
    return localStorage.getItem(AGENT_IMAGE_KEY + id);
  } catch {
    return null;
  }
}

export function agentInitials(name: string): string {
  const letters = name.split(/\s+/).filter(Boolean).slice(0, 2).map((part) => part[0]?.toUpperCase() ?? "").join("");
  return letters || name.slice(0, 2).toUpperCase();
}

/** Reads a picture the operator chose. Rejects anything that is not a small image. */
export function readAgentImageFile(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    if (!file.type.startsWith("image/") || file.size > 80_000) {
      reject(new Error("Use an image under 80 KB."));
      return;
    }
    const reader = new FileReader();
    reader.onerror = () => reject(new Error("This image could not be read."));
    reader.onload = () => {
      const value = typeof reader.result === "string" ? reader.result : "";
      if (!value.startsWith("data:image/") || value.length > 120_000) {
        reject(new Error("Use an image under 80 KB."));
        return;
      }
      resolve(value);
    };
    reader.readAsDataURL(file);
  });
}

export function saveAgentImage(id: string, value: string | null): void {
  const key = AGENT_IMAGE_KEY + id;
  if (value === null) localStorage.removeItem(key);
  else localStorage.setItem(key, value);
  window.dispatchEvent(new CustomEvent(AGENT_IMAGE_EVENT, { detail: id }));
}
