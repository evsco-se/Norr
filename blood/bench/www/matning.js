// Gemensam rapportering. Samma kod körs i alla webbläsare och mäter med webbläsarens egen klocka.
(function () {
  "use strict";
  var fraga = new URLSearchParams(location.search);
  var korning = fraga.get("run") || "";
  if (!korning) return;
  var sida = document.documentElement.getAttribute("data-sida");
  function skicka(steg, data) {
    var p = new URLSearchParams(data);
    p.set("run", korning);
    p.set("sida", sida);
    return fetch("/h/" + steg + "?" + p, { method: "POST", cache: "no-store" });
  }
  function tvaRutor() {
    return new Promise(function (klar) {
      requestAnimationFrame(function () { requestAnimationFrame(klar); });
    });
  }
  addEventListener("load", function () {
    skicka("laddad", {});
    setTimeout(function () {
      Promise.resolve(window.matarbete).then(function () {
        var arbete = performance.now();
        return tvaRutor().then(function () {
          var ritad = performance.now();
          var n = performance.getEntriesByType("navigation")[0];
          var data = {
            dom: n.domContentLoadedEventEnd,
            last: n.loadEventEnd,
            arbete: arbete,
            ritad: ritad,
            bredd: innerWidth,
            hojd: innerHeight,
            synlig: document.visibilityState
          };
          var vila = window.matvila || 0;
          return new Promise(function (klar) { setTimeout(klar, vila); }).then(function () {
            if (window.matextra) Object.assign(data, window.matextra());
            return skicka("klar", data);
          });
        });
      }).then(function (svar) { return svar.text(); }).then(function (nasta) {
        if (nasta) setTimeout(function () { location.href = nasta; }, 300);
      });
    }, 0);
  });
})();
