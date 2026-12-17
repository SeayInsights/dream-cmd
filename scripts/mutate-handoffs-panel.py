"""scripts/mutate-handoffs-panel.py (work order b11768fb, ADR 0022): breakages of the hand-offs view of the Agents panel.

Breaks src/components/AgentsPanel/AgentsPanel.tsx one way at a time; the panel's tests must fail; the file is put back. A row whose
old text is not found exactly once is reported, never skipped. Run it from PowerShell (vitest does not find its tests from Git Bash).
Breakages that were tried and are equivalent, so are not rows: dropping the folder test from the guard of a read (a change of folder
also starts a newer read, which the round test already drops), dropping the alive test (React ignores a state change of an unmounted
panel), and dropping the open-id test from the read of the open hand-off (every way of opening another starts a newer read, and a
hand-off that was closed is not drawn from that state).
usage: python scripts/mutate-handoffs-panel.py <result file> [part of a name ...]   (it edits the source and restores it; do not use the tree meanwhile)
"""
import os
import subprocess
import sys

R = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FILE = "src/components/AgentsPanel/AgentsPanel.tsx"
TESTS = "src/components/AgentsPanel"


def vitest():
    p = subprocess.Popen(f"npx vitest run {TESTS}", cwd=R, shell=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
    try:
        out, _ = p.communicate(timeout=300)
    except subprocess.TimeoutExpired:
        subprocess.run(f"taskkill /F /T /PID {p.pid}", shell=True, capture_output=True)
        p.communicate()
        return "HUNG"
    if "Tests " not in out:
        return "NO-RESULT"
    return "SURVIVED" if p.returncode == 0 else "KILLED"


B = [
 ("panel: an older read replaces a newer one", "const current = () => alive.current && mine === handoffRound.current && folderRef.current === project;", "const current = () => alive.current && folderRef.current === project;"),
 ("panel: an older read of the open hand-off replaces a newer one", "if (current() && openedRef.current === shown) setDetail({ id: shown, handoff, error: null });", "if (alive.current && openedRef.current === shown) setDetail({ id: shown, handoff, error: null });"),
 ("panel: the failure of an older read is shown after a newer one worked", "if (current()) setHandoffError(`The hand-offs could not be read: ${words(error)}`);", "if (alive.current) setHandoffError(`The hand-offs could not be read: ${words(error)}`);"),
 ("panel: polling goes on after the panel is closed", "return () => clearInterval(timer);", "return () => {};"),
 ("panel: polling is every two seconds", "const HANDOFF_POLL_MS = 5000;", "const HANDOFF_POLL_MS = 2000;"),
 ("panel: polling is every ten seconds", "const HANDOFF_POLL_MS = 5000;", "const HANDOFF_POLL_MS = 10000;"),
 ("panel: an error stays after the next read works", "          setHandoffs(list);\n          setHandoffError(null);", "          setHandoffs(list);"),
 ("panel: the open hand-off stays open in another folder", "    setHandoffError(null);\n    setOpened(null);\n    setDetail(null);\n    void refresh();", "    setHandoffError(null);\n    void refresh();"),
 ("panel: the hand-offs of the folder left stay on screen", "    setHandoffs(null);\n    setHandoffError(null);\n    setOpened(null);", "    setHandoffError(null);\n    setOpened(null);"),
 ("panel: an id is called gone whatever the state of the list (the guard removed)", '(agentsCurrent ? "an agent that is no longer there" : id)', '("an agent that is no longer there")'),
 ("panel: an id is never called gone", '(agentsCurrent ? "an agent that is no longer there" : id)', '(id)'),
 ("panel: the start of a read does not make the list not current", "    setAgentsCurrent(false);\n    return client.list(project).then(", "    return client.list(project).then("),
 ("panel: the answer of a read does not make the list current", "        setAgentsCurrent(true);\n", ""),
 ("panel: an action does not make the list not current", "    round.current += 1;\n    setAgentsCurrent(false);\n    try {", "    round.current += 1;\n    try {"),
 ("panel: a read already on its way when an action starts is still taken", "    round.current += 1;\n    setAgentsCurrent(false);\n    try {", "    setAgentsCurrent(false);\n    try {"),
 ("panel: the \"Answers to\" label of an agent is always gone", "?.name ?? lacking(id)));", '?.name ?? "an agent that is no longer there"));'),
 ("panel: the sender and target of a hand-off are never called gone", "agents?.find((a) => a.id === id)?.name ?? lacking(id);", "agents?.find((a) => a.id === id)?.name ?? id;"),
 ("panel: an empty first line is the preview", 'task.split("\\n").find((line) => line.trim() !== "") ?? ""', 'task.split("\\n")[0]'),
 ("panel: Show does not read the hand-off", "    setDetail(null);\n    void refreshHandoffs();\n  };", "    setDetail(null);\n  };"),
 ("panel: Refresh does not read", 'onClick={() => void refreshHandoffs()} aria-label="Refresh hand-offs"', 'onClick={() => {}} aria-label="Refresh hand-offs"'),
 ("panel: a reply is shown as markup", '<pre className="ap-text">{detail.handoff.reply}</pre>', '<pre className="ap-text" dangerouslySetInnerHTML={{ __html: detail.handoff.reply }} />'),
 ("panel: a status is shown by the raw word", 'failed: "failed"', 'failed: "x"'),
]

result_file = sys.argv[1]
only = sys.argv[2:]
lines = []
full = os.path.join(R, FILE)
for name, old, new in B:
    if only and not any(o in name for o in only):
        continue
    raw = open(full, "rb").read()
    text = raw.decode("utf-8")
    crlf = "\r\n" in text
    t = text.replace("\r\n", "\n")
    n = t.count(old)
    if n != 1:
        lines.append(f"ERROR {name}: old text found {n} times")
        print(lines[-1], flush=True)
        continue
    mutated = t.replace(old, new)
    open(full, "wb").write((mutated.replace("\n", "\r\n") if crlf else mutated).encode("utf-8"))
    try:
        r = vitest()
    finally:
        open(full, "wb").write(raw)
    lines.append(f"{r} {name}   [{TESTS}]")
    print(lines[-1], flush=True)
killed = sum(1 for l in lines if l.startswith("KILLED"))
lines.append(f"TOTAL {len(lines)}: {killed} killed, {len(lines) - killed} not")
open(result_file, "w", encoding="utf-8").write("\n".join(lines) + "\n")
print(lines[-1])
