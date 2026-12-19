// Draws the launch window's checks. The app calls noonChecks each time one of them ends.
window.noonChecks = function (reports) {
  var list = document.getElementById("checks");
  if (!list) return;
  list.replaceChildren.apply(
    list,
    reports.map(function (report) {
      var line = document.createElement("li");
      line.dataset.state = report.state;
      var title = document.createElement("span");
      title.textContent = report.title;
      line.append(title);
      if (report.words) {
        var words = document.createElement("small");
        words.textContent = report.words;
        line.append(words);
      }
      return line;
    }),
  );
};
