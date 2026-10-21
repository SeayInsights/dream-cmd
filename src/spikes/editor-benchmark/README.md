# Editor benchmark (ADR 0003)

A spike that measured CodeMirror 6 against Monaco. The result and its limits are recorded in
[ADR 0003](../../../docs/adr/0003-editor-codemirror-vs-monaco.md). This folder is an npm workspace
(`package.json` at the repository root lists `src/spikes/*`), so a root `npm install` installs
both editors, and `npm test` from the root runs this folder's tests.

## Files

| File | What it is |
|---|---|
| `adapter.ts` | The thin interface both editors implement, and `languageFor` |
| `codemirror-adapter.ts`, `monaco-adapter.ts` | The two implementations |
| `contract.ts` | One suite of behaviour, run against both by `codemirror.test.ts` and `monaco.test.ts` |
| `decision.ts`, `decision.test.ts` | The decision rule and its tests on made-up data |
| `results.json` | What the benchmark measured, every run included |
| `adr-recorded.test.ts` | Holds the ADR to `results.json` |
| `bench-*.html`, `bench-*.ts`, `serve.mjs`, `run-bench.mjs` | The harness: pages, local server, runner |
| `summary.mjs`, `summary.test.ts`, `bench-driver.test.ts`, `serve.test.ts` | Tests of the harness itself: how runs are summed, what makes a run fail, whether the driver notices an editor holding the wrong text, and what the server will and will not serve |
| `manifest.json` | The files each scenario opens (two are large real files on the owner's machine) |
| `write-adr-result.mjs` | Rebuilds the ADR's Result section from `results.json` |

## Run it again

Close other heavy programs first, since the numbers are memory and timing. From the repository root:

```
npx vite build --config src/spikes/editor-benchmark/vite.bench.config.ts
node src/spikes/editor-benchmark/run-bench.mjs --runs 3
node src/spikes/editor-benchmark/write-adr-result.mjs
npm test
```

`run-bench.mjs` needs Microsoft Edge at its default path and the two large files named in
`manifest.json`; edit the manifest to use files you have. Only the sizes and names of those files
are recorded, never their contents. The runner takes about five minutes.
