/** The four pages of the top bar. One is open at a time, and Overview is where the window starts. Everything else is a tab inside one of them. */
export type Place = "overview" | "messages" | "plan" | "insights";

export const PLACES: { place: Place; label: string; hint: string }[] = [
  { place: "overview", label: "Overview", hint: "Overview: every project at a glance, with each card opening the page it comes from" },
  { place: "messages", label: "Messages", hint: "Messages: talk with your agents, with the side panel beside them" },
  { place: "plan", label: "Plan", hint: "Plan: the board, timeline and gantt of the open project" },
  { place: "insights", label: "Insights", hint: "Insights: analytics, verified runs and the audit log" }
];
