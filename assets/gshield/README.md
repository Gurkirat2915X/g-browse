# G-Shield filter resources

`resources.json` is the scriptlet + redirect resource pack loaded into the
`adblock` crate (adblock-rust). It is generated, not hand-edited, from uBlock
Origin's resource sources by `scripts/build-ubo-resources.mjs`.

## Pinned upstream

- **Project:** uBlock Origin — <https://github.com/gorhill/uBlock>
- **Version:** 1.78.2
- **Commit:** `6e0acf8de00de87d8982f14ae58a4fdcab258b19`
- **License:** GPL-3.0-or-later (see `UBO-LICENSE.txt`; uBlock Origin is
  Copyright (C) Raymond Hill and contributors)

The generated pack contains 50 redirect resources (from
`src/web_accessible_resources/` + `src/js/redirect-resources.js`, excluding
parameterized entries adblock-rust does not support) and 154 scriptlet/helper
resources (from `src/js/resources/scriptlets.js`'s `builtinScriptlets`).

## Regenerating

```sh
# download a uBlock Origin checkout at the pinned commit, then:
bun scripts/build-ubo-resources.mjs <uBlock-origin-checkout> assets/gshield/resources.json
```

## Format

Each entry matches `adblock::resources::Resource` (serde JSON):

```json
{
  "name": "set-constant.js",
  "aliases": ["set.js"],
  "kind": { "mime": "application/javascript" },
  "content": "<base64 of the scriptlet function source>",
  "dependencies": ["set-constant.fn"],
  "permission": 1
}
```

Helpers (named `*.fn`) use `"kind": { "mime": "fn/javascript" }`. Scriptlets
that uBlock Origin marks `requiresTrust` carry `"permission": 1`, so they are
only injectable by filter lists parsed with the matching permission mask.
