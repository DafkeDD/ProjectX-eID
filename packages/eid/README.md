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

The postinstall is best effort: it does not run with pnpm 10+, bun or `--ignore-scripts`, and is
skipped in CI (`CI=true`) and for global installs. In those cases, or after an upgrade, run:

```bash
npx dafke-eid skill            # current folder; --dir <path> for another one
```

A placed skill carries a `<!-- @dafkedd/eid <version> … -->` line and is updated on upgrades. Remove
that line to keep your own edits (only `--force` overwrites it then). `DAFKE_EID_SKILL=0` turns the
postinstall off. Details (Dutch): [docs/claude-skill.md](docs/claude-skill.md).

Five-minute quick start (Next.js + NestJS, Dutch): https://github.com/DafkeDD/ProjectX-eID/blob/main/packages/eid/docs/aan-de-slag.md

Documentation (Dutch): https://github.com/DafkeDD/ProjectX-eID/tree/main/packages/eid/docs
