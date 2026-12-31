// Fast mängd arbete: data, sortering, text, tal och DOM. Slumpen har fast frö, så alla gör exakt samma sak.
window.matarbete = (function () {
  "use strict";
  var fro = 12345;
  function slump() { fro = (Math.imul(fro, 1103515245) + 12345) & 0x7fffffff; return fro / 0x7fffffff; }
  var summa = bibliotek.kor();
  var poster = [];
  for (var i = 0; i < 60000; i++) poster.push({ id: i, namn: "post " + Math.floor(slump() * 1e6).toString(36), pris: Math.floor(slump() * 1e5) / 100, grupp: i % 37 });
  for (var varv = 0; varv < 3; varv++) poster = JSON.parse(JSON.stringify(poster));
  poster.sort(function (a, b) { return a.namn < b.namn ? -1 : a.namn > b.namn ? 1 : a.id - b.id; });
  var grupper = new Map();
  poster.forEach(function (p) { grupper.set(p.grupp, (grupper.get(p.grupp) || 0) + p.pris); });
  grupper.forEach(function (v) { summa += Math.round(v); });
  var tal = new Float64Array(1 << 18);
  for (i = 0; i < tal.length; i++) tal[i] = slump();
  for (varv = 0; varv < 12; varv++) for (i = 1; i < tal.length - 1; i++) tal[i] = (tal[i - 1] + tal[i] * 2 + tal[i + 1]) / 4;
  summa += Math.round(tal[1000] * 1e6);
  var text = poster.slice(0, 20000).map(function (p) { return p.namn; }).join(" ");
  summa += (text.match(/[a-f]\d[g-z]/g) || []).length;
  var lista = document.getElementById("lista"), bit = document.createDocumentFragment();
  poster.slice(0, 4000).forEach(function (p) {
    var rad = document.createElement("div"); rad.className = "rad";
    var b = document.createElement("b"), s = document.createElement("span"), e = document.createElement("i");
    b.textContent = p.id; s.textContent = p.namn; e.textContent = p.pris.toFixed(2);
    rad.append(b, s, e); bit.append(rad);
  });
  lista.append(bit);
  for (varv = 0; varv < 5; varv++) {
    Array.from(lista.children).forEach(function (rad, nr) { rad.style.paddingLeft = (nr + varv) % 9 + "px"; });
    summa += lista.offsetHeight;
  }
  document.getElementById("svar").textContent = "Klar.";
  window.matsumma = summa;
  return Promise.resolve();
})();
