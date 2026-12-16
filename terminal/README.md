# HL-DL-API terminal

A keyboard-first web terminal for the HL-DL-API data layer. It is a static
Svelte 5 app that talks only to the `hldl-server` that serves it.

## Develop

Requires Node 22.12 or later and pnpm.

```sh
pnpm install
pnpm dev
```

The dev server proxies `/api` and `/health` to `http://127.0.0.1:8080`. Point it
at another server with `HLDL_DEV_API=http://host:port pnpm dev`. Open the
printed URL and enter an API key that the server accepts.

## Check and test

| Command        | What it does                                                      |
| -------------- | ----------------------------------------------------------------- |
| `pnpm check`   | `svelte-check` (TypeScript strict) and `prettier --check`         |
| `pnpm test`    | Unit tests with Vitest                                            |
| `pnpm gen:api` | Regenerates `src/lib/api/schema.d.ts` from `../docs/openapi.json` |
| `pnpm build`   | Production build into `dist/`                                     |

Run `pnpm gen:api` after changing `docs/openapi.json` and commit the result.

## How it is served

`pnpm build` writes `dist/index.html`, hashed bundles under `dist/assets/` and
the font under `dist/fonts/`. `hldl-server` serves these files at `/`, on the
same origin as the API, so the app needs no CORS and no external host. The
build has no inline scripts or styles and runs under
`default-src 'self'; style-src 'self'; style-src-attr 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; font-src 'self'`.

The API key is sent only in the `X-API-Key` header. It is kept in session
storage, or in local storage when "Remember on this device" is checked.

## Adding a panel

Each function has a folder under `src/lib/panels/` with a `def.ts` (mnemonic,
title, settings and their fields, stream topics) and its component. Register a
new kind once in `src/lib/panels/registry.ts`. `watch/` and `liq/` are the
reference panels.

## Third-party assets

- Iosevka Term (regular and bold), SIL Open Font License 1.1, license in
  `public/fonts/IosevkaTerm-LICENSE.md`. Source:
  `PkgWebFont-Unhinted-IosevkaTerm-34.9.2.zip` from the Iosevka v34.9.2
  release, subset to Latin, Latin-1, Latin Extended-A, punctuation, currency,
  arrows, math operators, box drawing, block elements and geometric shapes with
  `subset-font` 2.10.0.
- TradingView Lightweight Charts, Apache-2.0. Keep its attribution logo enabled
  in every chart.
