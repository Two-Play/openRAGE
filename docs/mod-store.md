# Mod Store: Architecture Draft

Status: draft; none of this is implemented.

A catalogue for mods, as F-Droid offers for apps: OpenRAGE loads signed
indexes from one or more repositories, shows mods for searching and
installing, keeps them up to date, and can undo everything. There is an
official repository, and anyone can run their own repositories and add them.

## Decisions

| Question | Decision |
|---|---|
| Content | `.orp` plugins, `.oiv` / data mods, collections (modpacks). **No ASI mods and no native code.** |
| Distribution | As with F-Droid: signed, static index; submissions by pull request; any number of third-party repositories |
| Infrastructure | Static index via a CDN, plus a small, optional API (download counts, reports, ratings) |
| Review | Tiered: low-risk submissions go through automatically, risky ones are reviewed by hand |

## Overview

```mermaid
flowchart LR
  subgraph Authors
    A1[Mod author] -- PR: meta.toml --> DR
    A1 -. release file .-> EXT[(Own hosting<br/>GitHub Releases, own site)]
  end

  subgraph Store["Official repository"]
    DR[store-data<br/>Git repository] --> CI[CI: fetch, verify,<br/>analyse, assign tier]
    CI -- manual review<br/>for tier B/C --> REV[Maintainer]
    REV --> SIGN[Signing job<br/>protected environment]
    CI -- tier A --> SIGN
    SIGN --> CDN[(CDN: index.json + .sig,<br/>hosted files, images)]
    API[Small API<br/>counts, reports, ratings]
  end

  subgraph Client["OpenRAGE (GUI / CLI)"]
    ST[openrage-store] --> CACHE[(Index cache<br/>SQLite)]
    ST --> RES[Resolver<br/>dependencies, conflicts]
    RES --> DL[Download + SHA-256]
    DL --> PI[Plugin install<br/>openrage-plugins::package]
    DL --> OI[OIV install<br/>mods::oiv + Journal]
  end

  CDN --> ST
  EXT --> DL
  CDN --> DL
  ST -. optional .-> API
  TP[(Drittanbieter-Repos)] --> ST
```

The client works fully without the API. If it fails, only download counts
and ratings are missing.

## 1. Repository format

### 1.1 Source repository (`store-data`, Git)

The index is built here, as with `fdroiddata`. A mod is a folder:

```
mods/
  realistic-traffic/
    meta.toml          # description, author, licence, categories, games
    versions/
      1.2.0.toml       # one file per version
      1.3.0.toml
    screenshots/       # or links by URL
collections/
  lspd-overhaul.toml
authors/
  jdoe.toml            # optional author keys for signed releases
```

`meta.toml`:

```toml
id = "realistic-traffic"          # globally unique: [a-z0-9-], like plugin IDs
kind = "oiv"                      # "plugin" | "oiv" | "collection"
name = "Realistic Traffic"
summary = "More and more realistic traffic"
description = "README.md"         # Markdown, embedded or as a file
authors = ["jdoe"]
license = "CC-BY-NC-4.0"          # SPDX, or "LicenseRef-proprietary"
redistributable = false           # may the store host the file itself?
homepage = "https://…"
source = "https://github.com/…"   # required for built plugins (see 4.3)
games = ["gta5-legacy", "gta5-enhanced"]
categories = ["gameplay", "traffic"]
```

`versions/1.3.0.toml`:

```toml
version = "1.3.0"
released = 2026-11-20
changelog = "Fix for Enhanced 1.0.3"
url = "https://github.com/jdoe/traffic/releases/download/v1.3.0/traffic.oiv"
sha256 = "…"                      # supplied by the author, checked by the CI
size = 1832211
game-builds = { gta5-enhanced = ">=1.0.1" }   # optional
requires = [{ id = "menyoo-assets", version = ">=2" }]
conflicts = ["other-traffic-mod"]
author-signature = "…"            # optional, minisign over the file
```

An author does not have to supply the following; the CI determines it from the
file itself (see 4.1): plugin permissions, affected game files and the review
tier.

### 1.2 Published index (CDN)

The CI builds one file per repository from this, plus a signature:

```
https://store.openrage.dev/repo/
  index-v1.json          # everything the client needs
  index-v1.json.sig      # Ed25519/minisign, repository key
  diff/<alt-ts>.json     # optional: changes since an older state
  files/<sha256>.<ext>   # only files that may be hosted
  media/<sha256>.webp    # screenshots, icons
```

Excerpt from `index-v1.json`:

```json
{
  "repo": { "name": "OpenRAGE", "timestamp": 1764400000, "version": 42,
            "mirrors": ["https://mirror.example/repo/"] },
  "mods": {
    "realistic-traffic": {
      "kind": "oiv", "name": "…", "license": "CC-BY-NC-4.0",
      "games": ["gta5-enhanced"],
      "versions": [{
        "version": "1.3.0", "sha256": "…", "size": 1832211,
        "sources": ["https://github.com/…/traffic.oiv"],
        "tier": "B",
        "touches": ["x64/levels/gta5/vehicles.rpf/…", "update/update.rpf/…"],
        "permissions": [],
        "requires": […], "conflicts": […]
      }]
    }
  },
  "revoked": [{ "id": "evil-plugin", "versions": ["*"], "reason": "malware" }]
}
```

For hosted files, `sources` lists the CDN address first, then the author's.
For files that may not be redistributed, only the author's address is listed.
The SHA-256 value binds the file in both cases: if the author changes the file
on their site, the download fails and the CI marks the version as broken on
the next run.

## 2. Trust and signatures

Based on F-Droid, with some ideas from TUF:

- **Repository key (Ed25519).** Every index is signed. A repository is added
  via URL **and** fingerprint:
  `openrage://repo?url=https://…&fp=SHA256:…`. The key of the official
  repository is built into OpenRAGE.
- **No rollback to old states.** The client records the `version` and
  `timestamp` of each repository and rejects an older index. An index that is
  more than 30 days old triggers a warning, so that a frozen mirror is noticed.
- **Key change.** The index can announce a successor key that is signed with
  the old one. For the official key, a second emergency key is kept offline.
- **Author signatures (optional).** An author stores a minisign key in
  `authors/<name>.toml`. If they sign their releases, the CI checks this, and
  an update with a foreign or missing signature never goes through
  automatically. This protects against a hijacked hosting of the author.
- **Revocation list.** `revoked` in the index: revoked versions cannot be
  installed. If one is already installed, OpenRAGE disables plugins and offers
  to uninstall OIV mods.
- **Separate signing job.** The private key lies only in a protected CI
  environment (GitHub environment with approval) that runs nothing that comes
  from a pull request. The check CI runs without secrets.

## 3. Third-party repositories

- Anyone can build their own repository with the same tool
  (`openrage store build-repo`), also as a plain folder for teams or a LAN.
- **IDs are per repository.** Internally a mod is called `<repo>/<id>`. An
  installed mod stays bound to its repository: an update from another
  repository with the same ID never happens unnoticed (as with F-Droid, where
  updates only come from the repository with the same signing key).
- Repositories have a priority that determines which one is shown first in a
  search.
- Third-party repositories are clearly marked. The client shows the review
  tier from their index only as the provider's statement, not as a check by
  OpenRAGE.

## 4. Submission and tiered review

### 4.1 What the CI does on every pull request

1. Fetch the file from `url`, check size and SHA-256, optionally the author
   signature.
2. Open it with the OpenRAGE code itself. This already exists and is only
   called as a library:
   - Plugin: `openrage_plugins::package::Package::from_bytes` checks paths,
     sizes and the manifest. Permissions, games, API version and WASM imports
     are read out.
   - OIV: parse the package and produce the list of all affected game files
     (`touches`), without installing anything.
3. Rules that are not negotiable; a violation aborts:
   - no executable files: `.asi`, `.dll`, `.exe`, `.so`, `.dylib`, scripts for
     ASI loaders, also not inside nested archives;
   - no write access outside the `mods` folder (the `in_game` paths in the
     journal), except for GTA IV, where this is explicitly allowed;
   - the licence is stated, and where `redistributable = true`, the licence
     also permits it (checked against a list of SPDX licences).
4. Virus scan (ClamAV) over all files, including extracted ones.
5. Determine the review tier.

### 4.2 Review tiers

| Tier | When | Process |
|---|---|---|
| **A** automatic | Plugin without permissions; update of an already reviewed mod where the permissions, author keys and the kind of affected files do not change | Merged by the bot after green CI; appears with the next index |
| **B** review | First submission; plugin with `read-game` or `write-mods`; OIV mod that touches new archives or file types | A maintainer approves |
| **C** strict review | Plugin with new or extended permissions; OIV with game scripts (`.ysc`) or changes to `update.rpf` / core metadata; change of author; missing signature where there was one before | Two maintainers; source code must be available |

The tier is shown in the index and in the detail view ("automatically checked"
/ "checked by maintainers").

### 4.3 Plugins built from source (later)

As with F-Droid, the CI can build a plugin itself from `source` and a tag
(`cargo component build` with a fixed toolchain) and compare it with the
submitted `.wasm`. If both match, the plugin counts as "reproducible". That
would be the prerequisite for approving tier C for plugins faster.

## 5. The small API

A single, stateless service (for example Rust/axum with SQLite, on Coolify),
separate from the index:

| Endpoint | Purpose | Privacy |
|---|---|---|
| `POST /v1/downloads/{repo}/{id}/{version}` | Download counter | no IDs, no logging of IP addresses; aggregated per day |
| `GET /v1/stats` | Figures for the list; also mirrored as a static file to the CDN | – |
| `POST /v1/reports` | Report "broken" / "malware" / "licence violation" | Free text and optionally a contact address; becomes a GitHub issue in `store-data` |
| `POST /v1/ratings` (optional) | Thumbs up/down per version | no account; abuse protection via rate limit |

Counters and reports can be switched off in the client, and they send data
only after consent.

## 6. Client

### 6.1 New crate `openrage-store`

Without GUI dependencies, so that GUI and CLI can use it in the same way:

| Module | Task |
|---|---|
| `repo` | Repository configuration (URL, fingerprint, priority, on/off), in `<config>/openrage/store/repos.toml` |
| `index` | Load the index (ETag/`If-Modified-Since`, mirrors in order), check the signature, rollback protection, write into a SQLite cache with FTS5 (`rusqlite` is already in the workspace) |
| `resolve` | Plan from installing, updating and removing: dependencies, `conflicts`, overlaps of `touches`, game and build, plugin API version |
| `fetch` | Download with resume, SHA-256 check, staging in `<cache>/openrage/store/files/<sha256>` (`ureq` is already in `openrage-app`) |
| `state` | What is installed from which repository |
| `apply` | Runs a plan and hands it over to the existing installers |

### 6.2 Connection to what exists

The store installs nothing itself. It calls the paths that are already tested
today:

- **Plugins:** `Package::from_bytes` → `Package::install` into the user's
  plugin folder. As today, a new plugin stays off until the user enables it.
  The store shows the permissions **before** the download, from the index.
  After the download it compares them with the manifest, and aborts if they
  differ.
- **OIV mods:** `mods::oiv::install` with the journal group
  `store:<repo>/<id>@<version>`. Uninstall via `oiv::uninstall` with the same
  group, i.e. the existing `Journal::undo_group`.
- **State:** per game in `<mods>/.openrage/store/installed.toml` (version,
  repository, SHA-256, journal group, order of installation), for plugins next
  to their folder. This keeps the state with the game, as the journal does.

### 6.3 Updates and order for OIV mods

This is the real difficulty: the journal reverts changes in reverse order. If
a mod is updated that lies below a mod installed later, and both edit the same
archives, reverting the older group would overwrite the changes of the later
one.

Solution in the resolver, using `touches` from the index:

1. Find all later-installed mods whose `touches` overlap with the mod to be
   changed.
2. Uninstall these in reverse order, then update the mod, and reinstall the
   others in their original order (from the file cache, so without a new
   download).
3. Show the user this exact plan beforehand.

Without an overlap, only the one group is replaced. In addition,
`Journal::undo_group` must learn to refuse a group if a later group has changed
the same file, instead of silently overwriting it. This is a small change that
makes sense even without the store.

### 6.4 Collections

```toml
id = "lspd-overhaul"
kind = "collection"
name = "LSPD Overhaul"
games = ["gta5-legacy"]
mods = [
  { id = "lspd-cars", version = "=2.1.0" },
  { id = "lspd-uniforms", version = "^1.4" },
  { repo = "fan-repo", id = "lspd-sirens", version = "=0.9.2" },
]
# Order of the list = order of installation; later entries win on overlaps
```

A collection is installed as a whole. If a step fails, all groups of this
collection that are already installed are rolled back. A collection may name
mods from third-party repositories only if the user has already set up those
repositories. Otherwise the client offers to add them and shows their
fingerprint.

### 6.5 Interface

- **GUI:** new "Store" area next to the Explorer: list with search and filters
  (game, category, kind, repository), detail page (screenshots, description,
  licence, review tier, permissions, affected archives, versions), "Install"
  with plan preview, "Updates" with bulk update, "Repositories" in the
  settings.
  The existing view of the mods and the journal shows store mods with their
  origin.
- **CLI:**

  ```
  openrage store update                      # load indexes
  openrage store search traffic --game gta5
  openrage store show realistic-traffic
  openrage store install realistic-traffic [--version 1.2.0] [--dry-run]
  openrage store upgrade [--all]
  openrage store remove realistic-traffic
  openrage store repo add <url> --fingerprint SHA256:…
  openrage store build-repo <store-data-dir> --key <file>   # for repo operators
  ```

## 7. Threats and countermeasures

| Threat | Countermeasure |
|---|---|
| Manipulated CDN or mirror | Signed index, SHA-256 of every file |
| Old index with a known flaw is served | Rollback protection, warning for an outdated index |
| Author's hosting is hijacked | Hash in the index; optional author signature |
| Plugin with malicious code | WASM sandbox, permissions shown in advance and granted only after consent, tier B/C, revocation list |
| OIV smuggles in native DLLs | Hard CI rule, and the client also rejects such files in store installations |
| Zip bombs, path tricks | Existing limits in `package.rs` and in the OIV parser, in CI and client |
| Mod damages the save game | Everything is in the `mods` folder and goes through the journal, so it can be reverted |
| Licence violation when hosting | Hosting only with `redistributable = true` and a matching licence, otherwise only a link; report function |
| Stolen repository key | Offline emergency key, key change via the index, signing job without PR code |

## 8. Phases

1. **Index and CLI:** format, `build-repo`, signature, `openrage-store` with
   `update/search/install/remove` for plugins. To start, the repository
   contains the four example plugins.
2. **OIV mods:** `touches` analysis, installation via journal groups, conflict
   detection, hardening of `undo_group`.
3. **GUI:** store area, updates, repository settings.
4. **CI and tiers:** automatic tier A, review rules, ClamAV, bot for merging.
5. **API:** counters, reports, optionally ratings.
6. **Collections** and updates with the new order (6.3).
7. **Reproducible plugin builds.**

## Open questions

- Domain and hosting of the CDN: GitHub Pages, Cloudflare R2 or your own
  server with Coolify?
- Should mods that exist only on sites such as gta5-mods.com be included?
  Their download links are often unstable and not directly retrievable. That
  argues for "only if the author has a fixed URL".
- The plugin permissions today are only `read-game` and `write-mods`. Does the
  store need finer permissions (for example `write-mods` only for certain
  archives) so that tier A applies more often?
- RDR2 (LML folder) and GTA IV both in phase 2, or only GTA V first?
