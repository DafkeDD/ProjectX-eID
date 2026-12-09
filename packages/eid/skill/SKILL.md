---
name: dafkedd-eid
description: How to use @dafkedd/eid in this project to read Belgian eID cards and log in with the eID PIN. Use when adding or changing eID reading (EidProvider, useEid), PIN login (useEidLogin plus EidAuthenticator or EidAuthModule on the server), the dafke-eid bridge/CLI, which websites the bridge allows, the end-user installer, or when debugging "no-bridge", origin or OCSP errors.
---

# @dafkedd/eid in this project

`@dafkedd/eid` reads Belgian eID cards in hosted Next.js/React apps and verifies eID logins on the
server. Source, docs (Dutch) and the Windows setup: https://github.com/DafkeDD/ProjectX-eID
(package in `packages/eid`, docs in `packages/eid/docs`). The typed API in
`node_modules/@dafkedd/eid/dist/*.d.ts` is the source of truth; check it before inventing options.

Answer the user in their own language (the maintainer writes Dutch).

## How it fits together

A browser cannot talk to a card reader. Every end user therefore runs a small local program,
**DafkeDD eID** (`dafke-eid`, the "bridge"), on `http://127.0.0.1:47820`. It serves the card only to
websites on its allowlist. The web app talks to that bridge from the browser.

```
card reader ──PC/SC── dafke-eid (127.0.0.1:47820) ──HTTP/SSE── browser (EidProvider/useEid)
                                                     └─ PIN login token ──> your server (EidAuthenticator)
```

| Import | Runs in | Use for |
| --- | --- | --- |
| `@dafkedd/eid` | anywhere | types (`EidCardData`, `EidIdentity`, `EidAddress`), `EidError`, constants |
| `@dafkedd/eid/react` | browser | `EidProvider`, `useEid`, `useEidLogin`, `EidReader`, `EidClient`, formatters |
| `@dafkedd/eid/mock` | anywhere | `MockEidClient`, `VirtualCard`, test PKI (`TEST_ROOT_CA`, `TEST_CITIZEN_CA`) |
| `@dafkedd/eid/server` | Node | `EidAuthenticator`, `verifyEidToken`, `EidVerifyError`, `NonceStore` |
| `@dafkedd/eid/nestjs` | Node | `EidAuthModule.forRoot/forRootAsync`, `EidAuthService` |
| `@dafkedd/eid/node` | Node | PC/SC reader, `startBridge`; the `dafke-eid` command |

Never import `/node`, `/server` or `/nestjs` into client components. `/react` already carries
`"use client"`.

## Reading the card (React / Next.js)

```tsx
"use client";
import { EidProvider, useEid, fullName, formatNationalNumber } from "@dafkedd/eid/react";

function Card() {
  const eid = useEid();
  if (eid.phase === "no-bridge") return <p>Start or install the eID program (DafkeDD eID).</p>;
  if (eid.phase === "bridge-outdated") return <p>Update the eID program.</p>;
  if (eid.phase === "no-reader") return <p>Connect a card reader.</p>;
  if (eid.phase === "no-card") return <p>Insert your eID.</p>;
  if (eid.phase === "error") return <p>Error: {eid.error?.code}</p>;
  if (eid.phase !== "done" || !eid.card) return <p>Reading…</p>;
  const { identity, address } = eid.card;
  return <p>{fullName(identity)} ({formatNationalNumber(identity.nationalNumber)}), {address.municipality}</p>;
}

export default function EidSection() {
  return <EidProvider><Card /></EidProvider>;
}
```

- `phase`: `connecting` → `no-bridge` | `bridge-outdated` | `no-reader` | `no-card` → `reading` →
  `done` | `error` (or `ready` when `autoRead={false}`). The card is read once per insertion and
  cleared when it is removed.
- `<EidProvider>` props: `url` (default `http://127.0.0.1:47820`), `token`, `autoRead` (default
  `true`), `photo` (default `true`), `reader`, or a custom `client`. Options are read once.
- Formatters: `fullName`, `formatNationalNumber`, `formatDate`, `formatAddress`, `photoDataUrl`,
  `ageOn`.
- `no-bridge` also appears when the bridge runs but **this website is not allowed** (no CORS on
  purpose). Check the allowlist first; run the bridge with `--debug` to see refused requests.
- Without a bridge (demos, tests, Storybook): `<EidProvider client={new MockEidClient()}>` from
  `@dafkedd/eid/mock`; `insertCard()`, `removeCard()`, `setBridgeAvailable(false)` drive every phase.

The card holds personal data (national number, address, photo). Do not log it, do not store it
unless the feature needs it, and mask it in UIs and logs where possible.

## Logging in with the PIN

1. Server creates a nonce: `const { nonce } = await authenticator.createChallenge()`. Bind it to the
   browser with an httpOnly, SameSite=strict cookie (5 min).
2. Browser: `const token = await useEidLogin().login({ nonce, pin })`, then clear the PIN state and
   POST the token to the server. Errors: `pin-incorrect` (`triesLeft`), `pin-blocked`,
   `auth-not-allowed` (site not in the bridge's `authOrigins`), `unsupported-card`, `bad-request`.
   Each call is one PIN attempt; the card blocks after 3.
3. Server: `const who = await authenticator.verify(token, nonceFromCookie)` returns
   `{ nationalNumber, firstNames, lastName, ... }` or throws `EidVerifyError` with `code`
   (`nonce-invalid`, `signature-invalid`, `chain-untrusted`, `certificate-revoked`,
   `revocation-unavailable`, ...). Answer 401 with only the code.

```ts
// lib/eid.ts (Next.js): one shared instance, nonces live in memory
import { EidAuthenticator } from "@dafkedd/eid/server";
const g = globalThis as typeof globalThis & { __dafkeEid?: EidAuthenticator };
export const eid = (g.__dafkeEid ??= new EidAuthenticator({ origin: process.env.APP_ORIGIN ?? "http://localhost:3000" }));
```

NestJS: `imports: [EidAuthModule.forRoot({ origin: process.env.APP_ORIGIN! })]` and inject
`EidAuthService` (same `createChallenge`/`verify`). If the API runs on another origin, enable CORS
with `credentials: true` and use `fetch(..., { credentials: "include" })`.

Rules that matter:
- `origin` is the **website's** origin exactly as in the address bar (not the API's). The bridge
  signs the browser's Origin header, so a wrong `origin` gives `signature-invalid`.
- Several server instances: pass a shared `nonceStore` (e.g. Redis) instead of the in-memory one.
- OCSP is fail-closed: the server must reach `http://ocsp.eidpki.belgium.be` and
  `http://ocsp.eid.belgium.be`, otherwise every login fails with `revocation-unavailable`.
- Virtual card logins are signed by a test PKI. Trust it **only** in dev/test, behind a flag:
  `new EidAuthenticator({ origin, trust: { roots: [TEST_ROOT_CA], intermediates: [TEST_CITIZEN_CA] }, revocation: false })`.
  Never ship `TEST_ROOT_CA` or `revocation: false` to production.
- Never log, persist or prefill the PIN; use `type="password" inputMode="numeric" autoComplete="off"`.

## The bridge during development (CLI)

```bash
npx dafke-eid --mock --auth-origin http://localhost:3000   # virtual card, PIN 1234
npx dafke-eid --auth-origin http://localhost:3000          # real reader
npx dafke-eid readers                                      # list readers
npx dafke-eid read [--full|--json] [--mock]                # read the card (masked by default)
npx dafke-eid diag                                         # PC/SC state, no personal data
npx dafke-eid test                                         # open the bridge's test page
```

`http://localhost:*` and `http://127.0.0.1:*` may read by default. PIN login must be allowed per
site with `--auth-origin`. If the installed program already holds port 47820, start with
`--port 47821` and pass `<EidProvider url="http://127.0.0.1:47821">`. `koffi` (native PC/SC binding)
is only loaded by the CLI/`/node`, never in the browser bundle.

## Which websites the bridge allows

Settings are layered: command line → environment (`DAFKE_EID_ORIGINS`, `DAFKE_EID_AUTH_ORIGINS`,
`DAFKE_EID_PORT`, `DAFKE_EID_TOKEN`, `DAFKE_EID_TESTPAGE`) → `config.json` in the install folder →
values baked into the program → defaults.

- `origins`: may read the card. `authOrigins`: may ask for the PIN; a site only in `authOrigins`
  cannot read card data. Patterns like `https://*.example.be` work; `*` alone is refused.
- Production: add the real https origin(s). For the ProjectX setup they are baked in from
  `installer/eid-installer.json` in the ProjectX-eID repo (`npm run build:installer`, or via the
  release pipeline). A different website must either be added there and get a new setup, or be set
  per PC via `config.json` / `DAFKE_EID_ORIGINS`.
- On a PC with the program installed, `dafke-eid config` shows the active settings;
  `dafke-eid config --add-auth-origin <origin>` (also `--add-origin`, `--remove-origin`,
  `--remove-auth-origin`) changes `config.json` without touching the rest of the list and restarts
  the program. A `403 auth-not-allowed` during login means the site is missing from `authOrigins`.
- On an update, origins baked into the new program are added to the existing `config.json`
  (nothing is dropped); a baked origin removed by hand comes back on the next update.
- Never bake a `token` into a downloadable program or setup: it is not secret there. If a token is
  needed, hand it out per PC (silent install `/TOKEN=...`) and pass it to `<EidProvider token>`.

## End users

End users install DafkeDD eID once (no admin rights): the Windows setup
`projectx-eid-setup-<version>.exe` is attached to every release at
https://github.com/DafkeDD/ProjectX-eID/releases/latest. It starts with Windows and has a test page at
http://127.0.0.1:47820/. IT can deploy it silently with `/VERYSILENT /SUPPRESSMSGBOXES`.
When `phase` is `no-bridge` or `bridge-outdated`, show a clear "install the eID program" button that
points to that setup (ProjectX uses `NEXT_PUBLIC_EID_SETUP_URL`).

## Security checklist for changes

- Bridge listens on 127.0.0.1 only and checks Host, Origin and `Sec-Fetch-Site`; keep the allowlist
  as short as possible.
- Personal data: no logging, no caching to disk, mask by default.
- Login: nonce single-use and bound to the browser (cookie), origin exact, OCSP on, test PKI off.
- Do not weaken these checks to "make it work"; find the misconfigured origin instead.

## Keeping this skill current

This file was placed by `npx dafke-eid skill` (or the package's postinstall). Run that command again
after upgrading `@dafkedd/eid`. Remove the `<!-- @dafkedd/eid ... -->` line to keep your own edits;
the command then leaves the file alone unless you pass `--force`.
