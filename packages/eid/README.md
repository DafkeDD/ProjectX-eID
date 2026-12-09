# @dafkedd/eid

Read Belgian eID cards in hosted Next.js/React apps.

A browser cannot talk to a card reader, so every user runs the small **DafkeDD eID** program
(`dafke-eid`) that serves the card to allowed websites on `http://127.0.0.1:47820`. This package
contains everything else.

```bash
npm install @dafkedd/eid
```

```tsx
"use client";
import { EidProvider, useEid, fullName } from "@dafkedd/eid/react";

function Card() {
  const eid = useEid();
  if (eid.phase === "no-bridge") return <p>Start DafkeDD eID.</p>;
  if (eid.phase !== "done" || !eid.card) return <p>{eid.phase}…</p>;
  return <p>Welcome, {fullName(eid.card.identity)}</p>;
}

export default function Page() {
  return (
    <EidProvider>
      <Card />
    </EidProvider>
  );
}
```

Users install the program once: the Windows setup is attached to every [ProjectX-eID release](https://github.com/DafkeDD/ProjectX-eID/releases/latest)
(always the latest release).

During development: `npx dafke-eid` (real reader) or `npx dafke-eid --mock` (virtual card),
or `<EidProvider client={new MockEidClient()}>` from `@dafkedd/eid/mock` without any bridge.

| Import | Where | What |
| --- | --- | --- |
| `@dafkedd/eid` | everywhere | types, errors, card reading (`readEid`), bridge protocol |
| `@dafkedd/eid/react` | browser | `EidProvider`, `useEid`, `useEidLogin` (PIN login), `EidReader`, `EidClient`, formatters |
| `@dafkedd/eid/node` | Node | PC/SC (koffi), `createEidReader`, `startBridge`; command `dafke-eid` |
| `@dafkedd/eid/mock` | everywhere | `VirtualCard`, `MockEidClient` |
| `@dafkedd/eid/server` | Node | `EidAuthenticator`, `verifyEidToken`: signature, chain to Belgium Root CA, OCSP |
| `@dafkedd/eid/nestjs` | Node | `EidAuthModule.forRoot()`, `EidAuthService` |

## Claude Code skill

The package ships a [Claude Code skill](https://code.claude.com/docs/en/skills) that explains how
everything fits together (reading, PIN login, the bridge, allowed websites, the installer, security).
`npm install @dafkedd/eid` places it in your project as `.claude/skills/dafkedd-eid/SKILL.md`;
commit it so the whole team has it.

The postinstall is best effort: it does not run with pnpm 10+, bun or `--ignore-scripts`, is blocked
by newer npm versions until you allow it (see below), and is skipped in CI (`CI=true`) and for global
installs. In those cases, or after an upgrade, run:

```bash
npx dafke-eid skill            # current folder; --dir <path> for another one
```

A placed skill carries a `<!-- @dafkedd/eid <version> … -->` line and is updated on upgrades. Remove
that line to keep your own edits (only `--force` overwrites it then). `DAFKE_EID_SKILL=0` turns the
postinstall off. Details (Dutch): [docs/claude-skill.md](docs/claude-skill.md).

### npm `allowScripts`

Newer npm versions block install scripts of dependencies unless they are listed in `allowScripts` in
your `package.json`. `npm install @dafkedd/eid` then warns about two packages:

| Package | Script | If blocked |
| --- | --- | --- |
| `@dafkedd/eid` | Places the Claude skill | No skill; everything else works. `npx dafke-eid skill` does the same |
| `koffi` (PC/SC, card reader) | Looks for the prebuilt binary, builds it if there is none | On Windows, macOS, Linux and BSD the binary comes from a separate package (`@koromix/koffi-<platform>`), so the reader still works. Only an unusual platform without a binary needs the script |

Allow both (this writes `allowScripts` to your `package.json`; commit it):

```bash
npm install-scripts approve @dafkedd/eid koffi --no-allow-scripts-pin
npm rebuild @dafkedd/eid koffi   # run the scripts now
```

Without `--no-allow-scripts-pin`, npm writes `package@version` and every upgrade is blocked again.
Don't want the skill? Use `npm install-scripts deny @dafkedd/eid` (`"@dafkedd/eid": false`).

Five-minute quick start (Next.js + NestJS, Dutch): https://github.com/DafkeDD/ProjectX-eID/blob/main/packages/eid/docs/aan-de-slag.md

Documentation (Dutch): https://github.com/DafkeDD/ProjectX-eID/tree/main/packages/eid/docs
