# 0011 — Workspace layout and navigation

Status: accepted (2026-10-21). Refines 0010, which stays proposed. This ADR renames 0010's three levels (operator thread, work view, agent traffic) as Main, thread and agent, and adds the layout, the members list and per-agent tool control.

## Context
The owner reviewed layout mockups over several rounds. The first three options differed in what they could do, not only in how they were arranged, so they were redone with one identical set of functions. The owner then chose the thread-tree layout ("A2") and asked for three changes: members move back under the threads, members show every available agent when Main is selected and only the thread's agents when a thread is selected, and each agent's tools are manageable from the interface. The approved spec is the Dream Studio docstore entry `specs/workspace-ui/spec.md`.

## Decision
1. **Left side.** A narrow project rail, then a sidebar holding Main, the threads of the selected project as a tree under Main, and Members underneath the tree.
2. **Members follow the selection.** With Main selected, Members lists every agent registered for the project. With a thread selected, it lists only the agents in that thread. Each row shows the agent's session state from the session supervisor (ADR 0005); the interface does not make presence up.
3. **Top bar.** A breadcrumb (Main, or Main / thread), a Files button, a Connectors button and Search. Files and Connectors each open a panel on the right and close when pressed again.
4. **Agent panel.** Selecting a member opens a panel on the right with a starting profile (Reviewer, Builder, Custom), a per-tool policy of Allow, Ask or Deny, and the agent's equipped skills. Policy is enforced by the approval gate (ADR 0007), not by the interface.
5. **Navigation has three levels:** Main, thread, agent. Up returns from a thread to Main; Previous and Next move between sibling threads; selecting an agent opens its panel. Each has a keyboard equivalent.
6. **Center.** Main shows the orchestrator chat, where each ask appears as a card for its thread. A thread shows the orchestrator's messages, each agent's messages and tool lines, approvals inline with the decisions the engine offers, and a box to reply in the thread or to one agent.
7. **Long thread lists.** The tree has a filter, shows unread threads first, and collapses closed threads.
8. **First version** includes the above plus Files with editor, terminal and diff review, a task list of work orders in dependency order, shared Context, the audit log, and Connectors. **Deferred:** Vault, Artifacts, scheduled work. Cost and usage are read from Dream Studio and not built here.

## Alternatives rejected
- **Thread opens beside Main (A1).** Two levels only, and no place for an agent level.
- **Stacked panes with collapsed parents (A3).** Its agent level survives as the agent panel here. The stacked layout stays the fallback if the tree grows too long in real use; it needs no change to the data model.
- **Conversation-, workspace- and overview-centered layouts (the first A, B and C).** Superseded because each carried different functions, so they could not be compared as layouts.
- **Members as a top-bar button.** The owner moved it back under the threads.

## Consequences and risks
- A tree of threads can get long. The filter, ordering and collapsing in decision 7 are requirements, not polish.
- The agent panel promises controls that must be backed by the gate for every backend (ADR 0007 requires the gate for each backend). ADR 0010 notes that backends differ in what they support, so where a backend cannot enforce a rule the panel must say so and must not show Deny for something it cannot block.
- Threads and messages need the event log (ADR 0006) and a thread store. No work in this ADR can ship before those exist.
- Policy and Context need Dream Studio tables, and the interface now writes (ADR 0012).

## Built so far (work order 1edabe29)
The shell opens the two right-hand panels from the top bar and puts the three workspace tools in one of them.
- **Top bar:** the breadcrumb (always Main today) and the Files and Connectors buttons. Search is not built: it searches thread titles and messages, and there are none yet.
- **Sidebar:** Main, a Threads section and a Members section. Threads and Members list nothing and say what they wait for (the conversation store and the session supervisor, ADR 0005), because the interface does not make presence up.
- **Files panel:** Files, Changes and Terminal tabs sharing one folder. Files stays mounted (its open files hold unsaved text), Changes is dropped while it is not on screen, whether another tab is chosen or the whole panel is closed (it holds a git watcher), Terminal starts when first shown and is kept; it starts in the folder open at that moment and does not follow a later change, because a changed folder would end the shell session.
- **Connectors panel:** the adapters in Dream Studio's profiles, each with a state that Dream Command's status command derives (`offline` when the profile's role says it is disabled, otherwise `unknown`; the profile has no state column). A failed read says so and is not shown as an empty list. Spec FR-012 (each connector's real state) is therefore not met: nothing reads whether a tool is signed in or reachable.
- **The folder belongs to the window, not to a project.** Dream Studio's project read carries no folder, and a panel keyed to the selected project would lose unsaved text when another project was clicked. The last folder is remembered for the next launch.
- **Closing a panel keeps it.** The workspace is built the first time it is opened and then only hidden, so closing it neither ends the shell nor drops unsaved text.
- **The old dashboard is still the centre.** Main's chat does not exist yet, so the centre shows the project screen it showed before; the right-hand rail it had returns whenever no panel is open.
- **With no project registered**, the top bar and its panels still open, because the workspace does not depend on a project.
- **Not built:** real connector state (FR-012), the agent panel, Up/Previous/Next navigation, the tree's filter and unread ordering, resizing the panel, and Search.

## Built so far: the task list (work order 1308938f)
FR-014 (a task list of work orders in dependency order, from Dream Studio) is built as a third panel, opened by a Tasks button between Files and Connectors.
- **What it lists:** the open work orders (created, in_progress, blocked, in_review, pushed, ci_issues) of the project on screen, in an order where each comes after every open work order it waits on, with milestone order, then sequence, then when it was created (compared as text), then id breaking ties: the keys of Dream Studio's own next-work-order query, so the ready-to-start work orders come in the order Dream Studio would hand them out. It follows the room that is clicked. It reads Dream Studio through a new read-only command, `get_work_order_graph(project_id)`, and reads only when the panel is open (Refresh reads again).
- **What each row says:** its status as stored, its milestone, type and sequence, its block reason if it has one, and either "Ready to start" (status `created` and every dependency closed: Dream Studio's own definition of the next work order) or what it waits on, by title and status. A work order already under way (in_progress, in_review, pushed, ci_issues) or blocked says nothing about readiness; its status says where it is. The summary line gives the open, ready-to-start and waiting counts and the open work orders by status, so the numbers add up. Only `closed` counts as met, which is Dream Studio's own rule. A dependency on a cancelled or deleted work order, on one in another project, or on an id with no work order behind it is said to be that, not hidden.
- **Loops:** a dependency loop (including a work order that depends on itself), and the work stuck behind one, is flagged and listed after the work that is not in one; nothing is dropped.
- **Not listed:** the project's closed, cancelled and deleted work orders are not listed; the summary line says how many there are of each.
- **Checked against the database:** in the real window, for two real projects (Dream Command, 31 open; Dream Studio, 194 open), the count, the exact set of work orders, the ready-to-start and waiting counts (13 of 31 and 125 of 194 ready to start; 13 and 23 waiting), the counts by status, every dependency ordering (14 and 27), every title, and the order of the ready-to-start rows (exactly Dream Studio's queue order) agree with what plain SQL on Dream Studio's database gives, using Dream Studio's own definitions. This was checked by hand with a script, not by the test suite.
- **Not built:** filters, grouping by milestone, opening a work order, writing anything back (ADR 0012 governs writes and none is made), a live update (it reads when opened and on Refresh), and virtualisation (194 rows list in about 0.1 seconds; a review measured the ordering of 5,000 work orders with 20 dependencies each at about 3 seconds, and nothing longer than a few hundred is tested in the page). Keyboard order follows the page: the rooms come before the panel.

## Evidence
The layout comes from the owner's choices across the mockup rounds. The project rail, the breadcrumb and the toggling of the Files and Connectors panels are taken from the approved "A2 refined" mockup; the spec describes only the toggling of the agent panel. The mockups use sample content and are a design reference, not a tested prototype. Nothing here has been usability-tested. Slack and Discord behavior is taken from the secondary sources cited in ADR 0010.
