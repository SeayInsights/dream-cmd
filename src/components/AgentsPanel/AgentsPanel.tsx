import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import "./AgentsPanel.css";
import { AGENT_IMAGE_EVENT, agentImageOf, agentInitials, readAgentImageFile, saveAgentImage } from "./agentImage";
import { SessionCallError } from "../SessionsPanel/sessions";
import type { Agent, AgentsClient } from "./agents";
import { tauriAgentsClient } from "./tauriAgents";
import { AGENT_DRAFT_EVENT, modelFor, modelsOf, PROVIDERS, type AgentDraftDetail } from "./choices";
import { browserSkillStore, type SkillStore } from "./skillStore";
import { emptyLibrary, instructionBytes, MAX_ROLE_BYTES, normalizeLibrary, roleWithSkills, type AgentTemplate, type FolderLibrary } from "./skills";
import type { Handoff, HandoffsClient, HandoffStatus } from "./handoffs";
import { tauriHandoffsClient } from "./tauriHandoffs";


/** How often the hand-offs are read again while the panel is open: there is no event to wait for, and a hand-off changes as its agent works. */
const HANDOFF_POLL_MS = 5000;

const STATUS_WORDS: Record<HandoffStatus, string> = {
  sent: "waiting for its agent",
  delivered: "with its agent",
  replied: "answered",
  failed: "failed"
};

/** What the one-step orchestrator is told. It registers the other agents from the conversation. */
const ORCHESTRATOR_ROLE = "You are the orchestrator for this project. The owner talks to you. When the work needs a specialist, call register_agent with a short name, a provider (claude, codex, grok, or antigravity), and what that agent is for. The new agent answers to you and uses the builder permissions. Then hand it the task with send_task. Read what comes back with read_handoff and check_replies. Do a specialist's work yourself only when no agent that answers to you should do it.";

export interface AgentsPanelProps {
  /** Defaults to the Rust commands. Tests pass a stand-in. */
  client?: AgentsClient;
  /** Defaults to the Rust commands. The window only reads the hand-offs (ADR 0022). */
  handoffs?: HandoffsClient;
  /** The folder open in the workspace: the project whose agents are shown. Empty: none is open. */
  folder: string;
  /** A session was started as an agent: the caller shows its chat. */
  onOpenChat: (sessionId: string) => void;
  /** Continue setting up this saved agent's tool grants in Connections. */
  onOpenTools?: (agentId: string) => void;
  /** Whether the panel is on screen. Hidden panels pause hand-off polling until shown again. */
  shown?: boolean;
  /** Called after agents are created, updated, re-parented, or removed so sibling panels refresh. */
  onAgentsChange?: () => void;
  /** Imported agents and skills for the open folder. Defaults to this app's saved library. */
  skills?: SkillStore;
}

const words = (error: unknown) => (error instanceof SessionCallError ? `${error.message} (${error.code})` : error instanceof Error ? error.message : String(error));

interface Draft {
  /** The agent being edited, or null for a new one. */
  id: string | null;
  name: string;
  backend: string;
  model: string;
  role: string;
  orchestrator: string;
  /** Empty: the profile in the rules file. Otherwise reviewer, builder, research, or custom. */
  profile: string;
  /** Per-tool allow / ask / deny overrides. */
  toolRules: Array<{ tool: string; decision: "allow" | "ask" | "deny" }>;
}

const blank = (backend: string): Draft => ({ id: null, name: "", backend, model: "", role: "", orchestrator: "", profile: backend === "grok" ? "builder" : "", toolRules: [] });

/**
 * The agents of the open project: each with its provider, model and role and the agent it answers to, a form to make one or change
 * one, a remove that asks first, and a button that starts a session as the agent and shows its chat. Everything on screen is what
 * the agents file holds, read back after each change, and a refusal is shown in the store's own words. A provider that this app
 * cannot start is shown in the agent's row, and its chat button is off with that reason: the agent can still be kept and edited.
 */
export function AgentsPanel({ client = tauriAgentsClient, handoffs: handoffsClient = tauriHandoffsClient, folder, onOpenChat, onOpenTools, shown = true, onAgentsChange, skills = browserSkillStore }: AgentsPanelProps) {
  const [agents, setAgents] = useState<Agent[] | null>(null);
  // true only while the list held is what the latest read of the agents returned and no newer read has started. Not read yet, a read on its way
  // (after a save, say) or a read that failed all leave it false: the list held then may be older than the file and cannot say an agent is gone.
  const [agentsCurrent, setAgentsCurrent] = useState(false);
  const [backends, setBackends] = useState<string[] | null>(null);
  const [fetchedModels, setFetchedModels] = useState<string[] | null>(null);
  const [grokSignedIn, setGrokSignedIn] = useState<boolean | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [confirming, setConfirming] = useState<string | null>(null);
  const [busy, setBusy] = useState<{ kind: string; id?: string } | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [newAgent, setNewAgent] = useState<{ id: string; name: string } | null>(null);
  const [handoffs, setHandoffs] = useState<Handoff[] | null>(null);
  const [handoffError, setHandoffError] = useState<string | null>(null);
  const [opened, setOpened] = useState<string | null>(null);
  const [detail, setDetail] = useState<{ id: string; handoff: Handoff | null; error: string | null } | null>(null);
  const [library, setLibrary] = useState<FolderLibrary>(emptyLibrary);
  const [pendingSkills, setPendingSkills] = useState<string[]>([]);
  const [startedFrom, setStartedFrom] = useState("");
  const [startedPackage, setStartedPackage] = useState("");
  const [moreOpen, setMoreOpen] = useState(false);
  const [showAllSkills, setShowAllSkills] = useState(false);
  const [profileVersion, setProfileVersion] = useState(0);
  const [portrait, setPortrait] = useState<string | null>(null);
  const [portraitNote, setPortraitNote] = useState<string | null>(null);
  const [imageTick, setImageTick] = useState(0);
  const portraitDirty = useRef(false);
  const portraitInput = useRef<HTMLInputElement>(null);
  const clearPortrait = () => {
    setPortrait(null);
    setPortraitNote(null);
    portraitDirty.current = false;
  };

  const alive = useRef(true);
  const round = useRef(0);
  const folderRef = useRef(folder);
  folderRef.current = folder;
  const handoffRound = useRef(0);
  const openedRef = useRef<string | null>(null);
  openedRef.current = opened;
  const formRef = useRef<HTMLFormElement>(null);
  const wasShown = useRef(shown);

  useEffect(() => {
    if (shown === false) return;
    let cancel = false;
    setPendingSkills([]);
    if (folder === "") {
      setLibrary(emptyLibrary());
      return;
    }
    void skills.read(folder).then((next) => {
      if (!cancel && folderRef.current === folder) setLibrary(normalizeLibrary(next));
    }).catch((error) => {
      if (!cancel && folderRef.current === folder) setActionError(words(error));
    });
    return () => {
      cancel = true;
    };
  }, [folder, shown, skills]);

  const writeLibrary = (next: FolderLibrary) => {
    setLibrary(next);
    if (folder === "") return;
    void skills.write(folder, next).then((stored) => {
      if (alive.current && folderRef.current === folder) setLibrary(normalizeLibrary(stored));
    }).catch((error) => {
      if (alive.current) setActionError(words(error));
    });
  };

  // The hand-offs of the folder that is open NOW, and the one that is shown open, read again. A read that finishes after the folder
  // changed, or after a newer read started, is dropped.
  const refreshHandoffs = useCallback(() => {
    const mine = ++handoffRound.current;
    const project = folderRef.current;
    if (project === "") {
      setHandoffs(null);
      setHandoffError(null);
      return Promise.resolve();
    }
    const current = () => alive.current && mine === handoffRound.current && folderRef.current === project;
    const shown = openedRef.current;
    const reads: Promise<void>[] = [
      handoffsClient.list(project).then(
        (list) => {
          if (!current()) return;
          setHandoffs(list);
          setHandoffError(null);
        },
        (error) => {
          if (current()) setHandoffError(`The hand-offs could not be read: ${words(error)}`);
        }
      )
    ];
    if (shown !== null) {
      reads.push(
        handoffsClient.read(shown).then(
          (handoff) => {
            if (current() && openedRef.current === shown) setDetail({ id: shown, handoff, error: null });
          },
          (error) => {
            if (current() && openedRef.current === shown) setDetail({ id: shown, handoff: null, error: words(error) });
          }
        )
      );
    }
    return Promise.all(reads).then(() => undefined);
  }, [handoffsClient]);

  // Reads the folder that is open NOW, not the one open when the caller was made: an action that was started in one folder and
  // finishes in another must not bring the first folder's agents back under the second's name.
  const refresh = useCallback(() => {
    const mine = ++round.current;
    const project = folderRef.current;
    if (project === "") {
      setAgents(null);
      setLoadError(null);
      return Promise.resolve();
    }
    setAgentsCurrent(false);
    return client.list(project).then(
      (list) => {
        if (!alive.current || mine !== round.current || folderRef.current !== project) return;
        setAgents(list);
        setAgentsCurrent(true);
        setLoadError(null);
      },
      (error) => {
        if (!alive.current || mine !== round.current || folderRef.current !== project) return;
        setLoadError(words(error));
      }
    );
  }, [client]);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  // another project's agents are not this one's: nothing of the earlier folder stays on screen
  useEffect(() => {
    setAgents(null);
    setDraft(null);
    setStartedFrom("");
    setStartedPackage("");
    clearPortrait();
    setShowAllSkills(false);
    setConfirming(null);
    setActionError(null);
    setNewAgent(null);
    setHandoffs(null);
    setHandoffError(null);
    setOpened(null);
    setDetail(null);
    void refresh();
    void refreshHandoffs();
  }, [refresh, refreshHandoffs, folder]);

  useEffect(() => {
    const sync = () => setImageTick((tick) => tick + 1);
    window.addEventListener(AGENT_IMAGE_EVENT, sync);
    return () => window.removeEventListener(AGENT_IMAGE_EVENT, sync);
  }, []);

  useEffect(() => {
    if (shown && !wasShown.current && folder !== "") {
      void refreshHandoffs();
    }
    wasShown.current = shown;
  }, [shown, folder, refreshHandoffs]);

  useEffect(() => {
    if (!shown || folder === "") return;
    const timer = setInterval(() => void refreshHandoffs(), HANDOFF_POLL_MS);
    return () => clearInterval(timer);
  }, [refreshHandoffs, folder, shown]);

  useEffect(() => {
    if (draft !== null) {
      formRef.current?.scrollIntoView?.({ block: "nearest" });
    }
  }, [draft?.id, draft !== null]);

  // The registered-agent card lives in another panel. It reads this until Save writes the provider.
  useEffect(() => {
    const detail: AgentDraftDetail | null = draft?.id === null || draft === null ? null : { id: draft.id, backend: draft.backend, model: draft.model };
    window.dispatchEvent(new CustomEvent(AGENT_DRAFT_EVENT, { detail }));
    return () => {
      window.dispatchEvent(new CustomEvent(AGENT_DRAFT_EVENT, { detail: null }));
    };
  }, [draft?.id, draft?.backend, draft?.model]);

  const toggle = (id: string) => {
    if (openedRef.current === id) {
      setOpened(null);
      setDetail(null);
      return;
    }
    openedRef.current = id;
    setOpened(id);
    setDetail(null);
    void refreshHandoffs();
  };

  useEffect(() => {
    let stale = false;
    client.backends().then(
      (names) => !stale && setBackends(names),
      (error) => !stale && setLoadError((held) => held ?? `The providers could not be read: ${words(error)}`)
    );
    return () => {
      stale = true;
    };
  }, [client]);

  // The built-in list is shown at once. A backend that can name its models replaces that list when the command returns.
  const draftBackend = draft?.backend;
  useEffect(() => {
    if (draftBackend === undefined || client.models === undefined) {
      setFetchedModels(null);
      return;
    }
    let stale = false;
    client.models(draftBackend).then(
      (names) => {
        if (!stale) setFetchedModels(names);
      },
      () => {
        if (!stale) setFetchedModels(null);
      }
    );
    return () => {
      stale = true;
    };
  }, [client, draftBackend]);

  useEffect(() => {
    const bump = () => setProfileVersion((version) => version + 1);
    window.addEventListener("dream-command-profile", bump);
    return () => window.removeEventListener("dream-command-profile", bump);
  }, []);

  // One probe for the mark beside Grok. A client without signedIn (the tests' stand-in) shows nothing.
  // A profile change asks again, because each account profile has its own login.
  useEffect(() => {
    if (client.signedIn === undefined) return;
    let stale = false;
    client.signedIn("grok").then(
      (value) => {
        if (!stale) setGrokSignedIn(value);
      },
      () => {
        if (!stale) setGrokSignedIn(false);
      }
    );
    return () => {
      stale = true;
    };
  }, [client, profileVersion]);

  // Only a list that is current says an agent is gone; otherwise an id the list lacks is all there is: the agent may have been made after the list was read.
  const lacking = (id: string) => (agentsCurrent ? "an agent that is no longer there" : id);
  const agentName = (id: string) => agents?.find((a) => a.id === id)?.name ?? lacking(id);
  const firstLine = (task: string) => task.split("\n").find((line) => line.trim() !== "") ?? "";
  const nameOf = (id: string | null) => (id === null ? null : (agents?.find((a) => a.id === id)?.name ?? lacking(id)));
  const canStart = (agent: Agent) => backends === null || backends.includes(agent.backend);

  const run = async (what: string, work: () => Promise<void>, id?: string) => {
    if (busy !== null) return;
    const project = folderRef.current;
    setBusy({ kind: what, id });
    setActionError(null);
    // an action writes before the read that follows it starts, so for that time the list held is older than the store: it is not
    // current from here, and a read that was already on its way answers for before the write and is dropped
    round.current += 1;
    setAgentsCurrent(false);
    try {
      await work();
    } catch (error) {
      // a refusal that came after the owner opened another folder is about the first one: it is shown, with that folder named, not under the second's name alone
      if (alive.current) setActionError(folderRef.current === project ? words(error) : `In ${project}: ${words(error)}`);
    }
    if (!alive.current) return;
    setBusy(null);
    await refresh();
  };

  const startNew = () => {
    setConfirming(null);
    setNewAgent(null);
    setStartedFrom("");
    setStartedPackage("");
    setPendingSkills([]);
    setMoreOpen(false);
    clearPortrait();
    setDraft(blank(backends?.[0] ?? "claude"));
  };

  const edit = (agent: Agent) => {
    setConfirming(null);
    setActionError(null);
    setNewAgent(null);
    setStartedFrom("");
    setStartedPackage("");
    setMoreOpen(true);
    setPortrait(agentImageOf(agent.id));
    setPortraitNote(null);
    portraitDirty.current = false;
    setDraft({
      id: agent.id,
      name: agent.name,
      backend: agent.backend,
      model: agent.model ?? "",
      role: agent.role,
      orchestrator: agent.orchestrator_id ?? "",
      profile: agent.profile ?? "",
      toolRules: Object.entries(agent.tool_rules ?? {}).map(([tool, decision]) => ({ tool, decision })),
    });
  };

  const save = (event: FormEvent) => {
    event.preventDefault();
    if (draft === null || folder === "") return;
    const form = draft;
    const project = folder;
    const image = portrait;
    const imageDirty = portraitDirty.current;
    const before = form.id === null ? null : (agents?.find((a) => a.id === form.id) ?? null);
    const rulesRecord: Record<string, "allow" | "ask" | "deny"> = {};
    for (const r of form.toolRules) {
      const name = r.tool.trim();
      if (name) rulesRecord[name] = r.decision;
    }
    const hasRules = Object.keys(rulesRecord).length > 0 || Object.keys(before?.tool_rules ?? {}).length > 0;
    const fields = {
      name: form.name.trim(),
      backend: form.backend,
      model: form.model.trim() === "" ? null : form.model.trim(),
      role: form.role,
      profile: form.profile === "" ? null : form.profile,
      ...(hasRules ? { tool_rules: rulesRecord } : {}),
    };
    if (fields.name === "" || fields.backend === "") return;
    void run("save", async () => {
      const saved = form.id === null ? await client.create(project, fields) : await client.update(form.id, fields);
      if (imageDirty) {
        try {
          saveAgentImage(saved.id, image);
        } catch {
          if (alive.current) setActionError("The agent was saved, but its image could not be stored on this computer.");
        }
      }
      const wanted = form.orchestrator === "" ? null : form.orchestrator;
      if (wanted !== (before?.orchestrator_id ?? null)) {
        try {
          await client.setOrchestrator(saved.id, wanted);
        } catch (error) {
          // the agent is kept as saved, and the form stays open on what was asked
          if (alive.current) {
            const said = `${saved.name} was saved, but it could not be set to answer to ${nameOf(wanted) ?? "that agent"}: ${words(error)}`;
            if (folderRef.current === project) {
              setDraft({ ...form, id: saved.id });
              setActionError(said);
            } else {
              // the form belongs to the folder it was filled in; the notice says which folder it is about
              setActionError(`In ${project}: ${said}`);
            }
          }
          return;
        }
      }
      if (form.id === null && pendingSkills.length > 0) {
        try {
          const current = await skills.read(project);
          const next = { ...current, equipped: { ...current.equipped, [saved.id]: pendingSkills } };
          const stored = await skills.write(project, next);
          if (alive.current && folderRef.current === project) {
            setLibrary(stored);
            setPendingSkills([]);
          }
        } catch (error) {
          if (alive.current) setActionError(words(error));
        }
      }
      if (alive.current && folderRef.current === project) {
        setDraft(null);
        setStartedFrom("");
        setStartedPackage("");
        clearPortrait();
        const openTools = form.id === null && saved.backend === "claude" && onOpenTools !== undefined;
        if (openTools) setNewAgent({ id: saved.id, name: saved.name });
        else setNewAgent(null);
        if (form.id === null && !openTools) await startChat(saved, pendingSkills);
      }
      onAgentsChange?.();
    });
  };

  const remove = (agent: Agent) => {
    // the folder as the page holds it (what the Files panel reported), not `agent.project`, which is the folder as the app keeps it
    const project = folderRef.current;
    void run("remove", async () => {
      await client.remove(agent.id);
      if (alive.current && folderRef.current === project) {
        setConfirming(null);
        setNewAgent((held) => held?.id === agent.id ? null : held);
        setDraft((held) => (held?.id === agent.id ? null : held));
      }
      onAgentsChange?.();
    }, agent.id);
  };

  const startChat = async (agent: Agent, skillIds?: string[]) => {
    const ids = skillIds ?? library.equipped[agent.id] ?? [];
    const equipped = ids.flatMap((id) => {
      const skill = library.skills.find((item) => item.id === id);
      return skill ? [skill] : [];
    });
    const merged = roleWithSkills(agent.role, equipped);
    const fields = { name: agent.name, backend: agent.backend, model: agent.model, role: agent.role, profile: agent.profile ?? null };
    if (merged !== agent.role) {
      if (instructionBytes(merged) > MAX_ROLE_BYTES) throw new Error(`Equipped skills do not fit in the ${MAX_ROLE_BYTES} byte instructions. Shorten a skill or unequip one.`);
      await client.update(agent.id, { ...fields, role: merged });
    }
    let started: Awaited<ReturnType<typeof client.start>> | null = null;
    let startError: unknown = null;
    try {
      started = await client.start(agent.id);
    } catch (error) {
      startError = error;
    }
    if (merged !== agent.role) {
      try {
        await client.update(agent.id, fields);
      } catch (error) {
        if (startError === null) startError = error;
      }
    }
    // the session was started; it is shown whichever folder is open now, since the Sessions panel lists every session
    if (alive.current && started) onOpenChat(started.session_id);
    if (startError) throw startError;
  };

  const chat = (agent: Agent) => void run("chat", () => startChat(agent), agent.id);

  const orchestratorBackend = () => {
    const known = backends ?? [];
    return PROVIDERS.find((name) => known.includes(name)) ?? known[0] ?? "claude";
  };

  const standUp = () => {
    if (folder === "" || busy !== null) return;
    const project = folder;
    const backend = orchestratorBackend();
    void run("orchestrator", async () => {
      const saved = await client.create(project, { name: "Orchestrator", backend, model: null, role: ORCHESTRATOR_ROLE, profile: "builder" });
      if (alive.current && folderRef.current === project) {
        setDraft(null);
        setNewAgent(null);
      }
      await startChat(saved);
      onAgentsChange?.();
    });
  };

  const buildFrom = (template: AgentTemplate, skillIds: string[] = [], packageId = "") => {
    setConfirming(null);
    setNewAgent(null);
    setStartedFrom(template.id);
    setStartedPackage(packageId);
    setPendingSkills(skillIds.filter((id) => library.skills.some((skill) => skill.id === id)));
    setMoreOpen(true);
    clearPortrait();
    setDraft({ id: null, name: template.name, backend: template.backend || (backends?.[0] ?? ""), model: template.model ?? "", role: template.role, orchestrator: "", profile: template.profile ?? "", toolRules: [] });
  };

  const others = (draft?.id === null || draft === null ? agents : agents?.filter((a) => a.id !== draft.id)) ?? [];
  // the providers to offer: those the app can start, those it knows of and cannot start yet, and the one this agent already has
  const offered = (backends === null ? (draft === null ? [] : [draft.backend]) : [...new Set([...backends, ...PROVIDERS, ...(draft === null ? [] : [draft.backend])])]).filter((name) => name !== "");
  const providerOption = (name: string) => {
    const sign = name === "grok" && grokSignedIn !== null ? (grokSignedIn ? " · signed in" : " · not signed in") : "";
    const missing = backends !== null && !backends.includes(name) ? " (not available yet)" : "";
    return `${name}${sign}${missing}`;
  };

  return (
    <section className="agents-panel" aria-label="Agents">
      <div className="ap-head">
        <h2>Agents</h2>
        <button type="button" onClick={startNew} disabled={folder === "" || busy !== null || draft?.id === null}>
          New agent
        </button>
      </div>
      <p className="ap-note">{folder === "" ? "Open a folder in Files first: the agents are the project's, and the project is the folder that is open." : <>Agents of <code>{folder}</code></>}</p>

      {loadError !== null ? (
        <p className="ap-error" role="alert">
          {loadError}
        </p>
      ) : null}
      {actionError !== null ? (
        <p className="ap-error" role="alert">
          {actionError}
        </p>
      ) : null}
      {newAgent !== null && onOpenTools ? (
        <div className="ap-next-step" role="status">
          <span><strong>{newAgent.name}</strong> is ready. Choose the tools it can use next.</span>
          <button type="button" onClick={() => onOpenTools(newAgent.id)} aria-label={`Continue tool setup for ${newAgent.name}`}>Choose tools</button>
        </div>
      ) : null}

      {folder === "" ? null : agents === null ? (
        loadError === null ? (
          <p className="ap-note" role="status">Reading the agents…</p>
        ) : null
      ) : agents.length === 0 ? (
        <div className="ap-empty">
          <p className="ap-note" role="status">No agent in this project yet.</p>
          <p>Set up the orchestrator. In its chat, ask it to add the other agents. It registers them, and they answer to it.</p>
          {draft === null ? (
            <span className="ap-actions">
              <button type="button" onClick={standUp} disabled={busy !== null}>Set up the orchestrator</button>
              <button type="button" onClick={startNew} disabled={busy !== null}>Create an agent yourself</button>
            </span>
          ) : null}
        </div>
      ) : (
        <>
        {agents.every((agent) => agent.orchestrator_id !== null) ? (
          <div className="ap-next-step">
            <span>No agent here is an orchestrator. Set one up, then ask it to add the others.</span>
            <button type="button" onClick={standUp} disabled={busy !== null || draft !== null}>Set up the orchestrator</button>
          </div>
        ) : null}
        <ul className="ap-list" aria-label="Agents of the project">
          {agents.map((agent) => {
            const editing = draft?.id === agent.id;
            const backend = editing ? draft.backend : agent.backend;
            const model = editing ? (draft.model === "" ? null : draft.model) : agent.model;
            const profile = editing ? (draft.profile === "" ? null : draft.profile) : agent.profile;
            const shown = editing ? { ...agent, backend, model, profile } : agent;
            return (
            <li key={agent.id} className="ap-agent">
              <div className="ap-agent-head">
                {(() => {
                  void imageTick;
                  const picture = agentImageOf(agent.id);
                  return picture ? <img className="ap-face" src={picture} alt="" /> : <span className="ap-face" aria-hidden="true">{agentInitials(agent.name)}</span>;
                })()}
                <strong className="ap-name">{agent.name}</strong>
                <span className="ap-provider">
                  {shown.backend} · <span className="ap-model">{shown.model ?? "default model"}</span>
                  {shown.backend === "grok" && grokSignedIn !== null ? (grokSignedIn ? " · signed in" : " · not signed in") : ""}
                  {shown.profile ? ` · ${shown.profile}` : ""}
                </span>
              </div>
              {agent.role !== "" ? <p className="ap-role">{agent.role}</p> : null}
              {agent.orchestrator_id !== null ? <p className="ap-note">Answers to {nameOf(agent.orchestrator_id)}</p> : null}
              {!canStart(shown) ? <p className="ap-note">{shown.backend === "codex" ? "Codex is unavailable. Check sign-in with codex login status and restart Dream Command. The agent is kept and can be edited." : `${shown.backend} cannot be started by this app yet: it is kept, and can be edited.`}</p> : null}
              <span className="ap-actions">
                <button type="button" onClick={() => chat(agent)} disabled={busy !== null || !canStart(shown)} aria-label={`Chat with ${agent.name}`}>
                  {busy?.kind === "chat" && busy.id === agent.id ? "Starting…" : "Chat"}
                </button>
                <button type="button" onClick={() => edit(agent)} disabled={busy !== null} aria-label={`Edit ${agent.name}`}>
                  Edit
                </button>
                {onOpenTools ? <button type="button" onClick={() => onOpenTools(agent.id)} disabled={busy !== null} aria-label={`Configure tools for ${agent.name}`}>Tools</button> : null}
                {confirming === agent.id ? (
                  <span className="ap-confirm" role="group" aria-label={`Remove ${agent.name}`}>
                    <span>Remove {agent.name}?</span>
                    <button type="button" className="ap-danger" onClick={() => remove(agent)} disabled={busy !== null}>
                      Remove
                    </button>
                    <button type="button" onClick={() => setConfirming(null)} disabled={busy !== null}>
                      Keep
                    </button>
                  </span>
                ) : (
                  <button type="button" onClick={() => setConfirming(agent.id)} disabled={busy !== null} aria-label={`Remove ${agent.name}`}>
                    Remove
                  </button>
                )}
              </span>
            </li>
            );
          })}
        </ul>
        </>
      )}

      {draft !== null ? (
        <form ref={formRef} className="ap-form" onSubmit={save} aria-label={draft.id === null ? "New agent" : "Edit agent"}>
          {draft.id === null && library.templates.length > 0 ? (
            <>
              <label htmlFor="ap-template">Start from</label>
              <select id="ap-template" value={library.templates.some((item) => item.id === startedFrom) ? startedFrom : ""} onChange={(event) => {
                const chosen = event.target.value;
                if (chosen === "") {
                  setStartedFrom("");
                  setStartedPackage("");
                  setPendingSkills([]);
                  setMoreOpen(false);
                  clearPortrait();
                  setDraft(blank(backends?.[0] ?? "claude"));
                  return;
                }
                const template = library.templates.find((item) => item.id === chosen);
                if (template) buildFrom(template, [], startedPackage);
              }}>
                <option value="">Blank agent</option>
                {library.templates.map((template) => <option key={template.id} value={template.id}>{template.name}</option>)}
              </select>
            </>
          ) : null}
          <label htmlFor="ap-name">Name</label>
          <input id="ap-name" value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} autoFocus />
          <label htmlFor="ap-backend">Provider</label>
          <select
            id="ap-backend"
            value={draft.backend}
            onChange={(e) => {
              const backend = e.target.value;
              const profile = draft.id === null && draft.profile === "" && backend === "grok" ? "builder" : draft.profile;
              setDraft({ ...draft, backend, profile, model: modelFor(backend, draft.model) });
            }}
          >
            {draft.backend === "" ? <option value="">Choose a provider</option> : null}
            {offered.map((name) => (
              <option key={name} value={name}>
                {providerOption(name)}
              </option>
            ))}
          </select>
          <p className="ap-note">{draft.backend === "grok" && grokSignedIn !== null ? (grokSignedIn ? "Grok is signed in for this account profile." : "Grok is not signed in for this account profile. Sign in from Connections.") : "Sign-in for this provider is in Connections. This form only knows whether Grok is signed in."}</p>
          <label htmlFor="ap-role">Instructions</label>
          <textarea
            id="ap-role"
            value={draft.role}
            rows={7}
            placeholder="What this agent is for and how it should work. It is given to the agent when its session starts."
            onChange={(e) => setDraft({ ...draft, role: e.target.value })}
          />
          <details className="ap-more" open={moreOpen} onToggle={(event) => setMoreOpen(event.currentTarget.open)}>
            <summary>More</summary>
            <div className="ap-portrait">
              {portrait ? <img src={portrait} alt="" /> : <span aria-hidden="true">{draft.name.trim() ? agentInitials(draft.name) : ""}</span>}
              <button type="button" onClick={() => portraitInput.current?.click()}>{portrait ? "Change image" : "Add image"}</button>
              {portrait ? <button type="button" onClick={() => { setPortrait(null); portraitDirty.current = true; setPortraitNote(null); }}>Remove image</button> : null}
              <input ref={portraitInput} type="file" hidden accept="image/*" aria-label={draft.id === null ? "Image for the new agent" : `Image for ${draft.name || "this agent"}`} onChange={(event) => {
                const file = event.target.files?.[0] ?? null;
                event.target.value = "";
                if (!file) return;
                void readAgentImageFile(file).then((value) => {
                  setPortrait(value);
                  portraitDirty.current = true;
                  setPortraitNote(null);
                }).catch((error) => setPortraitNote(error instanceof Error ? error.message : "Use an image under 80 KB."));
              }} />
              {portraitNote ? <p className="ap-note">{portraitNote}</p> : null}
            </div>
            <label htmlFor="ap-model">Model</label>
            <input id="ap-model" list="ap-models" value={draft.model} onChange={(e) => setDraft({ ...draft, model: e.target.value })} placeholder="the provider's default: pick one or type a name" spellCheck={false} autoComplete="off" />
            <datalist id="ap-models">
              {(fetchedModels && fetchedModels.length > 0 ? fetchedModels : modelsOf(draft.backend)).map((name) => (
                <option key={name} value={name} />
              ))}
            </datalist>
            <label htmlFor="ap-profile">Permissions</label>
            <select id="ap-profile" value={draft.profile} onChange={(e) => setDraft({ ...draft, profile: e.target.value })}>
              <option value="">The app's profile</option>
              <option value="reviewer">Reviewer</option>
              <option value="builder">Builder</option>
              <option value="research">Research</option>
              <option value="custom">Custom</option>
            </select>
            <p className="ap-note">Permissions decide what a session may do. They are not the account profile.</p>
            <div className="ap-tool-rules">
              <div className="ap-tool-rules-head">
                <span>Tool overrides</span>
                <button
                  type="button"
                  onClick={() => setDraft({ ...draft, toolRules: [...draft.toolRules, { tool: "", decision: "deny" }] })}
                >
                  Add tool rule
                </button>
              </div>
              {draft.toolRules.map((rule, index) => (
                <div className="ap-tool-rule-row" key={index}>
                  <input
                    aria-label={`Tool name ${index + 1}`}
                    placeholder="Tool (e.g. Bash, Write)"
                    value={rule.tool}
                    onChange={(e) => {
                      const next = draft.toolRules.slice();
                      next[index] = { ...rule, tool: e.target.value };
                      setDraft({ ...draft, toolRules: next });
                    }}
                  />
                  <select
                    aria-label={`Tool decision ${index + 1}`}
                    value={rule.decision}
                    onChange={(e) => {
                      const next = draft.toolRules.slice();
                      next[index] = { ...rule, decision: e.target.value as "allow" | "ask" | "deny" };
                      setDraft({ ...draft, toolRules: next });
                    }}
                  >
                    <option value="allow">Allow</option>
                    <option value="ask">Ask</option>
                    <option value="deny">Deny</option>
                  </select>
                  <button
                    type="button"
                    onClick={() => setDraft({ ...draft, toolRules: draft.toolRules.filter((_, i) => i !== index) })}
                  >
                    Remove
                  </button>
                </div>
              ))}
            </div>
            {draft.backend === "grok" ? <p className="ap-note">A running session keeps the flags it started with. A profile change applies the next time that session starts.</p> : null}
            {draft.id === null && (library.packages ?? []).length > 0 ? (
              <>
                <label htmlFor="ap-package">Package</label>
                <select id="ap-package" value={(library.packages ?? []).some((item) => item.id === startedPackage) ? startedPackage : ""} onChange={(event) => {
                  const pack = (library.packages ?? []).find((item) => item.id === event.target.value);
                  if (!pack) { setStartedPackage(""); return; }
                  const template = library.templates.find((item) => item.id === pack.templateId);
                  if (!template) return;
                  buildFrom(template, pack.skillIds, pack.id);
                }}>
                  <option value="">Choose a package</option>
                  {(library.packages ?? []).map((item) => <option key={item.id} value={item.id}>{item.id}</option>)}
                </select>
              </>
            ) : null}
            {library.skills.length > 0 ? (
              <fieldset className="ap-skill-picks">
                <legend>Attach skills</legend>
                {(showAllSkills || library.skills.length <= 8 ? library.skills : library.skills.slice(0, 8).concat(library.skills.slice(8).filter((skill) => (draft.id === null ? pendingSkills : (library.equipped[draft.id] ?? [])).includes(skill.id)))).map((skill) => {
                  const picked = draft.id === null ? pendingSkills.includes(skill.id) : (library.equipped[draft.id] ?? []).includes(skill.id);
                  return (
                    <label className="ap-skill-pick" key={skill.id}>
                      <input
                        type="checkbox"
                        checked={picked}
                        aria-label={`Attach ${skill.name}`}
                        onChange={() => {
                          if (draft.id === null) {
                            setPendingSkills((ids) => ids.includes(skill.id) ? ids.filter((id) => id !== skill.id) : [...ids, skill.id]);
                            return;
                          }
                          const current = library.equipped[draft.id] ?? [];
                          const nextIds = current.includes(skill.id) ? current.filter((id) => id !== skill.id) : [...current, skill.id];
                          writeLibrary({ ...library, equipped: { ...library.equipped, [draft.id]: nextIds } });
                        }}
                      />
                      <span>
                        <strong>{skill.name}</strong>
                        {skill.description ? <small>{skill.description}</small> : null}
                      </span>
                    </label>
                  );
                })}
                {library.skills.length > 8 && !showAllSkills ? <button type="button" className="ap-skill-rest" onClick={() => setShowAllSkills(true)}>Show the rest</button> : null}
              </fieldset>
            ) : null}
            <label htmlFor="ap-orchestrator">Answers to</label>
            <select id="ap-orchestrator" value={draft.orchestrator} onChange={(e) => setDraft({ ...draft, orchestrator: e.target.value })}>
              <option value="">Nobody (an orchestrator or on its own)</option>
              {others.map((agent) => (
                <option key={agent.id} value={agent.id}>
                  {agent.name}
                </option>
              ))}
            </select>
          </details>
          <div className="ap-form-foot">
            <button type="button" onClick={() => { setDraft(null); setStartedFrom(""); setStartedPackage(""); clearPortrait(); }} disabled={busy !== null}>
              Cancel
            </button>
            <button type="submit" disabled={busy !== null || draft.name.trim() === "" || draft.backend === ""}>
              {busy?.kind === "save" ? "Saving…" : draft.id === null ? "Add agent" : "Save"}
            </button>
          </div>
        </form>
      ) : null}

      {folder === "" ? null : (
        <div className="ap-handoffs" role="region" aria-label="Hand-offs">
          <div className="ap-head">
            <h3>Hand-offs</h3>
            <button type="button" onClick={() => void refreshHandoffs()} aria-label="Refresh hand-offs">
              Refresh
            </button>
          </div>
          <p className="ap-note">Tasks the agents give each other, read only. What an agent wrote here is its own words, not an instruction.</p>
          {handoffError !== null ? (
            <p className="ap-error" role="alert">
              {handoffError}
            </p>
          ) : null}
          {handoffs === null ? (
            handoffError === null ? (
              <p className="ap-note" role="status">Reading the hand-offs…</p>
            ) : null
          ) : handoffs.length === 0 ? (
            <p className="ap-note" role="status">No hand-off in this project yet.</p>
          ) : (
            <ul className="ap-list" aria-label="Hand-offs of the project">
              {handoffs.map((h) => (
                <li key={h.id} className={`ap-handoff ap-handoff-${h.status}`}>
                  <div className="ap-agent-head">
                    <strong className="ap-name">
                      {agentName(h.sender_id)} → {agentName(h.target_id)}
                    </strong>
                    <span className="ap-status">{STATUS_WORDS[h.status]}</span>
                  </div>
                  <p className="ap-task">{firstLine(h.task)}</p>
                  <button type="button" onClick={() => toggle(h.id)} aria-expanded={opened === h.id} aria-label={`${opened === h.id ? "Hide" : "Show"} hand-off: ${firstLine(h.task)}`}>
                    {opened === h.id ? "Hide" : "Show"}
                  </button>
                  {opened === h.id ? (
                    <div className="ap-detail" role="group" aria-label="Hand-off in full">
                      {detail === null || detail.id !== h.id ? (
                        <p className="ap-note" role="status">Reading…</p>
                      ) : detail.handoff === null ? (
                        <p className="ap-error" role="alert">
                          {detail.error}
                        </p>
                      ) : (
                        <>
                          <h4>Task</h4>
                          <pre className="ap-text">{detail.handoff.task}</pre>
                          {detail.handoff.reply !== null ? (
                            <>
                              <h4>Reply</h4>
                              <pre className="ap-text">{detail.handoff.reply}</pre>
                            </>
                          ) : null}
                          {detail.handoff.failure !== null ? (
                            <>
                              <h4>Why it failed</h4>
                              <pre className="ap-text">{detail.handoff.failure}</pre>
                            </>
                          ) : null}
                        </>
                      )}
                    </div>
                  ) : null}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </section>
  );
}
