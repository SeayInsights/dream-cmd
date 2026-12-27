import { Download } from "lucide-react";
import { downloadCsv } from "./exportCsv";

/** A button that saves what is on the page as a CSV file. `rows` is read when it is pressed. */
export function ExportButton({ filename, rows, disabled = false, label = "Export CSV" }: { filename: string; rows: () => unknown[][]; disabled?: boolean; label?: string }) {
  return (
    <button type="button" className="icon-button" aria-label={label} title={`${label}: save what is shown as a file`} disabled={disabled} onClick={() => downloadCsv(filename, rows())}>
      <Download size={15} aria-hidden="true" />
    </button>
  );
}
