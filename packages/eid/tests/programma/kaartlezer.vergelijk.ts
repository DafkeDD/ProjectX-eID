/**
 * De echte PC/SC-koppeling van beide programma's, tegen een nagebootste PC/SC-bibliotheek met een
 * voorbeeldkaart (fixtures/fake-eid.c). Ook de commando's naar de kaart zelf worden vergeleken.
 * Alleen op Linux met gcc; met een echte lezer en kaart testen blijft handwerk.
 */
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { eigenOmgeving, Server, voerUit, wachtTot, type Programma } from "./hulp";

const SITE = "https://app.voorbeeld.be";
const beide = ["node", "rust"] as const;

describe.runIf(process.platform === "linux")("met een nagebootste kaartlezer", () => {
  const sample = JSON.parse(readFileSync("../../bridge/gedeeld/voorbeeldkaart.json", "utf8"));
  const lib = mkdtempSync(join(tmpdir(), "eid-pcsc-"));
  const dirs = {} as Record<Programma, string>;
  const kaart = (p: Programma, erin: boolean) => (erin ? writeFileSync(join(dirs[p], "kaart"), "") : rmSync(join(dirs[p], "kaart")));
  const env = (p: Programma) => eigenOmgeving({ LD_LIBRARY_PATH: lib, FAKE_EID_DIR: dirs[p] });
  const commandos = (p: Programma) => {
    const file = join(dirs[p], "apdu.log");
    const lines = readFileSync(file, "utf8").trim().split("\n");
    rmSync(file);
    return lines;
  };

  beforeAll(() => {
    execFileSync("gcc", ["-shared", "-fPIC", "-Wall", "-Werror", "-o", join(lib, "libpcsclite.so.1"), "tests/fixtures/fake-eid.c"]);
    for (const p of beide) {
      dirs[p] = mkdtempSync(join(tmpdir(), `eid-kaart-${p}-`));
      const files: Record<string, string> = { ...sample.bestanden, kaartgegevens: sample.kaartgegevens, handtekening: "5a".repeat(96) };
      for (const [name, hex] of Object.entries(files)) writeFileSync(join(dirs[p], name), Buffer.from(hex, "hex"));
      kaart(p, true);
    }
  });
  afterAll(() => [lib, ...Object.values(dirs)].forEach((dir) => rmSync(dir, { recursive: true, force: true })));

  it.each(["readers", "read --json", "read --full", "read --reader X", "diag"])("dafke-eid %s", (args) => {
    const [node, rust] = beide.map((p) => {
      const { code, stdout, stderr } = voerUit(p, args.split(" "), env(p));
      return { code, stderr, stdout: stdout.replace(/, (Node v[\d.]+|Rust)$/m, ""), commandos: args === "readers" || args.endsWith("X") ? [] : commandos(p) };
    });
    expect(rust).toEqual(node);
    expect(node?.stdout + node!.stderr).toContain(args.endsWith("X") ? "Fout (" : "Nep eID-lezer 00 00");
  });

  it("zonder kaart", () => {
    const [node, rust] = beide.map((p) => {
      kaart(p, false);
      const result = [voerUit(p, ["readers"], env(p)), voerUit(p, ["read"], env(p))];
      kaart(p, true);
      return result;
    });
    expect(rust).toEqual(node);
    expect(node?.[1]?.stderr).toContain("Fout (no-card)");
  });

  it("leest, meldt kaart uit en in, en meldt aan met PIN", async () => {
    const run = async (p: Programma) => {
      const server = await Server.start(p, ["--origin", SITE, "--auth-origin", SITE], env(p));
      try {
        const headers = { origin: SITE, "content-type": "application/json" };
        const stream = await server.luister({ origin: SITE });
        const out: unknown[] = [];
        const card = await server.vraag("/v1/card", { headers });
        out.push(JSON.parse(card.body), commandos(p));

        kaart(p, false);
        await wachtTot(() => stream.tekst().includes("event: card-removed"), `${p}: kaart eruit`);
        out.push(JSON.parse((await server.vraag("/v1/card", { headers })).body));
        kaart(p, true);
        await wachtTot(() => stream.tekst().includes("event: card-inserted"), `${p}: kaart erin`);

        const body = (pin: string) => JSON.stringify({ pin, nonce: "n".repeat(44) });
        for (const pin of ["0000", "1234", "9999", "9999", "9999", "1234"]) {
          const { status, body: text } = await server.vraag("/v1/authenticate", { method: "POST", headers, body: body(pin) });
          out.push([pin, status, JSON.parse(text), commandos(p)]);
        }
        stream.stop();
        out.push(stream.tekst());
        return out;
      } finally {
        await server.stop();
      }
    };
    const [node, rust] = await Promise.all(beide.map(run));
    expect(rust).toEqual(node);
    expect(node?.[0]).toEqual({ reader: "Nep eID-lezer 00 00", card: sample.verwacht });
    expect((node?.[4] as unknown[])[1]).toBe(200);
    expect((node?.[8] as { error: { code: string } }[])[2]?.error.code).toBe("pin-blocked");
  });
});
