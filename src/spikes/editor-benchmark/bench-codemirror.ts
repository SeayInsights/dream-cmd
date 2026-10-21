import { CodeMirrorAdapter } from "./codemirror-adapter";
import { runScenario } from "./bench-driver";

void runScenario(new CodeMirrorAdapter(), document.getElementById("editor") as HTMLElement);
