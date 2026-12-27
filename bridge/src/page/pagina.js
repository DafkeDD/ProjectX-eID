"use strict";
// Gedeeld door de pagina's van dit programma (toestellen en printers).
const $ = (id) => document.getElementById(id);
let token = "";

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

/** Knop met een zichtbare tekst en, voor wie de pagina hoort, een volledige naam. */
function button(text, label, onClick) {
  const node = element("button", "", text);
  node.type = "button";
  node.setAttribute("aria-label", label);
  node.addEventListener("click", onClick);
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

function setConnection(text, className) {
  $("connection").textContent = text;
  $("connection").className = className;
}

/** Vult de lijst van toegelaten websites. */
function originList(origins, onRemove) {
  $("no-origins").hidden = origins.length > 0;
  $("origins").replaceChildren(
    ...origins.map((origin) => {
      const item = element("li", "device");
      item.append(element("strong", "", origin), button("Verwijderen", `${origin} verwijderen`, () => onRemove(origin)));
      return item;
    }),
  );
}

/** Start de pagina met `load`, en vraagt eerst het token als het programma dat wil. */
function connect(load) {
  const start = async () => {
    try {
      await load();
      $("token-form").hidden = true;
    } catch (error) {
      setConnection(error.message, "err");
    }
  };
  $("token-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    token = $("token").value;
    await start();
  });
  api("info")
    .then((info) => {
      if (!info.tokenRequired) return start();
      $("token-form").hidden = false;
      setConnection("Dit programma vraagt een token.", "muted");
    })
    .catch((error) => setConnection(error.message, "err"));
}
