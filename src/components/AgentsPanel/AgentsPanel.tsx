import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import "./AgentsPanel.css";
import { AGENT_IMAGE_EVENT, agentImageOf, agentInitials, readAgentImageFile, saveAgentImage } from "./agentImage";
import { SessionCallError } from "../SessionsPanel/sessions";
import type { Agent, AgentsClient } from "./agents";
import { tauriAgentsClient } from "./tauriAgents";
import { suggestAgents, suggestStarts } from "./suggestions";
import { AGENT_DRAFT_EVENT, modelFor, modelLabel, modelsOf, PROFILE_NAMES, PROFILE_WORDS, PROVIDERS, ROLE_PRESETS, type AgentDraftDetail } from "./choices";
import { defaultProfilesClient, type ProfilesClient } from "./tauriProfiles";
import { useSignIn } from "./useSignIn";
import { openAccount } from "../AccountDialog/openAccount";
import { ProviderHealth } from "./ProviderHealth";
import { browserSkillStore, type SkillStore } from "./skillStore";
import { emptyLibrary, instructionBytes, MAX_ROLE_BYTES, normalizeLibrary, roleWithSkills, type AgentTemplate, type FolderLibrary } from "./skills";
import type { Handoff, HandoffsClient } from "./handoffs";
import { tauriHandoffsClient } from "./tauriHandoffs";
import type { AgentDraft as Draft } from "./draft";
import { AgentRow } from "./AgentRow";
import { HandoffsSection } from "./HandoffsSection";
import { OrgChart } from "./OrgChart";
import { SkillPicks } from "./SkillPicks";
import { ToolRulesEditor } from "./ToolRulesEditor";
import { Wizard } from "../Wizard/Wizard";
import { ModelChips } from "./ModelChips";
import { Skeleton } from "../../shell/Skeleton";
import { UndoStrip, useUndo } from "../../shell/UndoStrip";


/** How often the hand-offs are read again while the panel is open: there is no event to wait for, and a hand-off changes as its agent works. */
const HANDOFF_POLL_MS = 5000;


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
  /** Work orders in review, from Dream Studio. Absent or null when no Dream Studio is connected: the panel then works from its own facts only. */
  reviewWaiting?: number | null;
  /** Where each provider's sign-in state is read. Defaults to the desktop app's; tests pass a stand-in. */
  profiles?: ProfilesClient;
}

const words = (error: unknown) => (error instanceof SessionCallError ? `${error.message} (${error.code})` : error instanceof Error ? error.message : String(error));


const blank = (backend: string): Draft => ({ id: null, name: "", backend, model: "", role: "", orchestrator: "", profile: backend === "grok" ? "builder" : "", toolRules: [] });

/**
 * The agents of the open project: each with its provider, model and role and the agent it answers to, a form to make one or change
 * one, a remove that asks first, and a button that starts a session as the agent and shows its chat. Everything on screen is what
 * the agents file holds, read back after each change, and a refusal is shown in the store's own words. A provider that this app
 * cannot start is shown in the agent's row, and its chat button is off with that reason: the agent can still be kept and edited.
 */
export function AgentsPanel({ client = tauriAgentsClient, handoffs: handoffsClient = tauriHandoffsClient, folder, onOpenChat, onOpenTools, shown = true, onAgentsChange, skills = browserSkillStore, profiles, reviewWaiting }: AgentsPanelProps) {
  const [agents, setAgents] = useState<Agent[] | null>(null);
  const profilesHolder = useRef<ProfilesClient | null>(profiles ?? null);
  if (profiles) profilesHolder.current = profiles;
  else profilesHolder.current ??= defaultProfilesClient();
  const providerHealth = useSignIn(profilesHolder.current, PROVIDERS);
  // true only while the list held is what the latest read of the agents returned and no newer read has started. Not read yet, a read on its way
  // (after a save, say) or a read that failed all leave it false: the list held then may be older than the file and cannot say an agent is gone.
  const [agentsCurrent, setAgentsCurrent] = useState(false);
  const [backends, setBackends] = useState<string[] | null>(null);
  const [fetchedModels, setFetchedModels] = useState<string[] | null>(null);
  const [grokSignedIn, setGrokSignedIn] = useState<boolean | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const undo = useUndo();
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
  // the owner's Cancel and Retry: what Rust refuses is shown as it says it, and the list is read again either way
  const controlHandoff = async (call: Promise<unknown>) => {
    try {
      await call;
      setHandoffError(null);
    } catch (reason) {
      setHandoffError(words(reason));
    }
    void refreshHandoffs();
  };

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
  const nameOf = (id: string | null) => (id === null ? null : (agents?.find((a) => a.id === id)?.name ?? lacking(id)));
  const canStart = (agent: Agent) => backends === null || backends.includes(agent.backend);
  const starts = agents === null ? [] : suggestStarts({ agents, handoffs: handoffs ?? [], nameOf: agentName, canStart: (id) => { const found = agents.find((item) => item.id === id); return found !== undefined && canStart(found); }, now: Date.now(), reviewWaiting });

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
    setNewAgent(null);
    setStartedFrom("");
    setStartedPackage("");
    setPendingSkills([]);
    setMoreOpen(false);
    clearPortrait();
    setDraft(blank(backends?.[0] ?? "claude"));
  };

  const edit = (agent: Agent) => {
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
    const forget = () => {
      if (alive.current && folderRef.current === project) {
        setNewAgent((held) => held?.id === agent.id ? null : held);
        setDraft((held) => (held?.id === agent.id ? null : held));
      }
      onAgentsChange?.();
    };
    // an agent others answer to is refused, and the refusal is the answer: it is attempted now, where the click was, not after the undo time
    if ((agents ?? []).some((other) => other.orchestrator_id === agent.id)) {
      void run("remove", async () => {
        await client.remove(agent.id);
        forget();
      }, agent.id);
      return;
    }
    // everything else waits a few seconds out of sight, and Undo cancels it. It does not go through `run`, which does nothing while
    // another action is busy: a removal the owner asked for is not dropped because something else was running when its time came.
    undo.defer(agent.id, `Removed ${agent.name}.`, async () => {
      try {
        await client.remove(agent.id);
        forget();
      } catch (error) {
        if (alive.current) setActionError(folderRef.current === project ? words(error) : `In ${project}: ${words(error)}`);
      }
      if (alive.current) await refresh();
    });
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

  const renderDraftForm = () => {
    if (draft === null) return null;
    const suggestions = agents === null ? [] : suggestAgents(agents);
    const startFrom = (
      <>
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
          {draft.id === null && suggestions.length > 0 ? (
            <div className="ap-suggest" role="group" aria-label="Suggested for you">
              <strong>Suggested for you</strong>
              <ul>
                {suggestions.map(({ preset, reason }) => (
                  <li key={preset.id}>
                    <button type="button" aria-label={`Suggested: ${preset.label}`} onClick={() => setDraft({ ...draft, name: draft.name.trim() === "" ? preset.label : draft.name, role: preset.role, profile: preset.profile })}>{preset.label}</button>
                    <small>{reason}</small>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}
          {draft.id === null ? (
            <div className="ap-presets" role="group" aria-label="Start from a role">
              <span>Start from a role:</span>
              {ROLE_PRESETS.map((preset) => (
                <button key={preset.id} type="button" onClick={() => setDraft({ ...draft, name: draft.name.trim() === "" ? preset.label : draft.name, role: preset.role, profile: preset.profile })}>{preset.label}</button>
              ))}
            </div>
          ) : null}
      </>
    );
    const nameField = (
      <>
          <label htmlFor="ap-name">Name</label>
          <input id="ap-name" value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} autoFocus />
      </>
    );
    const providerFields = (
      <>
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
          {draft.backend !== "" && draft.backend !== "grok" && providerHealth.status[draft.backend] ? (
            <>
            <p className="ap-note"><ProviderHealth id={draft.backend} report={providerHealth.status[draft.backend]} onOpenProfile={openAccount} /></p>
            </>
          ) : null}
          <p className="ap-note">{draft.backend === "grok" && grokSignedIn !== null ? (grokSignedIn ? "Grok is signed in for this account profile." : "Grok is not signed in for this account profile. Sign in from your profile (the person icon at the top right).") : "Sign-in for every provider is in your profile (the person icon at the top right)."}</p>
      </>
    );
    const instructionsField = (
      <>
          <label htmlFor="ap-role">Instructions</label>
          <textarea
            id="ap-role"
            value={draft.role}
            rows={7}
            placeholder="What this agent is for and how it should work. It is given to the agent when its session starts."
            onChange={(e) => setDraft({ ...draft, role: e.target.value })}
          />
      </>
    );
    const portraitBlock = (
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
    );
    const modelFields = (
      <>
            <label htmlFor="ap-model">Model</label>
            <input id="ap-model" list="ap-models" value={draft.model} onChange={(e) => setDraft({ ...draft, model: e.target.value })} placeholder="the provider's default: pick one or type a name" spellCheck={false} autoComplete="off" />
            <datalist id="ap-models">
              {(fetchedModels && fetchedModels.length > 0 ? fetchedModels : modelsOf(draft.backend)).map((name) => (
                <option key={name} value={name} />
              ))}
            </datalist>
      </>
    );
    const permissionFields = (
      <>
            <label htmlFor="ap-profile">Permissions</label>
            <select id="ap-profile" value={draft.profile} onChange={(e) => setDraft({ ...draft, profile: e.target.value })}>
              <option value="">The app's profile</option>
              <option value="reviewer">Reviewer</option>
              <option value="builder">Builder</option>
              <option value="research">Research</option>
              <option value="custom">Custom</option>
            </select>
            <p className="ap-note">{PROFILE_WORDS[draft.profile] ?? PROFILE_WORDS[""]} Permissions decide what a session may do. They are not the account profile.</p>
            <ToolRulesEditor rules={draft.toolRules} onChange={(toolRules) => setDraft({ ...draft, toolRules })} />
            {draft.backend === "grok" ? <p className="ap-note">A running session keeps the flags it started with. A profile change applies the next time that session starts.</p> : null}
      </>
    );
    const packageAndSkills = (
      <>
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
              <SkillPicks library={library} draftId={draft.id} pendingSkills={pendingSkills} showAll={showAllSkills} onShowAll={() => setShowAllSkills(true)} setPendingSkills={setPendingSkills} writeLibrary={writeLibrary} />
            ) : null}
      </>
    );
    const orchestratorField = (
      <>
            <label htmlFor="ap-orchestrator">Answers to</label>
            <select id="ap-orchestrator" value={draft.orchestrator} onChange={(e) => setDraft({ ...draft, orchestrator: e.target.value })}>
              <option value="">Nobody (an orchestrator or on its own)</option>
              {others.map((agent) => (
                <option key={agent.id} value={agent.id}>
                  {agent.name}
                </option>
              ))}
            </select>
      </>
    );
    if (draft.id !== null) {
      return (
        <form ref={formRef} className="ap-form" onSubmit={save} aria-label="Edit agent">
          {nameField}
          {providerFields}
          {instructionsField}
          <details className="ap-more" open={moreOpen} onToggle={(event) => setMoreOpen(event.currentTarget.open)}>
            <summary>More</summary>
            {portraitBlock}
            {modelFields}
            {permissionFields}
            {packageAndSkills}
            {orchestratorField}
          </details>
          <div className="ap-form-foot">
            <button type="button" onClick={() => { setDraft(null); setStartedFrom(""); setStartedPackage(""); clearPortrait(); }} disabled={busy !== null}>
              Cancel
            </button>
            <button type="submit" disabled={busy !== null || draft.name.trim() === "" || draft.backend === ""}>
              {busy?.kind === "save" ? "Saving…" : "Save"}
            </button>
          </div>
        </form>
      );
    }
    const profileName = PROFILE_NAMES[draft.profile] ?? PROFILE_NAMES[""];
    const modelName = draft.model === "" ? "the provider's default" : modelLabel(draft.backend, draft.model);
    const answersTo = others.find((agent) => agent.id === draft.orchestrator)?.name ?? "Nobody";
    return (
      <Wizard
        formRef={formRef}
        label="New agent"
        submitLabel="Add agent"
        busy={busy !== null}
        canSubmit={draft.name.trim() !== "" && draft.backend !== ""}
        onSubmit={save}
        onCancel={() => { setDraft(null); setStartedFrom(""); setStartedPackage(""); clearPortrait(); }}
        preview={
          <div className="ap-preview">
            <div className="ap-portrait">{portrait ? <img src={portrait} alt="" /> : <span aria-hidden="true">{draft.name.trim() ? agentInitials(draft.name) : ""}</span>}</div>
            <strong>{draft.name.trim() || "Unnamed agent"}</strong>
            <span>{draft.backend === "" ? "No provider yet" : `${draft.backend} · ${modelName}`}</span>
            <span>{profileName}</span>
            {draft.role.trim() ? <p>{draft.role.trim().slice(0, 140)}{draft.role.trim().length > 140 ? "…" : ""}</p> : null}
          </div>
        }
        steps={[
          {
            id: "purpose", title: "Purpose", hint: "What is this agent for? Start from a role or a template, or write it yourself.",
            content: <>{startFrom}{instructionsField}</>,
            summary: [{ label: "Instructions", value: draft.role.trim() ? draft.role.trim().slice(0, 120) : "None yet" }]
          },
          {
            id: "name", title: "Name", hint: "A short name the other agents and you will call it. The badge is made from the name unless you add an image.",
            ready: draft.name.trim() !== "",
            content: <>{nameField}{portraitBlock}</>,
            summary: [{ label: "Name", value: draft.name.trim() || "None yet" }, { label: "Image", value: portrait ? "Your image" : "Made from the name" }]
          },
          {
            id: "provider", title: "Provider", hint: "Which company's agent does the work, and which model. Pick a specific model, or follow the latest of a kind.",
            ready: draft.backend !== "",
            content: <>{providerFields}<ModelChips backend={draft.backend} model={draft.model} onPick={(model) => setDraft({ ...draft, model })} />{modelFields}</>,
            summary: [{ label: "Provider", value: draft.backend || "None yet" }, { label: "Model", value: modelName }]
          },
          {
            id: "skills", title: "Skills", hint: "Skills are written know-how the agent is given. Pick the ones it should start with. You can add more later.",
            content: library.skills.length > 0 || (library.packages ?? []).length > 0 ? packageAndSkills : <p className="ap-note">There are no skills in this folder yet. Add some from Skills, and give them to this agent from its row.</p>,
            summary: [{ label: "Skills", value: pendingSkills.length === 0 ? "None" : `${pendingSkills.length} chosen` }]
          },
          {
            id: "permissions", title: "Permissions", hint: "What a session of this agent may do without asking you.",
            content: <>{permissionFields}{orchestratorField}</>,
            summary: [{ label: "Permissions", value: profileName }, { label: "Answers to", value: answersTo }]
          }
        ]}
      />
    );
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
          {loadError} <button type="button" onClick={() => void refresh()}>Retry</button>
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
          <Skeleton label="Reading the agents…" />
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
        {agents.length > 1 ? (
          <details className="ap-chart" open>
            <summary>Org chart</summary>
            <OrgChart agents={agents} handoffs={handoffs} nameOf={nameOf} disabled={busy !== null} onMove={(id, orchestrator) => void run("move", async () => { await client.setOrchestrator(id, orchestrator); }, id)} />
          </details>
        ) : null}
        {starts.length > 0 ? (
          <div className="ap-suggest" role="group" aria-label="Suggested to start">
            <strong>Suggested to start</strong>
            <ul>
              {starts.map((item) => {
                const agent = agents.find((candidate) => candidate.id === item.agentId)!;
                return (
                  <li key={item.agentId}>
                    <button type="button" aria-label={`Start ${agent.name}`} onClick={() => chat(agent)} disabled={busy !== null}>{agent.name}</button>
                    <small>{item.reason}{item.source === "dream-studio" ? " (from Dream Studio)" : ""}</small>
                  </li>
                );
              })}
            </ul>
          </div>
        ) : null}
        <UndoStrip undo={undo} />
        <ul className="ap-list" aria-label="Agents of the project">
          {agents.filter((agent) => !undo.isHeld(agent.id)).map((agent) => (
            <AgentRow key={agent.id} agent={agent} draft={draft} grokSignedIn={grokSignedIn} imageTick={imageTick} busy={busy} nameOf={nameOf} canStart={canStart} onChat={() => chat(agent)} onEdit={() => edit(agent)} onRemove={() => remove(agent)} onOpenTools={onOpenTools} />
          ))}
        </ul>
        </>
      )}

      {renderDraftForm()}

      {folder === "" ? null : (
        <HandoffsSection handoffs={handoffs} handoffError={handoffError} opened={opened} detail={detail} agentName={agentName} onToggle={toggle} onRefresh={() => void refreshHandoffs()} onCancel={(id) => void controlHandoff(handoffsClient.cancel(id))} onRetry={(id) => void controlHandoff(handoffsClient.retry(id))} />
      )}
    </section>
  );
}
