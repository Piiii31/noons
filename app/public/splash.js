// Keep internal readiness checks in the main window's notification channel.
window.noonChecks = function (reports) {
  var list = document.getElementById("checks");
  if (!list) return;
  var agents = reports.filter(function (report) {
    return ["claude", "codex", "gemini", "hermes", "agy"].includes(report.id);
  });
  var lines = [];
  function add(text, state) {
    var line = document.createElement("li");
    line.dataset.state = state;
    line.textContent = text;
    lines.push(line);
  }
  agents.forEach(function (agent) {
    if (agent.state === "info") add(agent.title + " · " + agent.words, "info");
    if (agent.state === "update") add(agent.words, "warn");
    if (agent.state === "warn") add(agent.title + " · " + agent.words, "warn");
  });
  if (agents.some(function (agent) { return agent.state === "checking"; })) {
    add("Checking CLI versions…", "checking");
  }
  list.replaceChildren.apply(list, lines);
};
