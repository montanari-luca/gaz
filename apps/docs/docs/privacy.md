---
title: "Privacy"
description: "Gaz has no telemetry. What stays on your device, and what Gaz still connects to."
date: "2026-12-27"
---

Gaz has no accounts, no ads and no telemetry. Here's what stays with you, and what Gaz still connects to.

## The short version

- Your browsing (history, tabs, bookmarks, passwords, cookies) stays on your computer. We never receive it.
- Gaz sends no usage stats, no crash reports and no ID. There's no setting for this, because there's nothing to turn off.
- Gaz still makes some requests of its own, such as search suggestions and security data from Google. See [Who else Gaz talks to](#who-else-gaz-talks-to).
- [Sync](./sync.md) is end-to-end encrypted and goes through a folder you choose, not through us.

## Problem reports

Gaz doesn't send problem reports. To report a bug, copy the details from the **Help** menu and post them on GitHub yourself. See [Troubleshooting](./troubleshooting.md#report-a-problem).

## Who else Gaz talks to

A browser's job is to talk to the internet, so some of what you do reaches other services, under their own policies:

- **Websites you visit** see what any website sees.
- **Your search engine** gets your searches, and what you type into the address bar if **Suggest while typing** is on.
- **The Chrome Web Store** handles extension installs and updates.
- **Filter list publishers**: uBlock Origin updates its lists from the people who publish them.
- **Google's component updates**: Gaz fetches Chrome's security data (like revoked certificates) from Google, and on Linux the module that plays protected video.
- **Connection checks**: if a page won't load, Gaz may ask a Google address whether your network needs you to sign in, as hotel and airport Wi-Fi often does.
- **Site icons**: Gaz loads a site's icon from the address the page gives.
- **Plugins** ask first. Each one's consent sheet lists what it may do and which websites it may reach.

Gaz's engine is Chromium with Google's services turned off: no Google sign-in or sync, no usage reports to Google, and no Chrome experiments.

## The Command Line plugin

The optional [`ardia` command](./cli/index.md) is a separate program with usage reporting of its own. Set `DO_NOT_TRACK=1` in your shell to keep it off. `ardia feedback` sends what you write to ardia.dev, and it may be posted as a public GitHub issue.

## Sync

Sync sends nothing to us. Your data is encrypted on your device and written to a folder you pick, and the folder's own service carries it. See [Sync](./sync.md).

## Your phone

The phone apps keep your tabs, history and settings on your phone. See [Gaz on your phone](./phone.md) for what its optional features send.
