# Not a website

Gaz has no website yet: the user wants to build one from scratch, and will say when. Ardia's was removed, with its server
setup (`infra/site`) and the demo it showed (`crates/ardia-web-demo`). Don't bring any of it back.

These files stay because other tools read them:

- `src/content/release-notes/`: the notes of each version, for release builds and the Linux packages.
- `src/data/`: `telemetry.ts` for the dashboard and stats scripts, `versions.ts` and `desktopAssets.ts` for the release scripts.
- `public/arch/ardia.asc`: the public key the Arch package check uses.
- `package.json`: tells Node that the files above are modules.

`scripts/agent/sync-upstream` leaves Ardia's website changes out by itself. Whatever `scripts/gaz/not-from-upstream` lists
stays exactly as it is in this repo, so a new website is safe from pulls here or in any other folder. Lines that start
with `:(exclude)` still come from Ardia.

Ardia's guides, skills and GitHub workflows still describe its website, so that pulls don't clash in them. Skip those
steps. GitHub Actions is off in this repo. Before turning it on, take the website's jobs and steps out of the workflows that name `apps/site` or `infra/site`.
