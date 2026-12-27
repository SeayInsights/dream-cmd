# How we know a change worked

Dream Command has no analytics of its own and sends nothing to its makers, so there is no dashboard that says whether a change helped.
That is on purpose. It means "how we will know" has to be written down with each change, and it has to be something one person can
check.

## The four lines every pull request answers

The pull request template asks them in this order.

1. **Who it is for.** One person or one situation. If you cannot name one, the change may not be needed.
2. **Behaviour that should change.** What is different on screen, in words.
3. **How we will know.** The check. Pick the cheapest one that can fail:
   - a test that fails without the change (logic, parsing, ordering, anything that decides allow or deny);
   - the app run in `npm run tauri:dev`, with a screenshot or a few lines of what was seen (anything on screen);
   - a number a script computes (contrast ratios, the count of controls under 24px), held by a test so it cannot drift back;
   - the owner's own report, when only the owner can tell (is this clearer?). Say that it is the owner's call.
4. **Not run.** What was not run or not seen. Say it here once; do not repeat it in commits.

## Writing the hypothesis down

A change that is meant to make something better states it as a guess that could be wrong:

> We think *X* will make *Y* easier for *Z*. We will know because *check*. If *check* does not show it, we undo it.

Put that in the work order's description when the work order is created, so it is there before the work and not written
afterwards to fit what was built.

## What a passing test does not prove

A passing UI test says the component behaves as the test describes. It does not say the window looks right, that a control fits at a
narrow width, or that a person finds it. Those need the app run and looked at, or the owner's report.

## What we do not measure

How often a panel is opened, how long anything takes in a person's hands, and whether anyone is confused. If a decision needs one of
these (for example which layout to remove), ask the owner; do not guess from the code.
