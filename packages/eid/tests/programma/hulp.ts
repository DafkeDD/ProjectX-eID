/** Start het Node- en het Rust-programma met dezelfde opdrachtregel, om ze te vergelijken. */
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync } from "node:fs";
import { request, type IncomingHttpHeaders } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

export const RUST_EXE = resolve(process.env.DAFKE_EID_RUST ?? `../../bridge/target/release/dafke-eid${process.platform === "win32" ? ".exe" : ""}`);
export const PROGRAMMAS = { node: [process.execPath, resolve("dist/cli.js")], rust: [RUST_EXE] } as const;
export type Programma = keyof typeof PROGRAMMAS;

for (const file of [RUST_EXE, PROGRAMMAS.node[1]]) {
  if (!existsSync(file)) throw new Error(`${file} ontbreekt. Draai "npm run test:programma" in de hoofdmap: dat bouwt eerst beide programma's.`);
}

/** Omgeving met eigen, lege mappen: nooit de echte installatie van deze pc aanraken. */
export function eigenOmgeving(extra: Record<string, string> = {}): NodeJS.ProcessEnv {
  const home = mkdtempSync(join(tmpdir(), "eid-vergelijk-"));
  const env: NodeJS.ProcessEnv = { ...process.env, HOME: home, USERPROFILE: home, LOCALAPPDATA: home, APPDATA: home, ...extra };
  for (const name of Object.keys(env)) if (/^(DAFKE_EID_|XDG_)/.test(name) && !(name in extra)) delete env[name];
  return env;
}

export function voerUit(programma: Programma, args: string[], env = eigenOmgeving()) {
  const [command, ...first] = PROGRAMMAS[programma];
  const { status, stdout, stderr } = spawnSync(command, [...first, ...args], { env, encoding: "utf8", timeout: 20_000 });
  return { code: status, stdout, stderr };
}

export interface Antwoord {
  status: number;
  headers: IncomingHttpHeaders;
  body: string;
}

export class Server {
  uitvoer = "";
  port = 0;
  private constructor(private readonly process: ChildProcess) {}

  static async start(programma: Programma, args: string[], env = eigenOmgeving()): Promise<Server> {
    const [command, ...first] = PROGRAMMAS[programma];
    const child = spawn(command, [...first, "serve", "--port", "0", ...args], { env, stdio: ["ignore", "pipe", "pipe"] });
    const server = new Server(child);
    await new Promise<void>((ready, fail) => {
      const add = (chunk: Buffer) => {
        server.uitvoer += chunk.toString("utf8");
        const port = /luistert op http:\/\/127\.0\.0\.1:(\d+)/.exec(server.uitvoer)?.[1];
        if (port && server.uitvoer.includes("Ctrl+C")) {
          server.port = Number(port);
          ready();
        }
      };
      child.stdout?.on("data", add);
      child.stderr?.on("data", add);
      child.on("error", fail);
      child.on("exit", (code) => fail(new Error(`${programma} stopte met code ${code}: ${server.uitvoer}`)));
    });
    return server;
  }

  /** `{poort}` in headers wordt de poort van deze server. Zonder fetch: die staat Host en Origin niet toe. */
  vraag(path: string, { method = "GET", headers = {}, body }: { method?: string; headers?: Record<string, string>; body?: string } = {}): Promise<Antwoord> {
    const filled = Object.fromEntries(Object.entries(headers).map(([k, v]) => [k, v.replaceAll("{poort}", String(this.port))]));
    return new Promise((done, fail) => {
      const req = request({ host: "127.0.0.1", port: this.port, path, method, headers: filled, agent: false }, (res) => {
        const chunks: Buffer[] = [];
        res.on("data", (chunk: Buffer) => chunks.push(chunk));
        res.on("end", () => done({ status: res.statusCode ?? 0, headers: res.headers, body: Buffer.concat(chunks).toString("utf8") }));
        res.on("error", fail);
      });
      req.on("error", fail);
      req.end(body);
    });
  }

  /** Opent /v1/events en verzamelt wat binnenkomt. */
  luister(headers: Record<string, string>): Promise<{ headers: IncomingHttpHeaders; tekst: () => string; stop: () => void }> {
    return new Promise((done, fail) => {
      const req = request({ host: "127.0.0.1", port: this.port, path: "/v1/events", headers, agent: false }, (res) => {
        let text = "";
        res.on("data", (chunk: Buffer) => (text += chunk.toString("utf8")));
        res.on("error", () => {});
        done({ headers: res.headers, tekst: () => text, stop: () => req.destroy() });
      });
      req.on("error", fail);
      req.end();
    });
  }

  /** Vraagt het programma netjes te stoppen en geeft de exitcode. */
  stop(): Promise<number | null> {
    return new Promise((done) => {
      this.process.removeAllListeners("exit");
      if (this.process.exitCode !== null) return done(this.process.exitCode);
      this.process.on("exit", (code) => done(code));
      this.process.kill();
    });
  }
}

export async function wachtTot(check: () => boolean, wat: string): Promise<void> {
  for (let i = 0; i < 200; i++) {
    if (check()) return;
    await new Promise((r) => setTimeout(r, 25));
  }
  throw new Error(`Te lang gewacht op: ${wat}`);
}
