"use strict";
const DRIVER_CHOICE = "printerinstelling";

let kinds = [];
let origins = [];
let installed = [];
/** Naam van het soort dat je aan het wijzigen bent, of null bij toevoegen. */
let editing = null;
/** Lades en papier van de gekozen printer, op nummer. Al gevraagd = onthouden. */
const optionsOf = new Map();

function describe(kind) {
  const what = {
    document: "Document (PDF)",
    label: `Etiket van ${kind.width} x ${kind.height} mm`,
    ticket: `Ticket van ${kind.width} mm breed`,
  }[kind.type];
  const options = optionsOf.get(kind.printer);
  const parts = [what, kind.printer];
  if (kind.tray !== null) parts.push(options?.trays.find((t) => t.id === kind.tray)?.name ?? `lade ${kind.tray}`);
  if (kind.paper !== null) parts.push(options?.papers.find((p) => p.id === kind.paper)?.name ?? `papier ${kind.paper}`);
  const duplex = { off: "enkelzijdig", long: "dubbelzijdig, lange kant", short: "dubbelzijdig, korte kant" }[kind.duplex];
  if (duplex) parts.push(duplex);
  return parts.join(", ");
}

/** Vraagt de lades en het papier van een printer; een printer die weg is, heeft er geen. */
async function loadOptions(printer) {
  if (!printer || optionsOf.has(printer)) return;
  try {
    optionsOf.set(printer, await api(`printers/options?printer=${encodeURIComponent(printer)}`));
  } catch {
    // Bij het afdrukken komt de uitleg; hier blijven de nummers staan.
  }
}

async function show(result) {
  ({ kinds, origins } = result);
  await Promise.all([...new Set(kinds.map((k) => k.printer))].map(loadOptions));
  $("not-saved").hidden = result.saved;
  $("no-kinds").hidden = kinds.length > 0;
  $("kinds").replaceChildren(
    ...kinds.map((kind) => {
      const item = element("li", "device");
      const info = element("div");
      info.append(element("strong", "", kind.name), element("div", "muted", describe(kind)));
      if (!installed.some((p) => p.name === kind.printer)) info.append(element("div", "warn", "Deze printer staat niet meer op deze pc."));
      const buttons = element("div", "row");
      buttons.append(
        button("Test afdrukken", `Test van ${kind.name} afdrukken`, (event) => printTest(kind, event.currentTarget)),
        button("Wijzigen", `${kind.name} wijzigen`, () => startEdit(kind)),
        button("Verwijderen", `${kind.name} verwijderen`, () => save({ kinds: kinds.filter((k) => k !== kind) })),
      );
      item.append(info, buttons);
      return item;
    }),
  );
  originList(origins, (origin) => save({ origins: origins.filter((o) => o !== origin) }, "origin-error"));
}

/** Bewaart `{ kinds }` of `{ origins }`; een fout verschijnt bij het formulier dat het vroeg. */
async function save(change, errorId = "form-error") {
  $(errorId).textContent = "";
  $("save").disabled = true;
  try {
    await show(await api("printers", change));
    return true;
  } catch (error) {
    $(errorId).textContent = error.message;
    return false;
  } finally {
    $("save").disabled = false;
  }
}

async function printTest(kind, clicked) {
  clicked.disabled = true;
  $("test-result").className = "muted";
  $("test-result").textContent = `${kind.name} afdrukken…`;
  try {
    await api("printers/print", { kind: kind.name });
    $("test-result").className = "ok";
    $("test-result").textContent = `Test van ${kind.name} naar de printer gestuurd.`;
  } catch (error) {
    $("test-result").className = "err";
    $("test-result").textContent = error.message;
  } finally {
    clicked.disabled = false;
  }
}

// --- toevoegen en wijzigen ---

function showType() {
  const type = $("type").value;
  $("duplex-field").hidden = type !== "document";
  $("width-field").hidden = type === "document";
  $("height-field").hidden = type !== "label";
  $("ticket-help").hidden = type !== "ticket";
  $("width").required = type !== "document";
  $("height").required = type === "label";
}

function fillPrinters(chosen) {
  const names = installed.map((p) => p.name);
  const missing = chosen && !names.includes(chosen) ? [new Option(`${chosen} (niet gevonden)`, chosen)] : [];
  $("printer").replaceChildren(...installed.map((p) => new Option(p.default ? `${p.name} (standaard)` : p.name, p.name)), ...missing);
  $("printer").value = chosen ?? installed.find((p) => p.default)?.name ?? names[0] ?? "";
}

/** Vult lades en papier voor de gekozen printer, met de bewaarde keuze als die er is. */
async function showOptions({ tray = null, paper = null, duplex = "" } = {}) {
  const printer = $("printer").value;
  await loadOptions(printer);
  if ($("printer").value !== printer) return;
  const options = optionsOf.get(printer) ?? { trays: [], papers: [], duplex: true };
  const fill = (id, choices, chosen, word) => {
    const list = chosen === null || choices.some((c) => c.id === chosen) ? choices : [...choices, { id: chosen, name: `${word} ${chosen}` }];
    $(id).replaceChildren(new Option(DRIVER_CHOICE, ""), ...list.map((c) => new Option(c.name, c.id)));
    $(id).value = chosen ?? "";
  };
  fill("tray", options.trays, tray, "lade");
  fill("paper", options.papers, paper, "papier");
  for (const option of $("duplex").options) option.disabled = !options.duplex && ["long", "short"].includes(option.value);
  $("duplex").value = duplex;
}

async function resetForm() {
  editing = null;
  $("kind-form").reset();
  $("form-title").textContent = "Soort document toevoegen";
  $("save").textContent = "Toevoegen";
  $("cancel").hidden = true;
  $("form-error").textContent = "";
  fillPrinters();
  showType();
  await showOptions();
}

async function startEdit(kind) {
  $("form-error").textContent = "";
  editing = kind.name;
  $("form-title").textContent = `${kind.name} wijzigen`;
  $("save").textContent = "Bewaren";
  $("cancel").hidden = false;
  $("name").value = kind.name;
  $("type").value = kind.type;
  $("width").value = kind.width ?? "";
  $("height").value = kind.height ?? "";
  fillPrinters(kind.printer);
  showType();
  $("name").focus();
  await showOptions(kind);
}

function formKind() {
  const type = $("type").value;
  const number = (id) => ($(id).value === "" ? null : Number($(id).value));
  const kind = { name: $("name").value.trim(), type, printer: $("printer").value, tray: number("tray"), paper: number("paper") };
  if (type === "document") return { ...kind, duplex: $("duplex").value };
  return type === "label" ? { ...kind, width: number("width"), height: number("height") } : { ...kind, width: number("width") };
}

$("type").addEventListener("change", showType);
$("printer").addEventListener("change", () => showOptions());
$("cancel").addEventListener("click", resetForm);
$("kind-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const kind = formKind();
  const list = editing === null ? [...kinds, kind] : kinds.map((k) => (k.name === editing ? kind : k));
  if (await save({ kinds: list })) await resetForm();
});
$("origin-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  if (await save({ origins: [...origins, $("origin").value] }, "origin-error")) $("origin-form").reset();
});

connect(async () => {
  ({ printers: installed } = await api("printers/installed"));
  await show(await api("printers"));
  await resetForm();
  setConnection(installed.length ? "Verbonden met het programma." : "Geen printers gevonden op deze pc.", installed.length ? "ok" : "warn");
});
