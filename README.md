# ProjectX eID

A small Next.js app that reads a Belgian eID card, in the browser and from the command line.
Built on [`@dafkedd/eid`](https://github.com/DafkeDD/DafkeDD_EID). Nederlands: [README.nl.md](README.nl.md).

## How it works

A browser cannot talk to a card reader. A small program runs on the PC, `dafke-eid` (the bridge),
which talks to the reader via PC/SC and serves the card to allowed websites on `127.0.0.1:47820`.
This app shows what the bridge reads.

## Getting started

Requires Node 20 or newer and a card reader with an eID (or the virtual card).

```bash
npm install
npm run eid:bridge      # starts the bridge and allows http://localhost:3000
npm run dev             # in a second terminal: http://localhost:3000
```

No card reader at hand? Open http://localhost:3000/?mock=1 (virtual card, no bridge needed),
or run `npm run eid:bridge:mock` for a virtual reader through the real bridge.

## Reading from the command line

| Command | What |
| --- | --- |
| `npm run eid:readers` | List card readers |
| `npm run eid:read` | Read the card (personal data masked) |
| `npm run eid:read -- --full` | Show everything |
| `npm run eid:read:json` | Everything as JSON (photo in base64) |
| `npm run eid:read:mock` | Virtual card |
| `npm run eid:diag` | Diagnostics for support |

## Structure

| Path | What |
| --- | --- |
| `app/page.tsx` | The page |
| `components/eid-section.tsx` | Loads the reader in the browser only |
| `components/eid-provider.tsx` | `ProjectEidProvider` around `EidProvider` |
| `components/eid-reader.tsx` | Status and card data (`useEid()`) |
| `lib/eid-client.ts` | Picks the real bridge or the virtual card (`?mock=1`) |
| `lib/eid-view.ts` | Turns card data into what the page shows, with masking |
| `tests/` | Vitest tests with the virtual card |
| `vendor/` | The `@dafkedd/eid` package as a `.tgz`, until it is published |

## Using it in another repo

1. Copy `vendor/dafkedd-eid-*.tgz` and install it: `npm install ./vendor/dafkedd-eid-0.2.0.tgz`.
   Once the package is published, this becomes `npm install @dafkedd/eid`.
2. Copy `components/` and `lib/` (or just what you need) and put `<EidSection />` on a page.
3. Allow your website in the bridge: `npx dafke-eid serve --origin https://your-site.be`.
   End users install the `dafke-eid` program (see the `@dafkedd/eid` docs).

PIN login and server-side token validation are also possible: see `docs/aan-de-slag.md` in DafkeDD_EID.

## Settings

| Variable | Default | What |
| --- | --- | --- |
| `NEXT_PUBLIC_EID_BRIDGE_URL` | `http://127.0.0.1:47820` | Bridge address |

## Development

```bash
npm run typecheck
npm test
npm run build
npm run check          # all three
```

## Privacy

Personal data stays in the browser: the app sends nothing to a server and stores nothing.
National number and street are masked by default ("Toon alles" shows them).
