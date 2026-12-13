// Se ejecuta antes del primer fotograma: pone en la pantalla de carga los
// colores del último tema usado, para que no haya un salto de color.
(function () {
  try {
    var t = JSON.parse(localStorage.getItem("ls-boot") || "null");
    if (!t) return;
    var r = document.documentElement;
    for (var k in t.colors) {
      if (/^--[a-z-]+$/.test(k) && /^#[0-9a-f]{6}$/i.test(t.colors[k])) r.style.setProperty(k, t.colors[k]);
    }
    if (t.mode === "light" || t.mode === "dark") r.style.colorScheme = t.mode;
  } catch (e) {}
})();
