try {
  document.documentElement.dataset.theme = window.localStorage.getItem("dream-command.theme") === "light" ? "light" : "dark";
} catch {
  document.documentElement.dataset.theme = "dark";
}
