(function () {
  "use strict";
  var $ = function (id) { return document.getElementById(id); };
  var info = null;

  function text(el, value) { el.textContent = value == null ? "" : String(value); }
  function el(tag, cls, value) { var e = document.createElement(tag); if (cls) e.className = cls; if (value != null) e.textContent = value; return e; }

  function maskWord(word) {
    return String(word || "").split(/(\s+|-)/).map(function (part) {
      return /^\s+$|^-$/.test(part) || part.length === 0 ? part : part[0] + "*".repeat(part.length - 1);
    }).join("");
  }

  function getJson(path, headers) {
    return fetch(path, { cache: "no-store", headers: headers || {} }).then(function (res) {
      return res.json().catch(function () { return null; }).then(function (body) {
        if (!res.ok) {
          var err = body && body.error ? body.error : { code: "internal", message: "HTTP " + res.status };
          throw err;
        }
        return body;
      });
    });
  }

  // --- status en info ---
  function loadInfo() {
    return getJson("/v1/test/info").then(function (data) {
      info = data;
      text($("version"), "dafke-eid " + data.version + " — " + data.url);
      $("token-row").hidden = !data.tokenRequired;
      var dl = $("status");
      dl.textContent = "";
      var rows = [
        ["Verbinding", "verbonden"],
        ["Versie", data.version + " (protocol " + data.protocol + ")"],
        ["Adres", data.url],
        ["Toegelaten websites", data.origins.join(", ")],
        ["Aanmelden met PIN", data.authOrigins.length ? data.authOrigins.join(", ") : "geen enkele website"],
        ["Token vereist", data.tokenRequired ? "ja" : "nee"],
        ["Platform", data.platform],
      ];
      if (data.logFile) rows.push(["Logbestand", data.logFile]);
      rows.forEach(function (r) { dl.appendChild(el("dt", null, r[0])); dl.appendChild(el("dd", null, r[1])); });
      text($("log-file"), data.logFile ? "Ook bewaard in " + data.logFile : "Laatste gebeurtenissen (alleen in het geheugen).");
    }).catch(function () { text($("conn"), "niet verbonden"); });
  }

  // --- lezers live ---
  var readers = [];
  function renderReaders() {
    var ul = $("readers");
    ul.textContent = "";
    if (readers.length === 0) { ul.appendChild(el("li", "muted", "Geen kaartlezer gevonden. Sluit er een aan.")); return; }
    readers.forEach(function (r) {
      var li = el("li");
      li.appendChild(el("span", "badge " + (r.cardPresent ? "ok" : "warn"), r.cardPresent ? "kaart" : "leeg"));
      li.appendChild(el("span", null, r.name));
      if (r.atr) { li.appendChild(document.createTextNode(" ")); li.appendChild(el("code", "muted", "ATR " + r.atr)); }
      ul.appendChild(li);
    });
  }
  function connectEvents() {
    var source = new EventSource("/v1/events");
    source.addEventListener("status", function (e) { readers = JSON.parse(e.data).readers; renderReaders(); });
    function update(e) {
      var ev = JSON.parse(e.data);
      if (ev.type === "reader-added" && !readers.some(function (r) { return r.name === ev.reader; })) readers.push({ name: ev.reader, cardPresent: false });
      if (ev.type === "reader-removed") readers = readers.filter(function (r) { return r.name !== ev.reader; });
      readers = readers.map(function (r) {
        if (r.name !== ev.reader) return r;
        if (ev.type === "card-inserted") return { name: r.name, cardPresent: true, atr: ev.atr };
        if (ev.type === "card-removed") return { name: r.name, cardPresent: false };
        return r;
      });
      if (ev.type === "card-removed") { $("card").hidden = true; text($("read-status"), "Kaart verwijderd."); lastCard = null; }
      renderReaders();
      loadLog();
    }
    ["reader-added", "reader-removed", "card-inserted", "card-removed"].forEach(function (t) { source.addEventListener(t, update); });
    source.onerror = function () { text($("conn"), "verbinding verbroken, opnieuw proberen…"); };
  }

  // --- test lezen ---
  var lastCard = null;
  function row(dl, label, value) { dl.appendChild(el("dt", null, label)); dl.appendChild(el("dd", null, value)); }
  function renderCard() {
    if (!lastCard) return;
    var full = $("full").checked;
    var c = lastCard.card, id = c.identity, a = c.address;
    var dl = $("card-data");
    dl.textContent = "";
    row(dl, "Kaartlezer", lastCard.reader);
    if (full) {
      row(dl, "Naam", id.firstNames + " " + id.lastName);
      row(dl, "Rijksregisternr.", id.nationalNumber);
      row(dl, "Geboren", (id.dateOfBirthRaw || "") + " in " + id.placeOfBirth);
      row(dl, "Geslacht", id.gender);
      row(dl, "Nationaliteit", id.nationality);
      row(dl, "Adres", a.streetAndNumber + ", " + a.zipCode + " " + a.municipality);
      row(dl, "Kaartnummer", id.cardNumber);
    } else {
      row(dl, "Naam", maskWord(id.firstNames) + " " + maskWord(id.lastName));
      row(dl, "Rijksregisternr.", id.nationalNumber.slice(0, 6) + "-***-**");
      row(dl, "Geboortejaar", id.dateOfBirth ? id.dateOfBirth.year : "?");
      row(dl, "Adres", "***, " + a.zipCode + " " + a.municipality);
      row(dl, "Kaartnummer", "********" + id.cardNumber.slice(-4));
    }
    row(dl, "Geldig tot", id.validUntil);
    if (c.cardInfo) row(dl, "Applet", c.cardInfo.appletVersion);
    row(dl, "Foto", c.photo ? atob(c.photo.data).length + " bytes, hash klopt" : "niet gelezen");
    row(dl, "Leestijd", lastCard.ms + " ms");
    var img = $("photo");
    if (full && c.photo) { img.src = "data:" + c.photo.mimeType + ";base64," + c.photo.data; img.hidden = false; }
    else { img.removeAttribute("src"); img.hidden = true; }
    $("card").hidden = false;
  }
  $("full").addEventListener("change", renderCard);
  $("read").addEventListener("click", function () {
    var button = $("read");
    button.disabled = true;
    text($("read-status"), "Bezig met lezen…");
    var token = $("token").value;
    var start = performance.now();
    getJson("/v1/card", token ? { "x-dafke-eid-token": token } : {}).then(function (data) {
      lastCard = { reader: data.reader, card: data.card, ms: Math.round(performance.now() - start) };
      text($("read-status"), "Kaart gelezen.");
      renderCard();
    }).catch(function (err) {
      lastCard = null;
      $("card").hidden = true;
      text($("read-status"), "Mislukt (" + err.code + "): " + err.message);
    }).then(function () { button.disabled = false; loadLog(); });
  });

  // --- website testen ---
  $("check").addEventListener("click", function () {
    var origin = $("origin").value.trim().replace(/\/+$/, "");
    if (!origin) return;
    getJson("/v1/test/check-origin?origin=" + encodeURIComponent(origin)).then(function (data) {
      var p = $("origin-result");
      p.className = data.allowed ? "ok" : "err";
      var parts = [];
      parts.push(data.allowed ? "mag de kaart lezen" : "mag de kaart NIET lezen");
      parts.push(data.authAllowed ? "mag aanmelden met PIN" : "mag niet aanmelden");
      p.className = data.allowed || data.authAllowed ? "ok" : "err";
      text(p, origin + ": " + parts.join(", ") + ". Toegelaten om te lezen: " + data.origins.join(", ") + ".");
    }).catch(function (err) { text($("origin-result"), "Fout: " + err.message); });
  });

  // --- test aanmelden ---
  function derRead(b, o) {
    var tag = b[o], len = b[o + 1], off = o + 2;
    if (len & 0x80) { var n = len & 0x7f; len = 0; for (var i = 0; i < n; i++) len = len * 256 + b[off + i]; off += n; }
    return { tag: tag, start: o, content: off, end: off + len };
  }
  function derChildren(b, node) {
    var out = [], o = node.content;
    while (o < node.end) { var c = derRead(b, o); out.push(c); o = c.end; }
    return out;
  }
  function b64ToBytes(s) { var bin = atob(s), out = new Uint8Array(bin.length); for (var i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i); return out; }
  function bytesToB64(bytes) { var bin = ""; for (var i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]); return btoa(bin); }
  function concat(a, b) { var out = new Uint8Array(a.length + b.length); out.set(a); out.set(b, a.length); return out; }

  /** Controleert de handtekening in de browser met WebCrypto, zoals een server dat zou doen (zonder keten). */
  function verifyToken(token, origin, nonce) {
    var cert = b64ToBytes(token.unverifiedCertificate);
    var tbs = derChildren(cert, derRead(cert, 0))[0];
    var fields = derChildren(cert, tbs);
    var spki = fields[(fields[0].tag === 0xa0 ? 1 : 0) + 5];
    var spkiBytes = cert.slice(spki.start, spki.end);
    var ec = token.algorithm.indexOf("ES") === 0;
    var hash = token.algorithm === "ES384" ? "SHA-384" : token.algorithm === "ES512" ? "SHA-512" : "SHA-256";
    var curve = token.algorithm === "ES384" ? "P-384" : token.algorithm === "ES512" ? "P-521" : "P-256";
    var importAlg = ec ? { name: "ECDSA", namedCurve: curve } : { name: "RSASSA-PKCS1-v1_5", hash: hash };
    var verifyAlg = ec ? { name: "ECDSA", hash: hash } : { name: "RSASSA-PKCS1-v1_5" };
    var enc = new TextEncoder();
    return Promise.all([
      crypto.subtle.importKey("spki", spkiBytes, importAlg, false, ["verify"]),
      crypto.subtle.digest(hash, enc.encode(origin)),
      crypto.subtle.digest(hash, enc.encode(nonce)),
    ]).then(function (r) {
      var signed = concat(new Uint8Array(r[1]), new Uint8Array(r[2]));
      return crypto.subtle.verify(verifyAlg, r[0], b64ToBytes(token.signature), signed);
    });
  }

  $("auth").addEventListener("click", function () {
    var pinInput = $("pin");
    var pin = pinInput.value;
    pinInput.value = "";
    var status = $("auth-status");
    var dl = $("auth-data");
    dl.hidden = true;
    status.className = "";
    if (!/^[0-9]{4,12}$/.test(pin)) { status.className = "err"; text(status, "Een PIN heeft 4 tot 12 cijfers."); return; }
    var nonceBytes = new Uint8Array(32);
    crypto.getRandomValues(nonceBytes);
    var nonce = bytesToB64(nonceBytes);
    var button = $("auth");
    button.disabled = true;
    text(status, "Bezig met aanmelden…");
    var token = $("token").value;
    var headers = { "content-type": "application/json" };
    if (token) headers["x-dafke-eid-token"] = token;
    fetch("/v1/authenticate", { method: "POST", cache: "no-store", headers: headers, body: JSON.stringify({ nonce: nonce, pin: pin }) })
      .then(function (res) { return res.json().then(function (body) { if (!res.ok) throw body.error; return body; }); })
      .then(function (data) {
        var t = data.token;
        dl.textContent = "";
        row(dl, "Kaartlezer", data.reader);
        row(dl, "Formaat", t.format);
        row(dl, "Algoritme", t.algorithm);
        row(dl, "Handtekening", b64ToBytes(t.signature).length + " bytes");
        row(dl, "Certificaat", b64ToBytes(t.unverifiedCertificate).length + " bytes");
        dl.hidden = false;
        text(status, "Aanmelden gelukt. Handtekening controleren…");
        return verifyToken(t, location.origin, nonce).then(function (ok) {
          status.className = ok ? "ok" : "err";
          text(status, ok ? "Aanmelden gelukt — de handtekening klopt." : "Aanmelden gelukt, maar de handtekening klopt NIET.");
        });
      })
      .catch(function (err) {
        status.className = "err";
        text(status, "Mislukt (" + (err && err.code) + "): " + (err && err.message));
      })
      .then(function () { pin = ""; button.disabled = false; loadLog(); });
  });

  // --- diagnose ---
  $("diag").addEventListener("click", function () {
    var out = $("diag-output");
    out.hidden = false;
    text(out, "Bezig…");
    fetch("/v1/test/diag", { cache: "no-store" }).then(function (res) { return res.text(); }).then(function (t) {
      text(out, t);
      $("copy").disabled = false;
    });
  });
  $("copy").addEventListener("click", function () {
    var t = $("diag-output").textContent;
    navigator.clipboard.writeText(t).then(function () { text($("copy"), "Gekopieerd"); setTimeout(function () { text($("copy"), "Kopieer voor support"); }, 1500); });
  });

  // --- logboek ---
  function loadLog() {
    getJson("/v1/test/log").then(function (data) {
      var ol = $("log");
      ol.textContent = "";
      data.entries.slice().reverse().forEach(function (e) {
        var li = el("li", e.level === "error" ? "err" : e.level === "warn" ? "warn" : null, e.time.replace("T", " ").slice(0, 19) + "  " + e.message);
        ol.appendChild(li);
      });
    }).catch(function () {});
  }

  loadInfo();
  connectEvents();
  loadLog();
  setInterval(loadLog, 3000);
})();
