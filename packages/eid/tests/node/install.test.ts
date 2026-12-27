import { existsSync, mkdtempSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import {
  defaultInstallDeps,
  configureInstalled,
  install,
  installPaths,
  mergeInstallConfig,
  unionOrigins,
  linuxUnit,
  macLaunchAgent,
  macWebloc,
  restartInstalled,
  RUN_KEY,
  SETUP_UNINSTALLER,
  UNINSTALL_KEY,
  uninstall,
  windowsLauncher,
  windowsUrlShortcut,
  type InstallDeps,
} from "../../src/node/install";

const config = (files: Map<string, string>, path: string) => JSON.parse(files.get(path) ?? "null");

/** Neppe omgeving: echte bestanden in een tijdelijke map, commando's worden alleen opgeschreven. */
function fakeDeps(platform: NodeJS.Platform, options: { running?: boolean; failRun?: string } = {}) {
  const root = mkdtempSync(join(tmpdir(), `install-${platform}-`));
  const source = join(root, "download", platform === "win32" ? "dafke-eid-windows-x64.exe" : "dafke-eid-macos-arm64");
  const files = new Map<string, string>();
  const runs: string[] = [];
  const spawned: string[] = [];
  const env: NodeJS.ProcessEnv =
    platform === "win32" ? { LOCALAPPDATA: join(root, "Local"), APPDATA: join(root, "Roaming") } : { HOME: join(root, "home") };
  const deps: InstallDeps = {
    platform,
    env,
    home: join(root, "home"),
    uid: 501,
    pid: 4242,
    execPath: source,
    fs: {
      exists: (p) => files.has(p),
      readFile: (p) => files.get(p),
      mkdir: () => {},
      copyFile: (from, to) => files.set(to, `kopie van ${from}`),
      writeFile: (p, c) => files.set(p, c),
      chmod: () => {},
      rm: (p) => {
        for (const key of [...files.keys()]) if (key === p || key.startsWith(p)) files.delete(key);
      },
    },
    run: async (command, args) => {
      const line = [command, ...args].join(" ");
      runs.push(line);
      return options.failRun && line.includes(options.failRun) ? 1 : 0;
    },
    spawnDetached: (command, args) => spawned.push([command, ...args].join(" ")),
    isRunning: async () => options.running ?? true,
    sleep: async () => {},
  };
  return { deps, files, runs, spawned, root };
}

describe("installeren op Windows", () => {
  it("kopieert het programma, schrijft starter + snelkoppeling + config en registreert autostart en Apps", async () => {
    const { deps, files, runs, spawned } = fakeDeps("win32");
    const result = await install({ config: { origins: ["https://app.voorbeeld.be"] } }, deps);
    const paths = installPaths(deps);
    expect(paths.dir.endsWith("Local\\DafkeDD\\eid")).toBe(true);
    expect(result).toMatchObject({ url: "http://127.0.0.1:47820/", running: true, upgraded: false });
    expect(files.get(paths.exe)).toContain("dafke-eid-windows-x64.exe");
    expect(files.get(paths.autostart)).toBe(windowsLauncher(paths.exe));
    expect(files.get(paths.shortcut)).toBe(windowsUrlShortcut("http://127.0.0.1:47820/"));
    expect(paths.shortcut).toContain("Start Menu\\Programs\\DafkeDD eID testen.url");
    expect(config(files, paths.config)).toEqual({ origins: ["https://app.voorbeeld.be"] });
    expect(runs[0]).toContain("taskkill /F /FI IMAGENAME eq dafke-eid.exe /FI PID ne 4242");
    expect(runs).toContainEqual(expect.stringContaining(`reg add ${RUN_KEY} /v DafkeDD eID /t REG_SZ /d wscript.exe //E:jscript //B "${paths.autostart}"`));
    expect(runs).toContainEqual(expect.stringContaining(`reg add ${UNINSTALL_KEY} /v UninstallString /t REG_SZ /d "${paths.exe}" uninstall`));
    expect(spawned).toEqual([`wscript.exe //E:jscript //B ${paths.autostart}`]);
  });

  it("behoudt bij een update de bestaande instellingen en voegt ingebakken websites toe; opgegeven lijsten vervangen", async () => {
    const { deps, files } = fakeDeps("win32");
    await install({ config: { origins: ["https://a.be"], port: 48000 } }, deps);
    const update = await install({ embedded: { origins: ["https://ingebakken.be"], port: 1234 } }, deps);
    expect(update.upgraded).toBe(true);
    expect(update.url).toBe("http://127.0.0.1:48000/");
    expect(config(files, installPaths(deps).config)).toEqual({ origins: ["https://a.be", "https://ingebakken.be"], port: 48000 });
    await install({ config: { origins: ["https://b.be"] } }, deps);
    expect(config(files, installPaths(deps).config)).toEqual({ origins: ["https://b.be"], port: 48000 });
  });

  it("een nieuwe versie met extra 'aanmelden'-websites werkt meteen, ook met een oude config.json", async () => {
    // Zo liep het mis: de oude installatie had alleen localhost:3000 in authOrigins, de nieuwe setup
    // bakte Pasport (localhost:4000) in, maar de oude config.json won en aanmelden gaf auth-not-allowed.
    const { deps, files } = fakeDeps("win32");
    await install({ embedded: { authOrigins: ["http://localhost:3000"] } }, deps);
    await install({ embedded: { origins: ["http://localhost:4000"], authOrigins: ["http://localhost:3000", "http://localhost:4000", "https://pasport.dafkedd.be"] } }, deps);
    expect(config(files, installPaths(deps).config)).toEqual({
      origins: ["http://localhost:4000"],
      authOrigins: ["http://localhost:3000", "http://localhost:4000", "https://pasport.dafkedd.be"],
    });
  });

  it("mergeInstallConfig: lijsten samenvoegen zonder dubbels, opgegeven lijst vervangt", () => {
    expect(unionOrigins(["https://a.be", "https://B.be/"], ["https://b.be", "https://c.be"])).toEqual(["https://a.be", "https://B.be/", "https://c.be"]);
    expect(mergeInstallConfig({ authOrigins: ["https://x.be"] }, { authOrigins: ["https://y.be"] }, { authOrigins: ["https://z.be"] })).toEqual({ authOrigins: ["https://z.be"] });
    expect(mergeInstallConfig(undefined, { token: "t" }, undefined)).toEqual({ token: "t" });
  });

  it("gebruikt ingebakken instellingen bij een eerste installatie", async () => {
    const { deps, files } = fakeDeps("win32");
    await install({ embedded: { origins: ["https://ingebakken.be"], token: "t" } }, deps);
    expect(config(files, installPaths(deps).config)).toEqual({ origins: ["https://ingebakken.be"], token: "t" });
  });

  it("meldt als de autostart niet geregistreerd kan worden", async () => {
    const { deps } = fakeDeps("win32", { failRun: "CurrentVersion\\Run" });
    await expect(install({}, deps)).rejects.toThrow(/Autostart registreren mislukt/);
  });

  it("meldt running: false als de bridge niet antwoordt", async () => {
    const { deps } = fakeDeps("win32", { running: false });
    expect((await install({}, deps)).running).toBe(false);
  });

  it("verwijdert alles; draait het programma vanuit de map, dan later", async () => {
    const { deps, files, runs, spawned } = fakeDeps("win32");
    await install({}, deps);
    const paths = installPaths(deps);
    const result = await uninstall({}, { ...deps, execPath: paths.exe });
    expect(result.deferred).toBe(true);
    expect(runs).toContainEqual(`reg delete ${RUN_KEY} /v DafkeDD eID /f`);
    expect(runs).toContainEqual(`reg delete ${UNINSTALL_KEY} /f`);
    expect(files.has(paths.shortcut)).toBe(false);
    expect(spawned.at(-1)).toContain(`rmdir /s /q "${paths.dir}"`);
  });
});

describe("Windows-setup (Inno Setup)", () => {
  it("install --from-setup schrijft geen eigen Apps-vermelding en ruimt een oude op", async () => {
    const { deps, files, runs, spawned } = fakeDeps("win32");
    const paths = installPaths(deps);
    const result = await install({ fromSetup: true }, { ...deps, execPath: paths.exe });
    expect(result.fromSetup).toBe(true);
    expect(runs.some((r) => r.startsWith(`reg add ${UNINSTALL_KEY}`))).toBe(false);
    expect(runs).toContainEqual(`reg delete ${UNINSTALL_KEY} /f`);
    // Autostart, snelkoppeling en config doet het programma wel zelf.
    expect(runs).toContainEqual(expect.stringContaining(`reg add ${RUN_KEY}`));
    expect(files.has(paths.shortcut)).toBe(true);
    expect(files.has(paths.config)).toBe(true);
    expect(spawned).toEqual([`wscript.exe //E:jscript //B ${paths.autostart}`]);
  });

  it("herkent een setup-installatie aan unins000.exe, ook bij het losse programma", async () => {
    const { deps, files, runs } = fakeDeps("win32");
    const paths = installPaths(deps);
    files.set(`${paths.dir}\\${SETUP_UNINSTALLER}`, "inno");
    const result = await install({}, deps);
    expect(result.fromSetup).toBe(true);
    expect(runs.some((r) => r.startsWith(`reg add ${UNINSTALL_KEY}`))).toBe(false);
  });

  it("uninstall --keep-files laat de bestanden staan (de setup verwijdert ze)", async () => {
    const { deps, files, runs, spawned } = fakeDeps("win32");
    await install({}, deps);
    const paths = installPaths(deps);
    files.set(`${paths.dir}\\${SETUP_UNINSTALLER}`, "inno");
    spawned.length = 0;
    const result = await uninstall({ keepFiles: true }, { ...deps, execPath: paths.exe });
    expect(result).toMatchObject({ deferred: false, viaSetup: false });
    expect(runs).toContainEqual(`reg delete ${RUN_KEY} /v DafkeDD eID /f`);
    expect(files.has(paths.shortcut)).toBe(false);
    expect(files.has(paths.autostart)).toBe(false);
    expect(files.has(paths.exe)).toBe(true);
    expect(files.has(paths.config)).toBe(true);
    expect(spawned).toEqual([]);
  });

  it("uninstall zonder --keep-files geeft door aan het verwijderprogramma van de setup", async () => {
    const { deps, files, runs, spawned } = fakeDeps("win32");
    await install({}, deps);
    const paths = installPaths(deps);
    files.set(`${paths.dir}\\${SETUP_UNINSTALLER}`, "inno");
    runs.length = 0;
    spawned.length = 0;
    const result = await uninstall({}, deps);
    expect(result.viaSetup).toBe(true);
    expect(spawned).toEqual([`${paths.dir}\\${SETUP_UNINSTALLER} /VERYSILENT /SUPPRESSMSGBOXES /NORESTART`]);
    expect(runs).toEqual([]);
    expect(files.has(paths.exe)).toBe(true);
  });
});

describe("installeren op macOS", () => {
  it("schrijft LaunchAgent en webloc en laadt de agent", async () => {
    const { deps, files, runs } = fakeDeps("darwin");
    await install({}, deps);
    const paths = installPaths(deps);
    expect(paths.dir.endsWith("/Library/Application Support/DafkeDD/eid")).toBe(true);
    expect(files.get(paths.autostart)).toBe(macLaunchAgent(paths.exe));
    expect(files.get(paths.autostart)).toContain("<string>serve</string>");
    expect(files.get(paths.shortcut)).toBe(macWebloc("http://127.0.0.1:47820/"));
    expect(runs).toEqual([
      "launchctl bootout gui/501/be.dafkedd.eid",
      `xattr -d com.apple.quarantine ${paths.exe}`,
      `launchctl bootstrap gui/501 ${paths.autostart}`,
    ]);
  });

  it("verwijdert agent, snelkoppeling en map", async () => {
    const { deps, files } = fakeDeps("darwin");
    await install({}, deps);
    const paths = installPaths(deps);
    await uninstall({}, deps);
    expect(files.has(paths.autostart)).toBe(false);
    expect(files.has(paths.shortcut)).toBe(false);
    expect(files.has(paths.exe)).toBe(false);
  });

  it("escapet XML in paden", () => {
    expect(macLaunchAgent("/Users/a&b/x")).toContain("/Users/a&amp;b/x");
  });
});

describe("installeren op Linux", () => {
  it("schrijft een systemd-gebruikersdienst en start die", async () => {
    const { deps, files, runs } = fakeDeps("linux");
    await install({}, deps);
    const paths = installPaths(deps);
    expect(files.get(paths.autostart)).toBe(linuxUnit(paths.exe));
    expect(runs).toContain("systemctl --user enable --now dafkedd-eid.service");
    expect(files.get(paths.shortcut)).toContain("URL=http://127.0.0.1:47820/");
  });
});

describe("JScript-starter", () => {
  it("start het programma verborgen en escapet het pad correct", () => {
    const exe = 'C:\\Users\\Jan "X"\\dafke-eid.exe';
    const script = windowsLauncher(exe);
    expect(script).toContain(`shell.Run(${JSON.stringify(`"${exe}" serve`)}, 0, false);`);
    expect(script).not.toContain("\n\n");
  });

  it("schrijft niets buiten de neppe omgeving", async () => {
    const { deps } = fakeDeps("win32");
    await install({}, deps);
    expect(existsSync(installPaths(deps).config)).toBe(false);
  });
});

describe("instellingen aanpassen (dafke-eid config)", () => {
  const start = (deps: InstallDeps, files: Map<string, string>, content: object) => {
    const paths = installPaths(deps);
    files.set(paths.exe, "programma");
    files.set(paths.config, JSON.stringify(content));
    return paths;
  };

  it("toont de instellingen zonder iets te schrijven of te herstarten", async () => {
    const { deps, files, runs, spawned } = fakeDeps("win32");
    const paths = start(deps, files, { origins: ["https://a.be"], port: 48000 });
    const result = await configureInstalled({}, { authOrigins: ["https://ingebakken.be"] }, deps);
    expect(result).toMatchObject({ installed: true, changed: false, restarted: false, running: true });
    expect(result.effective.origins).toEqual(["https://a.be"]);
    expect(result.effective.authOrigins).toEqual(["https://ingebakken.be"]);
    expect(result.effective.port).toBe(48000);
    expect(files.get(paths.config)).toBe(JSON.stringify({ origins: ["https://a.be"], port: 48000 }));
    expect(runs).toEqual([]);
    expect(spawned).toEqual([]);
  });

  it("voegt een website toe, laat de rest staan en herstart op Windows", async () => {
    const { deps, files, runs, spawned } = fakeDeps("win32");
    const paths = start(deps, files, { origins: ["https://a.be"], authOrigins: ["http://localhost:3000"], port: 48000 });
    const result = await configureInstalled({ addAuthOrigins: ["http://localhost:4000", "http://LOCALHOST:3000"] }, {}, deps);
    expect(config(files, paths.config)).toEqual({
      origins: ["https://a.be"],
      authOrigins: ["http://localhost:3000", "http://localhost:4000"],
      port: 48000,
    });
    expect(result).toMatchObject({ changed: true, restarted: true, running: true });
    expect(runs.some((r) => r.startsWith("taskkill"))).toBe(true);
    expect(spawned).toEqual([`wscript.exe //E:jscript //B ${paths.autostart}`]);
  });

  it("neemt ingebakken websites mee als config.json ze nog niet had", async () => {
    const { deps, files } = fakeDeps("win32");
    const paths = start(deps, files, {});
    await configureInstalled({ removeOrigins: ["https://b.be"] }, { origins: ["https://a.be", "https://b.be"] }, deps);
    expect(config(files, paths.config).origins).toEqual(["https://a.be"]);
  });

  it("haalt een website weg, ongeacht hoofdletters of slash", async () => {
    const { deps, files } = fakeDeps("darwin");
    const paths = start(deps, files, { origins: ["https://a.be", "https://b.be"], authOrigins: ["https://b.be"] });
    await configureInstalled({ removeOrigins: ["HTTPS://B.BE/"], removeAuthOrigins: ["https://b.be"] }, {}, deps);
    expect(config(files, paths.config)).toEqual({ origins: ["https://a.be"], authOrigins: [] });
  });

  it("herstart via launchctl op macOS en systemctl op Linux, en zet config.json op 0600", async () => {
    for (const [platform, expected] of [
      ["darwin", "launchctl kickstart -k gui/501/"],
      ["linux", "systemctl --user restart"],
    ] as const) {
      const { deps, files, runs } = fakeDeps(platform);
      const chmods: string[] = [];
      deps.fs.chmod = (p, mode) => chmods.push(`${p} ${mode.toString(8)}`);
      const paths = start(deps, files, { origins: ["https://a.be"] });
      await configureInstalled({ addOrigins: ["https://b.be"] }, {}, deps);
      expect(runs.some((r) => r.startsWith(expected))).toBe(true);
      expect(chmods).toEqual([`${paths.config} 600`]);
    }
  });

  it("herstart niet als het programma niet geïnstalleerd is", async () => {
    const { deps, files, runs, spawned } = fakeDeps("win32", { running: false });
    const paths = installPaths(deps);
    const result = await configureInstalled({ addOrigins: ["https://b.be"] }, { origins: ["https://a.be"] }, deps);
    expect(result).toMatchObject({ installed: false, changed: true, restarted: false, running: false });
    expect(config(files, paths.config).origins).toEqual(["https://a.be", "https://b.be"]);
    expect(runs).toEqual([]);
    expect(spawned).toEqual([]);
  });

  it("weigert een ongeldig patroon of een lege lijst om te lezen", async () => {
    const { deps, files } = fakeDeps("win32");
    const paths = start(deps, files, { origins: ["https://a.be"] });
    await expect(configureInstalled({ addOrigins: ["*"] }, {}, deps)).rejects.toThrow(/Ongeldig origin-patroon/);
    await expect(configureInstalled({ removeOrigins: ["https://a.be"] }, {}, deps)).rejects.toThrow(/minstens één/);
    expect(config(files, paths.config)).toEqual({ origins: ["https://a.be"] });
  });

  it("meldt een kapotte config.json", async () => {
    const { deps, files } = fakeDeps("win32");
    files.set(installPaths(deps).config, "{kapot");
    await expect(configureInstalled({}, {}, deps)).rejects.toThrow(/geen geldige JSON/);
  });

  it("restartInstalled geeft false als het programma niet terugkomt", async () => {
    const { deps } = fakeDeps("linux", { running: false });
    let slept = 0;
    deps.sleep = async () => {
      slept++;
    };
    expect(await restartInstalled(deps, 47820)).toBe(false);
    expect(slept).toBe(20);
  });
});

describe("draait het programma?", () => {
  const vraag = async (status: number, body: unknown) => {
    const server = createServer((_req, res) => res.writeHead(status, { "content-type": "application/json" }).end(JSON.stringify(body)));
    await new Promise<void>((ready) => server.listen(0, "127.0.0.1", ready));
    try {
      return await defaultInstallDeps().isRunning((server.address() as AddressInfo).port);
    } finally {
      server.close();
    }
  };
  it("ja als het zijn status geeft, of een token vraagt", async () => {
    expect(await vraag(200, { name: "dafke-eid" })).toBe(true);
    expect(await vraag(401, { error: { code: "unauthorized", message: "Token ontbreekt of klopt niet" } })).toBe(true);
  });
  it("nee als een ander programma op de poort antwoordt", async () => {
    expect(await vraag(200, { name: "iets anders" })).toBe(false);
    expect(await vraag(401, { fout: "login" })).toBe(false);
  });
});
