import { expect, test as base } from "@playwright/test";
import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const EXE = resolve(import.meta.dirname, `../target/release/dafke-eid${process.platform === "win32" ? ".exe" : ""}`);

/** Het echte programma met een virtuele kaartlezer en virtuele printers. */
export class Programma {
  url = "";
  private child: ChildProcess | undefined;
  constructor(
    readonly dir: string,
    private readonly extra: string[] = [],
  ) {}

  async start(): Promise<void> {
    if (!existsSync(EXE)) throw new Error(`${EXE} ontbreekt. Draai "npm run test:toestellen" in de hoofdmap.`);
    const args = ["serve", "--mock", "--port", "0", "--origin", "https://app.voorbeeld.be", "--config", join(this.dir, "config.json"), ...this.extra];
    // Een nagebootste `xdg-open` schrijft op wat er geopend wordt.
    const env = { ...process.env };
    if (process.platform === "linux") env["PATH"] = `${join(this.dir, "bin")}:${env["PATH"]}`;
    const child = spawn(EXE, args, { stdio: ["ignore", "pipe", "pipe"], env });
    this.child = child;
    this.url = await new Promise((done, fail) => {
      let text = "";
      child.stdout.on("data", (chunk: Buffer) => {
        text += chunk.toString("utf8");
        const url = /luistert op (\S+)/.exec(text)?.[1];
        if (url) done(url);
      });
      child.on("exit", () => fail(new Error(`Programma stopte: ${text}`)));
    });
  }
  async stop(): Promise<void> {
    const child = this.child;
    if (!child || child.exitCode !== null) return;
    await new Promise((done) => {
      child.on("exit", done);
      child.kill();
    });
  }
}

export const test = base.extend<{ programma: Programma }>({
  programma: async ({ page }, use) => {
    const programma = new Programma(mkdtempSync(join(tmpdir(), "dafke-eid-")));
    await programma.start();
    const fouten: string[] = [];
    page.on("pageerror", (error) => fouten.push(String(error)));
    await use(programma);
    await programma.stop();
    rmSync(programma.dir, { recursive: true, force: true });
    expect(fouten).toEqual([]);
  },
});
