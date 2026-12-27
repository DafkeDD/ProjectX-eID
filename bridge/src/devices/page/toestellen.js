"use strict";
const $ = (id) => document.getElementById(id);
const CONTROLS = ["NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "TAB", "LF", "VT", "FF", "CR", "SO", "SI", "DLE", "DC1", "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM", "SUB", "ESC", "FS", "GS", "RS", "US"];
const MAX_MESSAGES = 50;
const HEX_BYTES = 4096;

/** Verzonnen meting van een Tonoref; het controlegetal komt er bij het invullen achter. */
const TONOREF_SAMPLE = [
  "<SOH>DRM<STX>IDNIDEK/TONOREF3<ETB>VD12.00<ETB>OL-05.25-00.751099<ETB>OR+01.00-00.501779<ETB>PD64????62<ETB>",
  "<SOH>DKM<STX> L07.9507.7117607.83<ETB>DL42.4543.7717643.11-01.32<ETB> R08.0107.8500507.93<ETB>DR42.1343.0000542.57-00.87<ETB>",
  "<SOH>DNT<STX> L02 14/1.9 14/1.9  AV14.0/1.87<ETB> R01 16/2.1  AV16.0/2.13<ETB><EOT>",
].join("");

let devices = [];
let origins = [];
/** Een antwoord kan later aankomen dan een nieuwere melding: alleen de nieuwste telt. */
let revision = -1;
/** Naam van het toestel dat je aan het wijzigen bent, of null bij toevoegen. */
let editing = null;
let token = "";
let events = null;

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

async function api(path, body) {
  const headers = token ? { Authorization: `Bearer ${token}` } : {};
  const options = body === undefined ? { headers } : { method: "POST", headers: { ...headers, "Content-Type": "application/json" }, body: JSON.stringify(body) };
  let response;
  try {
    response = await fetch(`/v1/test/${path}`, options);
  } catch {
    throw new Error("Het programma antwoordt niet. Draait het nog?");
  }
  const json = await response.json();
  if (!response.ok) throw new Error(json.error.message);
  return json;
}

// --- lijst van toestellen ---

function describe(device) {
  const model = device.model === "tonoref" ? "Nidek Tonoref, " : "";
  if (device.type === "folder") return `${model}${device.path} (${device.extension ? `*.${device.extension}` : "alle bestanden"})`;
  const parity = { none: "geen pariteit", even: "even pariteit", odd: "oneven pariteit" }[device.parity];
  return `${model}${device.port}, ${device.baud} baud, ${device.dataBits} databits, ${parity}, ${device.stopBits} stopbit${device.stopBits > 1 ? "s" : ""}`;
}

function showDevices(result) {
  if (result.revision < revision) return;
  revision = result.revision;
  devices = result.devices;
  $("not-saved").hidden = result.saved;
  $("no-devices").hidden = devices.length > 0;
  $("devices").replaceChildren(
    ...devices.map((device) => {
      const item = element("li", "device");
      const info = element("div");
      info.append(element("span", `badge ${device.connected ? "ok" : "warn"}`, device.connected ? "verbonden" : "niet verbonden"), element("strong", "", device.name));
      info.append(element("div", "muted", describe(device)));
      if (device.problem) info.append(element("div", "warn", device.problem));
      const edit = element("button", "", "Wijzigen");
      edit.type = "button";
      edit.setAttribute("aria-label", `${device.name} wijzigen`);
      edit.addEventListener("click", () => startEdit(device));
      const remove = element("button", "", "Verwijderen");
      remove.type = "button";
      remove.setAttribute("aria-label", `${device.name} verwijderen`);
      remove.addEventListener("click", () => save({ devices: devices.filter((d) => d.name !== device.name) }));
      const buttons = element("div", "row");
      if (device.type === "folder") {
        const show = element("button", "", "Bestanden");
        show.type = "button";
        show.setAttribute("aria-label", `Bestanden van ${device.name}`);
        show.addEventListener("click", () => openFiles(device));
        buttons.append(show);
      }
      buttons.append(edit, remove);
      item.append(info, buttons);
      return item;
    }),
  );
  showOrigins(result.origins);
  if (folder && !devices.some((d) => d.name === folder.name && d.path === folder.path)) closeFiles();
  const chosen = $("simulate-device").value;
  $("simulate-device").replaceChildren(...devices.map((d) => new Option(d.name, d.name, false, d.name === chosen)));
  $("simulate").disabled = devices.length === 0;
}

function showOrigins(list) {
  origins = list;
  $("no-origins").hidden = origins.length > 0;
  $("origins").replaceChildren(
    ...origins.map((origin) => {
      const item = element("li", "device");
      const remove = element("button", "", "Verwijderen");
      remove.type = "button";
      remove.setAttribute("aria-label", `${origin} verwijderen`);
      remove.addEventListener("click", () => save({ origins: origins.filter((o) => o !== origin) }, "origin-error"));
      item.append(element("strong", "", origin), remove);
      return item;
    }),
  );
}

/** Bewaart `{ devices }` of `{ origins }`; een fout verschijnt bij het formulier dat het vroeg. */
async function save(change, errorId = "form-error") {
  $(errorId).textContent = "";
  $("save").disabled = true;
  try {
    showDevices(await api("devices", change));
    return true;
  } catch (error) {
    $(errorId).textContent = error.message;
    return false;
  } finally {
    $("save").disabled = false;
  }
}

// --- toevoegen en wijzigen ---

function showType() {
  const folder = $("type").value === "folder";
  $("folder-fields").hidden = !folder;
  $("serial-fields").hidden = folder;
  $("path").required = folder;
  $("port").required = !folder;
  $("tonoref-help").hidden = $("model").value !== "tonoref";
}

function resetForm() {
  editing = null;
  $("device-form").reset();
  $("form-title").textContent = "Toestel toevoegen";
  $("save").textContent = "Toevoegen";
  $("cancel").hidden = true;
  $("form-error").textContent = "";
  showType();
}

function startEdit(device) {
  resetForm();
  editing = device.name;
  $("form-title").textContent = `${device.name} wijzigen`;
  $("save").textContent = "Bewaren";
  $("cancel").hidden = false;
  $("name").value = device.name;
  $("type").value = device.type;
  $("model").value = device.model ?? "";
  if (device.type === "folder") {
    $("path").value = device.path;
    $("extension").value = device.extension;
  } else {
    $("port").value = device.port;
    $("baud").value = device.baud;
    $("data-bits").value = device.dataBits;
    $("parity").value = device.parity;
    $("stop-bits").value = device.stopBits;
    $("ready").checked = device.ready;
  }
  showType();
  $("name").focus();
}

function formDevice() {
  const name = $("name").value.trim();
  if ($("type").value === "folder") return { name, type: "folder", model: $("model").value, path: $("path").value.trim(), extension: $("extension").value.trim() };
  return {
    name,
    type: "serial",
    model: $("model").value,
    port: $("port").value.trim(),
    baud: Number($("baud").value),
    dataBits: Number($("data-bits").value),
    parity: $("parity").value,
    stopBits: Number($("stop-bits").value),
    ready: $("ready").checked,
  };
}

async function loadPorts() {
  try {
    const { ports } = await api("devices/ports");
    $("ports").replaceChildren(...ports.map((p) => new Option(p.description, p.name)));
    $("ports-found").textContent = ports.length
      ? `Gevonden op deze pc: ${ports.map((p) => (p.description ? `${p.name} (${p.description})` : p.name)).join(", ")}`
      : "Geen COM-poorten gevonden op deze pc.";
  } catch {
    // De lijst is alleen een hulp; de naam kan je ook zelf invullen.
  }
}

// --- een map kiezen ---

/** Waar de verkenner staat; `parent` is null bij een schijf, en `path` ook bij de lijst van schijven. */
let place = { path: null, parent: null };

async function browse(path) {
  $("browser-error").textContent = "";
  try {
    place = await api(`devices/browse?path=${encodeURIComponent(path ?? "")}`);
  } catch (error) {
    $("browser-error").textContent = error.message;
    return;
  }
  $("browser-path").value = place.path ?? "";
  $("browser-up").disabled = place.path === null;
  $("browser-choose").disabled = place.path === null;
  $("browser-folders").replaceChildren(
    ...place.folders.map((sub) => {
      const item = element("li");
      const button = element("button", "folder", sub.name);
      button.type = "button";
      button.addEventListener("click", () => browse(sub.path));
      item.append(button);
      return item;
    }),
  );
  if (place.folders.length === 0) $("browser-folders").append(element("li", "muted", "Geen mappen hierin."));
  $("browser-folders").scrollTop = 0;
}

// --- bestanden in een map ---

/** De map waarvan de bestanden getoond worden, of null. */
let folder = null;
let files = [];

function closeFiles() {
  folder = null;
  $("files-panel").hidden = true;
  $("files").replaceChildren();
}

async function openFiles(device) {
  folder = device;
  $("files-title").textContent = `Bestanden van ${device.name}`;
  $("files-path").textContent = device.path;
  $("files-filter").replaceChildren();
  $("files").replaceChildren();
  $("files-panel").hidden = false;
  $("files-title").focus();
  await loadFiles();
}

async function loadFiles() {
  const asked = folder;
  $("files-error").textContent = "";
  let result;
  try {
    result = await api(`devices/files?device=${encodeURIComponent(asked.name)}`);
  } catch (error) {
    if (folder === asked) {
      $("files-error").textContent = error.message;
      $("files-info").textContent = "";
      $("files").replaceChildren();
    }
    return;
  }
  if (folder !== asked) return;
  files = result.files;
  const first = $("files-filter").options.length === 0;
  const chosen = first ? asked.extension : $("files-filter").value;
  const kinds = [...new Set([...files.map((f) => f.extension), chosen])].filter(Boolean).sort();
  $("files-filter").replaceChildren(new Option("alle bestanden", ""), ...kinds.map((kind) => new Option(`*.${kind}`, kind)));
  $("files-filter").value = chosen;
  $("files-info").textContent = result.total > files.length ? `Alleen de nieuwste ${files.length} van ${result.total} bestanden.` : "";
  showFiles();
}

function formatSize(bytes) {
  return bytes < 1024 ? `${bytes} bytes` : `${(bytes / 1024).toLocaleString("nl-BE", { maximumFractionDigits: 1 })} kB`;
}

function showFiles() {
  const kind = $("files-filter").value;
  const shown = files.filter((file) => !kind || file.extension === kind);
  $("files").replaceChildren(...shown.map(fileItem));
  if (shown.length === 0) $("files").append(element("li", "muted", "Geen bestanden."));
}

function fileItem(file) {
  const item = element("li", "file");
  const row = element("div", "device");
  const info = element("div");
  const modified = file.modified ? new Date(file.modified).toLocaleString("nl-BE") : "datum onbekend";
  info.append(element("strong", "", file.name), element("div", "muted", `${modified}, ${formatSize(file.size)}`));
  const content = element("div");
  const view = element("button", "", "Bekijken");
  view.type = "button";
  view.setAttribute("aria-label", `${file.name} bekijken`);
  view.setAttribute("aria-expanded", "false");
  view.addEventListener("click", async () => {
    if (content.children.length) {
      content.replaceChildren();
      view.setAttribute("aria-expanded", "false");
      return;
    }
    await fromFile(async (query) => {
      const result = await api(`devices/file?${query}`);
      content.replaceChildren(...readable(result));
      view.setAttribute("aria-expanded", "true");
    }, file);
  });
  const fetchIt = element("button", "", "Ophalen als meting");
  fetchIt.type = "button";
  fetchIt.setAttribute("aria-label", `${file.name} ophalen als meting`);
  fetchIt.addEventListener("click", () => fromFile(() => api("devices/fetch", { device: folder.name, file: file.name }), file));
  const buttons = element("div", "row");
  buttons.append(view, fetchIt);
  row.append(info, buttons);
  item.append(row, content);
  return item;
}

async function fromFile(work, file) {
  $("files-error").textContent = "";
  try {
    await work(`device=${encodeURIComponent(folder.name)}&file=${encodeURIComponent(file.name)}`);
  } catch (error) {
    $("files-error").textContent = error.message;
  }
}

// --- ontvangen ---

/** Tekst met zichtbare stuurtekens, bv. <STX>; nieuwe regels blijven nieuwe regels. */
function visible(text) {
  const out = document.createDocumentFragment();
  for (const part of text.split(/([\u0000-\u001f\u007f])/)) {
    const code = part.length === 1 ? part.charCodeAt(0) : 32;
    const isControl = code < 32 || code === 127;
    if (part) out.append(isControl ? element("span", "control", `<${CONTROLS[code] ?? "DEL"}>`) : part);
    if (part === "\n" || (part === "\r" && !text.includes("\n"))) out.append("\n");
  }
  return out;
}

function toHex(base64) {
  const bytes = atob(base64);
  const lines = [];
  for (let i = 0; i < Math.min(bytes.length, HEX_BYTES); i += 16) {
    lines.push(Array.from(bytes.slice(i, i + 16), (c) => c.charCodeAt(0).toString(16).padStart(2, "0")).join(" "));
  }
  if (bytes.length > HEX_BYTES) lines.push(`… (eerste ${HEX_BYTES} van ${bytes.length} bytes)`);
  return { size: bytes.length, hex: lines.join("\n") };
}

const signed = (value) => (value === null ? "–" : `${value > 0 ? "+" : ""}${value.toFixed(2)}`);
const plain = (value, digits) => (value === null ? "–" : value.toFixed(digits));

function meridian({ mm, diopter, axis }) {
  return `${plain(mm, 2)} mm / ${plain(diopter, 2)} D × ${plain(axis, 0)}°`;
}

/** De gelezen waarden per oog; een streepje = niet gemeten. */
function valuesTable({ right, left, pupilDistance }) {
  const rows = [
    ["Refractie", (eye) => eye.refraction && `${signed(eye.refraction.sphere)} ${signed(eye.refraction.cylinder)} × ${plain(eye.refraction.axis, 0)}°`],
    ["Keratometrie R1", (eye) => eye.keratometry && meridian(eye.keratometry.r1)],
    ["Keratometrie R2", (eye) => eye.keratometry && meridian(eye.keratometry.r2)],
    ["Oogdruk", (eye) => eye.pressure && `${plain(eye.pressure.mmHg, 1)} mmHg`],
  ];
  const table = element("table", "values");
  const addRow = (...cells) => {
    const row = element("tr");
    row.append(...cells);
    table.append(row);
  };
  addRow(element("td"), element("th", "", "Rechts"), element("th", "", "Links"));
  for (const [name, show] of rows) addRow(element("th", "", name), element("td", "", show(right) ?? "–"), element("td", "", show(left) ?? "–"));
  const distance = element("td", "", `ver ${plain(pupilDistance.far, 0)} mm, dichtbij ${plain(pupilDistance.near, 0)} mm`);
  distance.colSpan = 2;
  addRow(element("th", "", "Pupilafstand"), distance);
  return table;
}

/** Wat we van een meting tonen: waarom ze geweigerd is, de waarden als we het toestel kennen, en de tekst. */
function readable({ problem, measurement, text }) {
  const parts = [];
  if (problem) parts.push(element("p", "err", `Geweigerd: ${problem}.`));
  if (measurement) parts.push(valuesTable(measurement));
  const raw = element("pre", "text");
  raw.append(visible(text));
  return [...parts, raw];
}

function showMessage(message) {
  const { size, hex } = toHex(message.data);
  const item = element("li", "message");
  const head = element("div");
  if (message.simulated) head.append(element("span", "badge warn", "nagebootst"));
  head.append(element("strong", "", message.device));
  head.append(element("span", "muted", ` ${new Date(message.receivedAt).toLocaleTimeString("nl-BE")}, ${size} bytes${message.file ? `, ${message.file}` : ""}`));
  const details = element("details");
  details.append(element("summary", "", "Hex"), element("pre", "hex", hex));
  item.append(head, ...readable(message), details);
  $("messages").prepend(item);
  while ($("messages").children.length > MAX_MESSAGES) $("messages").lastChild.remove();
  $("no-messages").hidden = true;
}

function parseControls(text) {
  return text.replace(/<([A-Z0-9]{2,3})>/g, (all, name) => (CONTROLS.includes(name) ? String.fromCharCode(CONTROLS.indexOf(name)) : all));
}

function setConnection(text, className) {
  $("connection").textContent = text;
  $("connection").className = className;
}

function listen() {
  events?.close();
  events = new EventSource(`/v1/test/devices/events${token ? `?token=${encodeURIComponent(token)}` : ""}`);
  events.onopen = () => (revision = -1); // misschien een herstart programma
  events.addEventListener("devices", (event) => {
    setConnection("Verbonden met het programma.", "ok");
    showDevices(JSON.parse(event.data));
  });
  events.addEventListener("message", (event) => showMessage(JSON.parse(event.data)));
  events.onerror = () => setConnection("Geen verbinding met het programma. Opnieuw proberen…", "err");
}

// --- knoppen ---

$("type").addEventListener("change", showType);
$("model").addEventListener("change", showType);
$("browse").addEventListener("click", async () => {
  $("browser").showModal();
  await browse($("path").value.trim());
  // Het ingetikte pad bestaat niet (meer)? Begin dan bij de schijven, en laat de uitleg staan.
  if ($("browser-error").textContent) {
    const reason = $("browser-error").textContent;
    await browse("");
    $("browser-error").textContent = reason;
  }
});
$("browser-form").addEventListener("submit", (event) => {
  event.preventDefault();
  void browse($("browser-path").value);
});
$("browser-up").addEventListener("click", () => browse(place.parent));
$("browser-cancel").addEventListener("click", () => $("browser").close());
$("browser-choose").addEventListener("click", () => {
  $("path").value = place.path;
  $("browser").close();
});
$("files-close").addEventListener("click", closeFiles);
$("files-refresh").addEventListener("click", loadFiles);
$("files-filter").addEventListener("change", showFiles);
$("files-open").addEventListener("click", async () => {
  $("files-error").textContent = "";
  try {
    await api("devices/open", { device: folder.name });
  } catch (error) {
    $("files-error").textContent = error.message;
  }
});
$("sample").addEventListener("click", () => {
  const sum = Array.from(parseControls(TONOREF_SAMPLE)).reduce((total, c) => total + c.charCodeAt(0), 0);
  $("simulate-text").value = TONOREF_SAMPLE + (sum & 0xffff).toString(16).toUpperCase().padStart(4, "0");
});
$("origin-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  if (await save({ origins: [...origins, $("origin").value] }, "origin-error")) $("origin-form").reset();
});
$("cancel").addEventListener("click", resetForm);
$("port").addEventListener("focus", loadPorts);
$("clear").addEventListener("click", () => {
  $("messages").replaceChildren();
  $("no-messages").hidden = false;
});
$("device-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const device = formDevice();
  const list = editing === null ? [...devices, device] : devices.map((d) => (d.name === editing ? device : d));
  if (await save({ devices: list })) resetForm();
});
$("simulate-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  $("simulate-error").textContent = "";
  try {
    await api("devices/simulate", { device: $("simulate-device").value, text: parseControls($("simulate-text").value) });
  } catch (error) {
    $("simulate-error").textContent = error.message;
  }
});
$("token-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  token = $("token").value;
  await start();
});

async function start() {
  try {
    showDevices(await api("devices"));
  } catch (error) {
    setConnection(error.message, "err");
    return;
  }
  $("token-form").hidden = true;
  void loadPorts();
  listen();
}

resetForm();
api("info")
  .then((info) => {
    if (!info.tokenRequired) return start();
    $("token-form").hidden = false;
    setConnection("Dit programma vraagt een token.", "muted");
  })
  .catch((error) => setConnection(error.message, "err"));
