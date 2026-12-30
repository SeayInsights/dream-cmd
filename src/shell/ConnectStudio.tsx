import { Button } from "../ui";
import "./ConnectStudio.css";

/**
 * What a screen shows in place of its content when Dream Studio is not connected. It says which screen needs it, what keeps working
 * without it, and offers to look again, so a missing database never reads as an error in the screen itself.
 */
export function ConnectStudio({ screen, gives, detail, onCheck }: { screen: string; gives: string; detail: string; onCheck?: () => void }) {
  return <section className="connect-studio" aria-label={`${screen} needs Dream Studio`}>
    <h2>Connect Dream Studio to use {screen}</h2>
    <p>{screen} {gives} Dream Studio keeps that record, and it is not connected on this computer.</p>
    <p>Folders, chats, agents, files and the terminal work without it. Install Dream Studio and restart Dream Command, then check again.</p>
    {onCheck ? <Button variant="primary" onClick={onCheck}>Check again</Button> : null}
    <details><summary>Details</summary><code>{detail}</code></details>
  </section>;
}
