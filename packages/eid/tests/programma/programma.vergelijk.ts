/**
 * Het Rust-programma moet op dezelfde vragen hetzelfde antwoorden als het Node-programma. Beide
 * draaien hier echt, naast elkaar, met de virtuele lezer (--mock); elk antwoord wordt vergeleken.
 */
import { readFileSync, statSync } from "node:fs";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { eigenOmgeving, RUST_EXE, Server, voerUit, wachtTot, type Antwoord, type Programma } from "./hulp";

const LEZEN = "https://lezen.voorbeeld.be";
const AANMELDEN = "https://sso.voorbeeld.be";
const NONCE = "n".repeat(44);
const beide = ["node", "rust"] as const;

/** Wat mag verschillen: poort, tijden en de regel met platform en runtime. */
function gelijkmaken(text: string, port: number): string {
  return text
    .replaceAll(String(port), "POORT")
    .replace(/\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d+)?Z/g, "TIJD")
    .replace(/(Platform: \S+ \S+|"platform":"\S+ [^",]+), (Node v[\d.]+|Rust)/g, "$1, RUNTIME");
}

function vergelijkbaar(antwoord: Antwoord, port: number) {
  // Hoe de verbinding werkt (keep-alive, chunked) kiest de HTTP-bibliotheek; de rest moet gelijk zijn.
  const { date: _d, connection: _c, "keep-alive": _k, "transfer-encoding": _t, "content-length": _l, ...headers } = antwoord.headers;
  return { status: antwoord.status, headers, body: gelijkmaken(antwoord.body, port) };
}

async function startBeide(args: string[]) {
  const [node, rust] = await Promise.all(beide.map((p) => Server.start(p, args)));
  return { node, rust } as Record<Programma, Server>;
}

type Vraag = Parameters<Server["vraag"]>;

async function vergelijk(servers: Record<Programma, Server>, ...vraag: Vraag) {
  const [node, rust] = await Promise.all(beide.map(async (p) => vergelijkbaar(await servers[p].vraag(...vraag), servers[p].port)));
  expect(rust).toEqual(node);
  return node!;
}

const aanmelden = (body: unknown, headers: Record<string, string> = {}): Vraag => [
  "/v1/authenticate",
  { method: "POST", headers: { origin: AANMELDEN, "content-type": "application/json", ...headers }, body: typeof body === "string" ? body : JSON.stringify(body) },
];

describe("zelfde antwoorden als het Node-programma", () => {
  let servers: Record<Programma, Server>;
  beforeAll(async () => {
    servers = await startBeide(["--mock", "--origin", LEZEN, "--origin", "http://localhost:*", "--auth-origin", AANMELDEN]);
  });
  afterAll(() => Promise.all(Object.values(servers ?? {}).map((s) => s.stop())));

  const van = (origin: string, extra: Record<string, string> = {}) => ({ headers: { origin, ...extra } });
  const eigenPagina = { headers: { "sec-fetch-site": "same-origin" } };
  const gevallen: [string, number, ...Vraag][] = [
    ["status", 200, "/v1/status", van(LEZEN)],
    ["status zonder Origin", 200, "/v1/status"],
    ["status via localhost", 200, "/v1/status", { headers: { host: "LOCALHOST:{poort}" } }],
    ["lezers", 200, "/v1/readers", van("http://localhost:5173")],
    ["kaart", 200, "/v1/card", van(LEZEN)],
    ["kaart nog eens (onthouden)", 200, "/v1/card", van(LEZEN)],
    ["kaart zonder foto", 200, "/v1/card?photo=0", van(LEZEN)],
    ["kaart zonder foto (false)", 200, "/v1/card?photo=false", van(LEZEN)],
    ["kaart uit onbekende lezer", 409, "/v1/card?reader=Bestaat%20niet", van(LEZEN)],
    ["andere website", 403, "/v1/card", van("https://evil.be")],
    ["Origin null", 403, "/v1/status", van("null")],
    ["cross-site zonder Origin", 403, "/v1/status", { headers: { "sec-fetch-site": "cross-site" } }],
    ["same-site zonder Origin", 403, "/v1/status", { headers: { "sec-fetch-site": "same-site" } }],
    ["navigeren", 200, "/v1/status", { headers: { "sec-fetch-site": "none" } }],
    ["vreemde Host (DNS-rebinding)", 401, "/v1/status", { headers: { host: "evil.be:{poort}" } }],
    ["Host zonder poort", 401, "/v1/status", { headers: { host: "127.0.0.1" } }],
    ["preflight", 204, "/v1/card", { method: "OPTIONS", headers: { origin: LEZEN, "access-control-request-method": "GET" } }],
    ["preflight met Private Network Access", 204, "/v1/card", { method: "OPTIONS", headers: { origin: AANMELDEN, "access-control-request-private-network": "true" } }],
    ["preflight van andere website", 403, "/v1/card", { method: "OPTIONS", headers: { origin: "https://evil.be" } }],
    ["onbekend adres", 404, "/v1/bestaat-niet", van(LEZEN)],
    ["verkeerde methode", 404, "/v1/card", { method: "POST", headers: { origin: LEZEN } }],
    ["authenticate met GET", 404, "/v1/authenticate", van(AANMELDEN)],
    ["favicon", 204, "/favicon.ico"],
    ["testpagina", 200, "/"],
    ["testpagina met query", 200, "/?x=1"],
    ["testpagina css", 200, "/testpage.css"],
    ["testpagina js", 200, "/testpage.js"],
    ["test info", 200, "/v1/test/info", eigenPagina],
    ["test info van een website", 403, "/v1/test/info", van(LEZEN)],
    ["test info vanaf de eigen origin", 200, "/v1/test/info", van("http://127.0.0.1:{poort}")],
    ["website controleren", 200, `/v1/test/check-origin?origin=${encodeURIComponent(` ${LEZEN}/ `)}`, eigenPagina],
    ["website controleren met +", 200, "/v1/test/check-origin?origin=a+b%zz", eigenPagina],
    ["diagnose", 200, "/v1/test/diag", eigenPagina],
    ["onbekend testadres", 404, "/v1/test/iets", eigenPagina],
    ["aanmeldsite leest geen kaart", 403, "/v1/card", van(AANMELDEN)],
    ["aanmeldsite mag status", 200, "/v1/status", van(AANMELDEN)],
    ["aanmelden door leessite", 403, ...aanmelden({ pin: "1234", nonce: NONCE }, { origin: LEZEN })],
    ["aanmelden zonder JSON-type", 400, ...aanmelden({ pin: "1234", nonce: NONCE }, { "content-type": "text/plain" })],
    ["aanmelden met kapotte JSON", 400, ...aanmelden("{")],
    ["aanmelden met een lijst", 400, ...aanmelden("[]")],
    ["aanmelden te groot", 400, ...aanmelden({ pin: "1234", nonce: "n".repeat(5000) })],
    ["aanmelden zonder pin", 400, ...aanmelden({ nonce: NONCE })],
    ["aanmelden met letters als pin", 400, ...aanmelden({ pin: "12ab", nonce: NONCE })],
    ["aanmelden met korte nonce", 400, ...aanmelden({ pin: "1234", nonce: "kort" })],
    ["aanmelden zonder nonce", 400, ...aanmelden({ pin: "1234" })],
    ["aanmelden op onbekende lezer", 409, ...aanmelden({ pin: "1234", nonce: NONCE, reader: "X" })],
  ];
  it.each(gevallen)("%s (%i)", async (_naam, status, ...vraag) => {
    expect((await vergelijk(servers, ...vraag)).status).toBe(status);
  });

  it("aanmelden: foute PIN telt af, juiste PIN geeft een token, daarna blokkeert ze", async () => {
    const poging = (pin: string) => vergelijk(servers, ...aanmelden({ pin, nonce: NONCE }));
    expect(JSON.parse((await poging("0000")).body).error).toMatchObject({ code: "pin-incorrect", triesLeft: 2 });
    // De handtekening verschilt per keer (ECDSA); de rest van het token niet.
    const tokens = await Promise.all(beide.map(async (p) => JSON.parse((await servers[p].vraag(...aanmelden({ pin: "1234", nonce: NONCE }))).body)));
    for (const { token } of tokens) expect(Buffer.from(token.signature, "base64").length).toBe(96);
    const [node, rust] = tokens.map((t) => ({ ...t, token: { ...t.token, signature: "" } }));
    expect(rust).toEqual(node);
    for (const pin of ["1111", "1111", "1111"]) await poging(pin);
    expect(JSON.parse((await poging("1234")).body).error.code).toBe("pin-blocked");
  });

  it("gebeurtenissen beginnen met dezelfde status", async () => {
    const [node, rust] = await Promise.all(
      beide.map(async (p) => {
        const stream = await servers[p].luister({ origin: LEZEN });
        await wachtTot(() => stream.tekst().includes('"readers"') && stream.tekst().endsWith("\n\n"), "status");
        stream.stop();
        const { date: _d, connection: _c, "keep-alive": _k, "transfer-encoding": _t, ...headers } = stream.headers;
        return { headers, tekst: stream.tekst() };
      }),
    );
    expect(rust).toEqual(node);
    expect(node?.tekst).toContain("retry: 2000\n\nevent: status\ndata: ");
  });

  it("logt hetzelfde, zonder PIN, nonce of querystring", async () => {
    const [node, rust] = await Promise.all(
      beide.map(async (p) => {
        const { entries } = JSON.parse((await servers[p].vraag("/v1/test/log", eigenPagina)).body) as { entries: Record<string, string>[] };
        // Volgorde ligt vast: elke vraag wacht op het vorige antwoord. De duur van een aanvraag niet.
        return entries.map((e) => gelijkmaken(JSON.stringify(e), servers[p].port).replace(/\d+ ms/g, "DUUR"));
      }),
    );
    expect(rust).toEqual(node);
    expect(node?.join()).not.toMatch(/nnnnnnnn|1234|photo=/);
  });

  it("toont dezelfde startregels", async () => {
    expect(gelijkmaken(servers.rust.uitvoer, servers.rust.port)).toBe(gelijkmaken(servers.node.uitvoer, servers.node.port));
  });
});

describe("met token en zonder testpagina", () => {
  let servers: Record<Programma, Server>;
  beforeAll(async () => {
    servers = await startBeide(["--mock", "--origin", LEZEN, "--token", "geheim", "--no-testpage"]);
  });
  afterAll(() => Promise.all(Object.values(servers ?? {}).map((s) => s.stop())));
  const met = (headers: Record<string, string>) => ({ headers: { origin: LEZEN, ...headers } });
  it.each<[string, number, ...Vraag]>([
    ["zonder token", 401, "/v1/status", met({})],
    ["fout token", 401, "/v1/status", met({ authorization: "Bearer fout" })],
    ["Bearer", 200, "/v1/status", met({ authorization: "Bearer geheim" })],
    ["eigen header", 200, "/v1/card", met({ "x-dafke-eid-token": "geheim" })],
    ["token in de URL mag niet", 401, "/v1/status?token=geheim", met({})],
    ["events met fout token in de URL", 401, "/v1/events?token=x", met({})],
    ["testpagina staat uit", 404, "/"],
    ["testadressen ook", 404, "/v1/test/info", { headers: { "sec-fetch-site": "same-origin" } }],
  ])("%s (%i)", async (_naam, status, ...vraag) => {
    expect((await vergelijk(servers, ...vraag)).status).toBe(status);
  });
  it("de opdracht `test` ziet dat het programma draait", () => {
    for (const p of beide) {
      const { code, stderr } = voerUit(p, ["test", "--port", String(servers[p].port), "--token", "geheim", "--no-testpage"]);
      expect([code, stderr]).toEqual([1, "De testpagina staat uit (--no-testpage).\n"]);
    }
  });
});

describe("zelfde opdrachtregel", () => {
  const vergelijkUitvoer = (args: string[], env: Record<string, string> = {}) => {
    // Elk een eigen, lege thuismap; die mag in de uitvoer staan.
    const [node, rust] = beide.map((p) => {
      const omgeving = eigenOmgeving(env);
      const { code, stdout, stderr } = voerUit(p, args, omgeving);
      const schoon = (text: string) => gelijkmaken(text.replaceAll(omgeving.HOME ?? "", "THUIS"), -1);
      return { code, stdout: schoon(stdout), stderr: schoon(stderr) };
    });
    expect(rust).toEqual(node);
    return node!;
  };

  it.each<[number, string]>([
    [0, "--version"],
    [0, "-v"],
    [0, "--help"],
    [0, "readers --mock"],
    [0, "read --mock"],
    [0, "read --mock --full"],
    [0, "read --mock --json"],
    [0, "read --mock --json --no-photo"],
    [0, "read --mock --no-photo"],
    [2, "read --mock --reader X"],
    [0, "diag --mock"],
    [1, "--bestaat-niet"],
    [1, "vliegen"],
    [1, "read readers"],
    [1, "read --reader"],
    [1, "serve --port"],
    [1, "serve --port abc"],
    [1, "serve --port 70000"],
    [1, "serve --port --mock"],
    [2, "serve --mock --port 0 --origin *"],
    [2, "serve --mock --port 0 --origin https://a.be/pad"],
    [2, "serve --mock --config /bestaat/niet.json --origin niks"],
    [0, "config"],
    [1, "config --origin https://a.be"],
    [0, "config --add-origin https://a.be,https://b.be --add-auth-origin https://a.be"],
    [2, "config --add-origin *"],
    [1, "test --port 1"],
  ])("code %i: dafke-eid %s", (code, args) => {
    expect(vergelijkUitvoer(args.split(" ")).code).toBe(code);
  });

  // Niet op Windows: daar raakt dit het echte register en elk draaiend dafke-eid.exe (zie scripts/test-setup.ps1).
  it.runIf(process.platform === "linux")("uninstall", () => {
    expect(vergelijkUitvoer(["uninstall", "--keep-files"]).code).toBe(0);
    expect(vergelijkUitvoer(["uninstall"]).code).toBe(0);
  });

  it("instellingen uit de omgeving, ook foute", () => {
    vergelijkUitvoer(["test"], { DAFKE_EID_PORT: "2" });
    vergelijkUitvoer(["serve", "--mock"], { DAFKE_EID_PORT: "x" });
    vergelijkUitvoer(["test"], { DAFKE_EID_TESTPAGE: "misschien" });
  });

  it("poort al in gebruik", async () => {
    const server = await Server.start("rust", ["--mock"]);
    try {
      expect(vergelijkUitvoer(["serve", "--mock", "--port", String(server.port)]).stderr).toContain("al in gebruik");
    } finally {
      await server.stop();
    }
  });
});

describe("het Rust-programma zelf", () => {
  it("is kleiner dan 10 MB", () => {
    expect(statSync(RUST_EXE).size).toBeLessThan(10 * 1024 * 1024);
  });
  it.runIf(process.platform === "win32")("heeft geen Visual C++ Redistributable nodig", () => {
    expect(readFileSync(RUST_EXE).toString("latin1")).not.toMatch(/vcruntime\d+/i);
  });
  it.runIf(process.platform !== "win32")("stopt netjes op SIGTERM", async () => {
    const server = await Server.start("rust", ["--mock"]);
    expect(await server.stop()).toBe(0);
  });
});
