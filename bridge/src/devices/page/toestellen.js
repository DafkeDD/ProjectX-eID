"use strict";
const $ = (id) => document.getElementById(id);
const CONTROLS = ["NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "TAB", "LF", "VT", "FF", "CR", "SO", "SI", "DLE", "DC1", "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM", "SUB", "ESC", "FS", "GS", "RS", "US"];
const MAX_MESSAGES = 50;
const HEX_BYTES = 4096;

let devices = [];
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
  if (device.type === "folder") return `${device.path} (${device.extension ? `*.${device.extension}` : "alle bestanden"})`;
  const parity = { none: "geen pariteit", even: "even pariteit", odd: "oneven pariteit" }[device.parity];
  return `${device.port}, ${device.baud} baud, ${device.dataBits} databits, ${parity}, ${device.stopBits} stopbit${device.stopBits > 1 ? "s" : ""}`;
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
      remove.addEventListener("click", () => save(devices.filter((d) => d.name !== device.name)));
      const buttons = element("div", "row");
      buttons.append(edit, remove);
      item.append(info, buttons);
      return item;
    }),
  );
  const chosen = $("simulate-device").value;
  $("simulate-device").replaceChildren(...devices.map((d) => new Option(d.name, d.name, false, d.name === chosen)));
  $("simulate").disabled = devices.length === 0;
}

async function save(list) {
  $("form-error").textContent = "";
  $("save").disabled = true;
  try {
    showDevices(await api("devices", { devices: list }));
    return true;
  } catch (error) {
    $("form-error").textContent = error.message;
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
  if ($("type").value === "folder") return { name, type: "folder", path: $("path").value.trim(), extension: $("extension").value.trim() };
  return {
    name,
    type: "serial",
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

function showMessage(message) {
  const { size, hex } = toHex(message.data);
  const item = element("li", "message");
  const head = element("div");
  if (message.simulated) head.append(element("span", "badge warn", "nagebootst"));
  head.append(element("strong", "", message.device));
  head.append(element("span", "muted", ` ${new Date(message.receivedAt).toLocaleTimeString("nl-BE")}, ${size} bytes${message.file ? `, ${message.file}` : ""}`));
  const text = element("pre", "text");
  text.append(visible(message.text));
  const details = element("details");
  details.append(element("summary", "", "Hex"), element("pre", "hex", hex));
  item.append(head, text, details);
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
  if (await save(list)) resetForm();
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
