# Privacy: what Ardia itself contacts

This is the list of every host Ardia (not the pages you open) talks to, how each request travels, and every Google or
Chromium service that is turned off. `tools/checks/privacy-endpoints.test.mjs` keeps it honest: it scans the
shipped sources of the Mac, Linux and Windows apps for hard-coded `http(s)://` and `ws(s)://` hosts and fails when one
isn't on this page (in engine code, and in Rust files that open connections, also a quoted bare host, such as a redirect allowlist entry; in a patch, the lines it adds and the context it keeps), and it fails when a row below cites a file that's gone or a literal that's no longer in it.
Reserved names (`.example`, `.test`, `.invalid`, `.localhost`, `.local`) and the loopback addresses (`127.x.x.x`, `0.0.0.0`) are skipped; any other IP literal must be listed like a host; tests, fixtures,
build scripts and docs aren't shipped and aren't scanned.

## How requests travel

- **The profile's Chromium network context.** Chromium's own stack for that profile: it follows the system proxy, an
  extension's `chrome.proxy` setting and a `ProxySettings` policy for that profile, and it can send that profile's
  cookies. A private window's profile is its own off-the-record context. There is no Ardia proxy setting: `ACMainDelegate`
  strips `--proxy-server` and `--proxy-pac-url` from the command line (`engine/core/src/ardia/core/ac_main_delegate.cc`,
  `spec/engine/build.md`), so Chromium follows the system proxy.
- **Chromium's system network context.** Chromium's stack with no profile: system proxy and policy, no profile's
  cookies, no extension proxy.
- **The app's own client.** Ardia's own requests (plugin downloads, Live
  Folders) leave Chromium out and use Rust's `reqwest` on every desktop OS (`crates/app/src/net.rs`), and Sparkle
  uses `URLSession` on the Mac. They follow the `HTTP_PROXY` and `HTTPS_PROXY` variables and the system proxy on macOS and Windows,
  but no extension or Chromium policy proxy, and they belong to no profile: they never carry a site's Chromium cookies
  and keep no cookie store.
  Once a request has been on HTTPS, no redirect takes it to HTTP, and only `http` and `https` addresses are followed, at
  most ten times (`crates/app/src/net/redirects.rs`). A request with a body (sign-in) follows
  no redirect, one with headers such as a token follows only on its own host and port, and only a plain `GET` such as the
  Mac update feed may go to another host. A plugin's own fetches use the same HTTPS rule: they may start on `http` and
  may cross hosts, with the plugin's headers and body, as `fetch` does on the web.
- **Direct sockets.** A plugin's WebSocket and TCP calls and the Remote Control relay connect straight to the host,
  through no proxy.

## No telemetry

Gaz sends no usage counts, crash reports, freeze reports or daily "opened" count, and no setting turns any of it on.

- The app never starts a telemetry client, so `ardia_telemetry::client()` is `None` and the counting calls still in the
  code record nothing, on disk or in memory, and send nothing. They stay because removing them from about 350 files
  would make every pull from Ardia conflict. `crates/telemetry` holds no server address, ingest key or sender.
- Report a Problem is hidden and refuses to run until `PROBLEM_REPORT_ENDPOINT`
  (`crates/state/src/commands/availability.rs`) names a server of Gaz's own.
- The Command Line plugin (`ardia`) is Ardia's own prebuilt program and reports its use to Ardia unless `DO_NOT_TRACK=1`
  is set in the shell. So setup doesn't preselect it, its description says so, and Gaz sets `DO_NOT_TRACK=1` for every
  program it starts for a plugin (`crates/app/src/plugins/v3/host/process.rs`).
- Crash dumps stay on this computer. Nothing reads them to send them.
- The prebuilt engine still contains Ardia's addresses for usage counts, reports, kill switches and Linux updates. The
  app never calls that code (see "Hosts named in the source" below).

## Endpoints Ardia contacts

| Host | Purpose | Stack | System proxy | Private windows | Other profiles | Cookies and credentials | Gate | Off switch | Code |
|---|---|---|---|---|---|---|---|---|---|
| `github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com` | Official plugin downloads, from Ardia's GitHub releases (GitHub redirects release assets to its asset hosts). The Mac and Windows apps' updates, from Gaz's own releases (see the next row). Linux builds don't check for app updates: `SYSTEMS` in `crates/app/src/updater/own_feed.rs` leaves it out | The app's own client | Yes | App-wide | App-wide | None | You install or update a plugin | Don't install the plugin | `spec/data/official-plugins.json`, `engine/linux/src/ardia/linux/ac_linux_self_update_policy.h`, `engine/windows/src/ardia/win/webui/webui_updates.cc`, `engine/windows/src/ardia/win/webui/webui_update_policy.h` |
| `raw.githubusercontent.com` | The signed update feeds in `montanari-luca/MintFlow-Releases`: `gaz-appcast.xml` for the Mac app, `gaz/windows-update-stable.feed` or `gaz/windows-update-nightly.feed` for the Windows app. They send nothing about you or the computer beyond what any download does | Sparkle's `URLSession` on the Mac, and the app's own client on Windows and to check that a downloaded Mac update is still the newest | Yes | App-wide | App-wide | None | Every 6 hours, hourly for 3 days after an update, and when you choose Check for Updates | Settings › Updates | `scripts/gaz/updates.plist`, `crates/app/src/updater/own_feed.rs`, `crates/app/src/updater/macos.rs`, `crates/app/src/windows_updates.rs`, `crates/app/src/update_cadence.rs` |
| `services.helium.imput.net` | The `!bang` list (`/bangs.json`), refreshed at most once a day when you type `!`; no query is sent | Ephemeral URLSession with no cookies (Mac), Chromium system context (Linux and Windows) | Yes | Any window can start it, a private one included: typing `!` there can start the once-a-day refresh of the public list, with no query, no cookies and no profile | App-wide | None | You type `!` in the address bar | None; the bundled list works offline | `engine/desktop/src/ardia/desktop/ac_desktop_bang_list_policy.h` |
| `www.google.com`, `api.bing.com`, `duckduckgo.com`, `ac.ecosia.org`, `search.brave.com`, `www.startpage.com`, `search.yahoo.com`, `www.baidu.com`, `suggest.yandex.com` | Search suggestions from the profile's search engine as you type | The window profile's Chromium network context | Yes, plus extension and policy proxies | Off | Each window asks with its own profile | Mac and Windows: a built-in engine's own cookies from the profile, as Chrome does, never saved, and none for an extension's engine or a provider from the config; Linux: none | Suggest while typing on | Settings › Profiles › Suggest while typing | `crates/omnibox/src/engines.rs`, `engine/chromium/src/chrome/browser/ardia/ac_search_suggest.cc`, `engine/desktop/src/ardia/desktop/ac_desktop_suggest_policy.h` |
| A page's icon host (from the page) | The icon a page reports, and the icon the app fetches when its own icon cache (`<data dir>/Favicons`, up to 7 days) has none and Chromium's icon store has none or hasn't answered yet, as on the first paint after launch. A sleeping tab, history row or suggestion with its own icon address also asks for it when Chromium's store only has an icon from another address for that page, which may be another page's icon on the same host. A bookmark with a saved icon address is fetched without asking Chromium's store | The tab's own profile's network context (a private tab's is its off-the-record one, as for the page's own requests) | Yes, plus extension and policy proxies | A private tab's reported icon loads through its own off-the-record profile and the app fetches no missing icon for it; the private window reads regular profiles' local icon stores read-only (see below, #3837) | Only the tab's own profile fetches | Mac: no cookies (the profile's icon fetcher); Linux: Chromium's page image download from the tab, which can send the tab profile's cookies for that host like the page's own requests | Shown tabs only | None | `crates/app/src/favicons.rs`, `crates/app/src/icon_loader.rs`, `engine/linux/src/ardia/linux/ac_linux_favicons.cc` |
| `ssl.gstatic.com` | The icons of Google Docs, Sheets, Slides, Forms and Drawings, one fixed address per app, in the iPhone and Android apps only (see Site icons on phones). The desktop apps share the list but never ask for it | The phone app's own client | Yes | Incognito: the iPhone app never asks; Android asks and keeps the answer in memory only | App-wide | No cookies | A row, tab or widget shows a page of one of those apps and its icon isn't stored | None | `crates/browsing/src/shared_hosts.rs` |
| A search engine's or scoped site's host (from the engine or page) | `https://<host>/favicon.ico` for the icons in Settings › Profiles › Search and the address bar's scope chip, when no bundled or stored icon exists | The given profile's Chromium network context (Default in Settings, the window's own in the address bar) | Yes, plus extension and policy proxies | Not fetched for a private window's profile | That profile only | No cookies | The row is shown | None | `crates/app/src/icon_loader.rs` |
| Media artwork hosts (from the page) | The Media Session artwork a page names, or its video's poster, for a session that is playing or paused but still shown in the sidebar and mini players | The tab's own profile's icon fetcher (`fetchIcon`, credentials omitted, 2 MiB cap) on macOS, Linux and Windows | Yes, plus extension and policy proxies | A private tab's artwork loads through its own off-the-record profile, as the page's own requests | The tab's own profile only | No cookies | A tab's media session, playing or paused, is shown in a player | None | `crates/app/src/media_artwork.rs`, `engine/core/src/ardia/core/ac_icon_fetch.mm`, `engine/desktop/src/ardia/desktop/ac_desktop_profile_ops.cc`, `crates/engine/src/page_script.js` |
| Website notification icons (from the page) | The icon of a site's notification | The tab's own profile's Chromium network context, then a local file or `data:` image; the notification layer refuses anything else | Yes | Private windows post no notifications | The tab's own profile only | No cookies (Mac); Windows and Linux attach no site icon through this path | The site has notification permission | Block the site's notifications | `crates/app/src/page_notifications.rs` |
| Filter list hosts (from the bundled uBlock Origin's asset manifest) | uBlock Origin refreshes the stock lists that are turned on (EasyList, EasyPrivacy, uBO's own, regional, cookie and annoyance lists) from the hosts its pinned release names, on its own update schedule | uBlock Origin, a component extension in each regular profile, on that profile's Chromium network context | Yes, plus extension and policy proxies | One instance serves the profile and its private windows (`incognito: spanning`), so refreshes run in the regular profile, not for a private window | Each regular profile refreshes its own lists | Chromium's rules for an extension's requests | The list is turned on (several are on by default) | Settings › Privacy › Advanced Ad Block Settings, turn the list off | `crates/app/resources/ubo.sh`, `crates/app/src/content_blocker/mod.rs` |
| Your filter lists' hosts (user-added) | A list you add by address in Settings › Privacy › Advanced… › Your lists is downloaded at once and refreshed with the others (Mac and Linux, Chromium tabs only) | Same as the stock lists | Yes, plus extension and policy proxies | Same as the stock lists | Every profile copies the default profile's added lists | Chromium's rules for an extension's requests | You add the list | Remove it from Your lists | `crates/app/src/content_blocker/mod.rs` |
| Apple's Safe Browsing service for WebKit pages (from the system's WebKit, not named in Ardia's code) | Checks a WebKit page's address against Google's or Tencent's Safe Browsing lists through Apple's service, and warns before a deceptive site opens (macOS 15.4+, WebKit tabs only) | WebKit's own networking | Yes | Applies to every WebKit view, private ones included, while it's on | App-wide | None of the profile's cookies; Apple's service, not the site | Off until you turn it on | Settings › Advanced › WebKit pages › Warn about fraudulent websites | `crates/webkit/src/page/mod.rs`, `crates/ui/src/settings/rows.rs` |
| `clients2.google.com`, `chromewebstore.googleapis.com` | Chrome Web Store installs, extension updates, Google's extension kill switch, and the store's item details for an install prompt | Chromium's extension downloader on the profile's network context | Yes, plus extension and policy proxies | Chromium's rules: updates are per regular profile | Per profile | Chromium's rules: retries with the profile's Google cookies only when the store asks for them | You install an extension | Remove the extensions | `engine/patches/chromium-webstore-direct.patch`, `engine/patches/chromium-extension-updates.patch` |
| `update.googleapis.com`, `dl.google.com`, `gvt1.com` | Security components only: CRLSet, PKI metadata (CT logs, root store), the SSL error assistant; on Linux also the Widevine CDM, which plays DRM video. The update check is `update.googleapis.com`; the downloads it answers with come from `dl.google.com`, Google's `gvt1.com` mirrors (such as edgedl.me.gvt1.com) or `www.google.com/dl/`, the only download hosts the patch accepts | Chromium's component updater, system context | Yes | App-wide | App-wide | None | Always | None | `engine/patches/chromium-component-updater-security-only.patch`, `engine/patches/chromium-linux-widevine-component.patch` |
| `redirector.gvt1.com`, `gvt1.com` | Hunspell `.bdic` spell-check dictionary downloads (`/edgedl/chrome/dict/<lang>.bdic`) on Linux and for languages Windows' OS spell checker lacks (macOS uses AppKit and never downloads dictionaries); `redirector.gvt1.com` redirects to Google's `gvt1.com` mirrors | The profile's Chromium network context | Yes, plus extension and policy proxies | Redirects to the regular profile (`SpellcheckServiceFactory`); no separate fetch for private windows | Downloads run through the triggering regular profile's network context, while `.bdic` files are stored in a shared directory reused across profiles (`DIR_USER_DATA/Dictionaries` on Linux; `DIR_EXE/Dictionaries` on Windows, falling back directly to `DIR_USER_DATA`), so another profile reuses any dictionary already on disk | None (`credentials_mode = kOmit`) | Spell check on (`browser.enable_spellchecking`) and a Hunspell language enabled whose `.bdic` file is not yet on disk | Settings › Languages › Check for spelling errors when you type text | `engine/patches/chromium-spellcheck-dictionary-downloads.patch` |
| `connectivitycheck.gstatic.com`, `www.gstatic.com` (captive portal probes) | Automatic captive portal detection (`/generate_204`) when a secure page load stalls or hits an SSL error, or any page load, plain HTTP included, fails on a Secure DNS network error (`connectivitycheck.gstatic.com` by default; `www.gstatic.com` if `CaptivePortalUpdatedOrigin` is disabled) | Tab profile's Chromium network context over plain HTTP with cache and HSTS bypassed and Secure DNS disabled | Yes, plus extension and policy proxies | Private windows use their own off-the-record profile | Per profile | None (credentials omitted) | Only when a secure page load hits a certificate error, `ERR_SSL_PROTOCOL_ERROR`, a connection timeout, or is still loading after 30 seconds, or any page's load fails on a Secure DNS network error (`CaptivePortalTabReloader`), and on subsequent navigations in an open captive portal login tab after its first load (`CaptivePortalLoginDetector`) | `AlternateErrorPagesEnabled` policy or `chrome.privacy.services.alternateErrorPagesEnabled` set to false | `engine/patches/chromium-captive-portal.patch` |
| `connectivitycheck.gstatic.com`, `www.gstatic.com` (Wi-Fi sign-in tab) | Opens the captive portal sign-in page by navigating a login tab to the probe URL so the network can redirect to its login page | Ordinary Chromium tab navigation in the tab's profile (popup window when Secure DNS is strict) | Yes, plus extension and policy proxies | Private windows use their own off-the-record profile | Per profile | Ordinary tab navigation (can send that profile's cookies for the probe host and the portal redirect target) | Automatically, with no click, when a probe started by a tab's failed or stalled load finds a captive portal (`CaptivePortalTabReloader` opens a foreground login tab in that tab's window, or with strict Secure DNS a popup window, or brings forward a login popup the same profile already has); and when you click **Connect to Wi-Fi** on the captive portal interstitial (surfaced by a browser probe, or on Windows also by the OS captive-portal signal even when browser probes are off) | `AlternateErrorPagesEnabled` policy or `chrome.privacy.services.alternateErrorPagesEnabled` set to false stops the probes and so the automatic tab; the interstitial's button still opens one when you click it | `engine/patches/chromium-captive-portal.patch` |
| `api.github.com`, `github.com`, `api.bitbucket.org`, `bitbucket.org`, `api.notion.com`, `oauth2.googleapis.com`, `www.googleapis.com` | Live Folders: your GitHub, Bitbucket, Notion and Google Drive items, and signing in to them | The app's own client | Yes | Refused in private windows | The account you connected, app-wide | The token you granted, no cookies | You connect an account | Settings › Automations › Connected accounts | `crates/app/src/live/sources.rs`, `crates/app/src/live/oauth.rs`, `engine/linux/src/ardia/linux/ac_linux_live.cc` |
| Images the provider links (Notion page icons, GitHub and Bitbucket avatars, such as GitHub's avatar host) | Icons and avatars in Live Folder rows, pull request previews and Connected accounts, loaded from the address the provider's reply gives | The app's own client | Yes | Live Folders don't run in private windows | App-wide | No Chromium cookies | You connect an account and its items are shown | Disconnect the account | `crates/app/src/shell/images.rs` |
| Your Confluence site (user-chosen) | Live Folders for Confluence, over HTTPS only: setup refuses an `http://` address, and a site saved with one gets no request until you connect again | The app's own client | Yes | Refused in private windows | App-wide | The token you granted | You connect it | Disconnect it | `crates/app/src/live/sources.rs` |
| `accounts.google.com`, `oauth2.googleapis.com`, `www.googleapis.com` (Google Drive sync) | Sync through your own Google Drive instead of a folder: sealed, end-to-end encrypted files in the app's hidden Drive folder, and signing in to it (the consent page opens as a page in your default browser). Google sees the account, opaque file names, sizes and times, never the contents or keys | The app's own client, redirects refused | Yes | Private windows never sync | Each profile you choose to sync | The Drive token you granted, no cookies | Mac builds with Drive sync configured, and you pick Use Google Drive… | Turn off sync in Settings › General › Sync | `crates/sync/src/drive.rs`, `crates/sync/src/drive/oauth.rs` |
| Your relay on `workers.dev` (your own Cloudflare account) | Sync through a relay you set up instead of a folder: sealed, end-to-end encrypted files, and a live connection that says when something new arrived. Cloudflare sees your network address, opaque file names, sizes and times, never the contents or keys. While a new device asks to connect, the relay also holds that device’s name for up to 5 minutes, and the recovery phrase sealed for it alone. A file you send to another device waits there too, sealed the same way, until every device you sent it to has it, and at most 7 days. What you share to another device from an iPhone app waits inside the iPhone until Gaz sends it, and at most 7 days | The app's own client, redirects refused | Yes | Private windows never sync | Each profile you choose to sync | A token made from your recovery phrase, no cookies | You set up a relay or join one | Turn off sync in Settings › General › Sync | `crates/sync/src/relay.rs`, `crates/sync/src/relay/live.rs`, `crates/sync/src/relay/drops.rs`, `crates/mobile-sync/src/relay.rs`, `crates/sync-protocol/src/relay/address.rs` |
| `api.cloudflare.com`, `dash.cloudflare.com` (relay setup) | Puts the relay in your Cloudflare account: finds the account, picks its `workers.dev` name and uploads the relay. The sign-in or token page opens as a page in your default browser | The app's own client, redirects refused | Yes | Not tied to a window | App-wide | The token or sign-in you gave, used for the setup and not saved, no cookies | You choose Set Up with Cloudflare… or Move to Cloudflare… | Don't set up a relay | `crates/sync/src/relay/cloudflare.rs`, `crates/sync/src/relay/cloudflare_login.rs` |
| Hosts a plugin contacts (plugin-chosen) | A plugin's `ardia/net` fetch (`http`/`https`), WebSocket (`ws`/`wss`), and TCP socket calls; the manifest's `net` list is a user disclosure, not an enforced host allowlist | `reqwest` (fetches) / runtime sockets (WebSocket, TCP) | Fetches honor `HTTP_PROXY`/`HTTPS_PROXY` env vars; WebSocket and TCP connect directly | Not tied to a window | App-wide | Only what the plugin sends | The plugin has the network permission and you installed it | Remove or turn off the plugin | `crates/app/src/plugins/v3/host/net/fetch.rs`, `crates/app/src/plugins/v3/host/net/websocket/handshake.rs` |
| Your omnibox provider's host (user-chosen) | A suggestion provider you added in config | The window profile's Chromium network context, as search suggestions | Yes, plus extension and policy proxies | Off | Per profile cache | None | You approve the provider | Remove it from config | `crates/ui/src/omnibox/provider_queries.rs`, `crates/app/src/ntp_extras.rs` |
| `chromeuxreport.googleapis.com` | Real-user field metrics for the origin a `devtools.perfTrace` call traced, read from the tab after the trace ends: only the origin, never a path or query, with the caller's own API key; skipped when the page changed origin during the trace | The app's own client | Yes | Never for a private window's page | Not tied to a profile | None; the API key the caller passed | Only when a control-socket caller sets `includeFieldData` and gives `fieldDataKey`; off otherwise | Don't pass `includeFieldData` | `crates/app/src/control_ops/perf.rs` |

Folder sync makes no network request: it writes sealed files to a folder you pick and the folder's own service carries
them (`spec/sync.md`). Only Google Drive sync and relay sync, listed above, send anything themselves. The phone apps (`apps/ios`,
`apps/android`) are out of scope here, except for their site icons and the relay.

With Continue from your other devices on, a syncing computer adds one thing to the open tabs it already syncs: when the
first of them was last in use, to the minute. It is sealed like the rest. The other computers read it to offer that page, and
ask for the place on it only when you continue there. It goes out at most once in 5 minutes by itself, so the folder's
service or the relay can tell from the times of the files that the computer is in use. Private windows never count. Turn it off in
Settings › General › Sync (`crates/sync/src/adapters/tabs/last_use.rs`).

Notes from Notes & Chat sync too, sealed like the rest, with the name of the computer that made each edit and the time of it.
Chats and API keys never leave the computer. Other plugins sync something only if their manifest names `sync`. A plugin that is on
can read and change only its own items. Turn it off with Notes and Plugin Data in Settings › General › Sync
(`crates/sync/src/adapters/items.rs`).

The iPhone app does the same when it syncs: the time counts only while Gaz is in front, never for a private tab, and Settings ›
Sync › Continue From Your Other Devices turns it off (`crates/mobile-sync/src/companion/last_use.rs`). A request to close a
tab there, or to bring tabs here, holds the addresses of those tabs, sealed like the rest, and is deleted once it is answered.
So that such a request can't close a tab with a draft in it, every page remembers which of its fields someone typed in, until it
is closed or left. What was typed never leaves the page, and the device that asked hears only that the tab has unsaved work
(`crates/sync-protocol/src/commands/watch_work.js`).

The iPhone app talks to your relay only after you scan your computer's code or enter the relay's name, and then the same way as
a computer: sealed files, a live connection while the app is in front, no cookies and no redirects
(`apps/ios/ArdiaRuntime/Sources/ArdiaRuntime/RelayConnection.swift`). Remove it with Stop Syncing in Settings › Sync.

### Site icons on phones

Ardia asks the site itself for its icon, never a third party that would learn which sites you open. A site can redirect
its own icon to another host, such as its image host, and Ardia follows that, as it does for the page's other files.

There is one exception. Google Docs, Sheets, Slides, Forms and Drawings share `docs.google.com`, which has no icon for
each app. For those five the phone asks Google's own image host, `ssl.gstatic.com`, for a fixed address per app
(`crates/browsing/src/shared_hosts.rs`), with no cookies. The request says which app it is, never which
document. The Incognito rules below are the same.

- iPhone (`apps/ios/ArdiaUI/Sources/ArdiaDesign/Components/FaviconLoader.swift`): `https://<host>/apple-touch-icon.png`, then
  `https://<host>/favicon.ico`, with no cookies, and only from public addresses. Answers stay in the app's own
  `Caches/SiteIcons`, 8 MB at most, until you clear the cache or your data, or history is deleted (below). If the icon or
  a redirect to it says `Cache-Control: no-store` or `private`, the iPhone keeps that icon in memory only. In
  Incognito the app requests no icon and stores none. It shows an icon regular tabs already loaded in this run, or a letter.
- Android (`apps/android/app/src/main/kotlin/com/ardia/android/ui/Pieces.kt`): the icon the page names, or
  `/favicon.ico` on its host, with no cookies. If an icon redirect says `Cache-Control: no-store`, Android keeps that
  redirect and all later responses in the same fetch out of its disk cache. Incognito icons stay in memory.
- After the last computer deletes a Space, the phone clears its local history for that Space and moves its open tabs to
  Archive only when it can account for every known computer, has read all the sync records it needs and has another
  Space left. Otherwise it keeps the history and tabs. History and tabs without a Space always stay. The encrypted sync
  files stay in the sync folder and on the phone.
  See [Deleted Spaces](../crates/sync/README.md#deleted-spaces).
- When history is deleted on the phone, by sync or by age, and at each launch, both apps delete the stored icons of sites
  they no longer show: no remaining visit, open regular or archived tab, bookmark, Reading List item, synced pin or tab.
  Android also keeps them for sites with a saved permission (`crates/mobile/src/listed_icons.rs`).

### Private windows and other profiles

- Nothing outside Chromium starts by itself from a private window, with one exception: suggestions, providers,
  plugins' omnibox rows, Live Folders, notifications and the app's missing-icon fetches are all off there, but typing
  `!` can start the bang list's once-a-day refresh (the `services.helium.imput.net` row: a cookie-free, query-free
  fetch of the public list, outside any profile).
- The command bar in a private window suggests from the history and bookmarks of the profile it was opened from, as
  Chrome's incognito does. The read is local, and nothing browsed in the private window joins them. Remove from History on
  one of those suggestions removes the page from that profile's history.
- Each regular profile keeps the addresses, titles and visit counts of up to 10,000 pages of its history in
  `omnibox-cache.sqlite` in its Chromium folder, so the command bar can suggest them before the engine has started. Like
  Chromium's own history file it isn't encrypted. Deleting history deletes them there too, and when a time
  range or everything is deleted inside Chromium, for example by an extension, the file is emptied. Nothing browsed in a
  private window is written to it (`crates/app/src/omnibox_cache.rs`).
- A private window shows the icons the regular profiles have for its pages (as Chrome's incognito shows the original
  profile's), and its own tabs' icons. To find them it reads each regular profile's local icon store, with no network,
  through `favicons.peek` (`ac_favicons_peek`, #3837). The read is read-only: it doesn't mark the icon used
  (`last_requested`), update a page's icon mapping or schedule a commit. It is answered only by a regular profile
  that is already loaded with its history database open, so it never loads a profile or opens, creates or migrates a
  favicon database. Every icon drawn inside a private window uses it, including the rows (bookmarks, history) that
  name a regular profile. The answers stay in that window's own icon cache, which leaves with the window, and never
  enter the regular profiles' caches. On Windows, until its engine has the call (#3881), the read falls back to `ac_favicons_get`
  and still marks the icon used, as on main, so private windows there keep their icons.
- A private window's own icons, and the themes and accents worked out from them, leave Ardia's icon caches when it
  closes, even an icon that already left the cache before; a theme or accent asked for one after the close is never
  requested. The native process-wide image caches (the Mac's icon cache of images Chromium reported, artwork, the
  dock's blurred backdrops) evict on their own and aren't cleared at close.
- A normal window drawing an icon with no profile given (the command bar, history menus) may ask any regular profile's
  local icon store. Chromium then marks that icon used in the profile that answered.

### Closed tabs when history is deleted

- When a person deletes history on the desktop (Clear Browsing Data, Remove from History, the history page or the
  `ardia` command, or a deletion that arrives through sync), the same pages leave Recently Closed, Recently Cleaned,
  recently deleted groups, Undo and Reopen Closed Tab. A closed window or group keeps its other pages. Open tabs stay
  open. Pages that only got too old for the history stay in these lists.
- A time range goes by the page's last visit in the history, not by the visit in the closed tab itself. A page that was
  closed twice therefore leaves both times. If the history doesn't know the page, the time its tab was last shown counts,
  or else the time it was closed.
- A pin stays. If it was away from its pinned address on a deleted page while no window showed it, it goes back to its
  pinned address and forgets that page's title and icon. A name given by hand stays.
- **While a profile really syncs All Open Tabs, its tabs in Recently Cleaned keep their address and title, and Undo
  after a clean-up still brings them back,** until newer ones take their place or they are a week old (#15910). Their
  age is checked at the next clean-up and when Ardia starts. Without them, sync would open the deleted page again here
  while another computer still has it open. This ends when the person turns sync, the profile or Open Tabs off; being
  offline, a sync error or a missing sign-in doesn't end it.
- Not covered:
  - Older copies of the session that Ardia keeps on this computer in case the newest can't be read, and `pins-backup.json`
    with its copies. A pin that is set to keep its last page, or that has no pinned address, is kept there with the page
    it was on (#15905, #15906).
  - Pages an extension deletes, or that are deleted in Chromium's own settings (#15907).
  - The Back list of a closed WebKit tab when a single page is deleted (#15908).
  - A page deleted on another device that this computer's own history doesn't know (#15996).

### Downloads when history is cleared

- Clearing history on the desktop (Clear Browsing Data or `history.clear`) also removes the addresses of the profile's
  downloads that started in the chosen time, from Ardia's list and from Chromium's (#15934). The rows and the downloaded
  files stay. Such a row shows no site and can't copy its link.
- A download that is still running goes on. Its address leaves Ardia's list at once and Chromium's when it ends. If
  Chromium can't remove a record, Ardia asks again each time it reads Chromium's list.
- Not covered: removing single pages from the history leaves downloads as they are, and the "where from" note macOS and
  Windows keep on a downloaded file stays with the file.

### Tab snapshots kept on this computer

These are the rules for keeping a picture of each visible tab, so the first frame after launch can show it before Chromium starts
(`crates/state/src/tab_snapshots.rs`). No build stores one yet (#17732).
The pictures never leave the computer. They go in `tab-snapshots` in the data folder, readable only by the user's account on macOS and Linux.
They are not encrypted, like the session and history files beside them.

- Never kept: anything from an Incognito profile or window, any address that isn't `http` or `https` (`file:`, `chrome://`, `ardia://`, extension pages), and pages flagged as sensitive.
- A file's name is a hash of its tab, profile and address, so a tab that has moved on never finds its old picture.
- A cut, damaged or swapped file is refused.
- A tab's picture is deleted when the tab closes, changes address or profile, or its page is flagged as sensitive, when the page is removed from history, and when its profile is deleted.
  The file goes a moment after the picture stops being shown. If Ardia crashes in that moment, or the system refuses the deletion until Ardia quits,
  the next launch deletes the file, unless its tab is visible and still on the same page. Then the picture can show once more until the page loads.
- At launch only the visible tabs' pictures are read. Every other file in the folder is deleted.
- At most 32 pictures and 24 MiB are kept, 2 MiB each. The least recently used go first.

## Where a Windows crash dump is kept

On Windows a dump stays on the computer, in `Crashpad` inside the profile the engine opened. An app launch with
`ARDIA_DATA_DIR` always uses the profile in that folder, or ends before the crash handler starts. Without it, and for a
headless launch, a `UserDataDir` policy picks the profile first and `--user-data-dir` second, whatever the app's own
data folder is. The app then refuses to start on a profile that isn't its own, but a crash before it checks leaves its
dump in the profile the engine opened. It is never sent. Like any file in the profile, the dump
can be opened by other programs running as the same Windows user. `BREAKPAD_DUMP_LOCATION` is ignored whenever
`ArdiaApp.dll` is beside `Ardia.exe`, as it is in every install.

## Hosts named in the source that Ardia doesn't contact

Pages, links and patterns: Ardia opens these only as pages you navigate to, or matches them as text.

- Search engines' result pages (searches open as pages): `www.google.com`, `www.bing.com`, `duckduckgo.com`,
  `www.ecosia.org`, `search.brave.com`, `www.startpage.com`, `search.yahoo.com`, `www.baidu.com`, `yandex.com`,
  `kagi.com`, `www.perplexity.ai`, `chatgpt.com`, `claude.ai`.
- Site search and quick-create shortcuts: `developer.mozilla.org`, `en.wikipedia.org`, `hn.algolia.com`, `mail.google.com`,
  `drive.google.com`, `open.spotify.com`, `stackoverflow.com`, `translate.google.com`, `www.amazon.com`, `www.ebay.com`,
  `www.figma.com`, `www.imdb.com`, `www.linkedin.com`, `www.notion.so`, `www.npmjs.com`, `www.pinterest.com`,
  `www.reddit.com`, `www.youtube.com`, `x.com`, `confluence.new`, `docs.new`, `excel.new`, `figjam.new`, `figma.new`,
  `forms.new`, `gist.new`, `jira.new`, `linear.new`, `meet.new`, `meeting.new`, `notion.new`, `powerpoint.new`,
  `repo.new`, `sheets.new`, `slides.new`, `word.new`.
- The bundled `!bang` list (`spec/data/bangList.json`, generated from Helium's list, about 10,700 entries) is
  not scanned and its hosts aren't listed here: each entry is a search page a bang opens as a page you navigate to,
  stored without a scheme, and Ardia never contacts one by itself. The list's own refresh is the `services.helium.imput.net` row above.
- Onboarding's suggested sites (bundled icons, nothing fetched): `app.slack.com`, `calendar.google.com`,
  `docs.google.com`, `linear.app`, `outlook.office.com`.
- Ardia's own addresses, baked into the prebuilt engine and never called by the app: `ardia.dev` for usage counts, reports,
  kill switches and updates (`engine/desktop/src/ardia/desktop/ac_desktop_telemetry_policy.h`,
  `engine/desktop/src/ardia/desktop/ac_desktop_report_core.h`,
  `engine/linux/src/ardia/linux/ac_linux_updates_policy.h`), and `api.github.com` for the Linux release list.
- Links Ardia opens as pages: `github.com` (Help › Release Notes: Gaz's releases in `montanari-luca/MintFlow-Releases`), `chromewebstore.google.com` and `chrome.google.com` (an extension's store page),
  `accounts.google.com` (Google's sign-in page for Live Folders, opened in a tab), `www.atlassian.com`,
  `your-team.atlassian.net` (a placeholder), `crbug.com`.
- Streaming sites matched by name for DRM and media handling (`crates/webkit/assets/webkit/page_media.js`,
  `crates/webkit/assets/webkit/world.js`): `netflix.com`, `disneyplus.com`, `max.com`, `hbomax.com`, `primevideo.com`, `hulu.com`, `hulu.jp`,
  `tv.apple.com`, `music.apple.com`, `peacocktv.com`, `paramountplus.com`, `crunchyroll.com`, `hotstar.com`,
  `jiohotstar.com`, `v.qq.com`, `audible.com`, `audible.co.uk`, `audible.ca`, `audible.com.au`, `audible.de`,
  `audible.fr`, `audible.it`, `audible.es`, `audible.co.jp`, `audible.in`, `audible.com.br`, `canalplus.com`,
  `mycanal.fr`, `tv.youtube.com`, `osnplus.com`, `anghami.com`, `unext.jp`.
- Hosts a check refuses: `google.com` (matched in the Web Store patch's checks).
- XML and schema namespaces, never fetched: `www.w3.org`, `www.apple.com`, `schemas.microsoft.com`, `json-schema.org`.
- Licence text: `www.apache.org`, `www.gnu.org`, `fsf.org`.
- Placeholders: `example.com`, `other.org`, `xn--bcher-kva.de` (IDN host test cases), and Helium's
  unresolvable services host `services-disabled.qjz9zk`.
- Single-label placeholders, parsed and never fetched: `x` (the hook file's rewrite check), `a` (a size check on synced tab addresses), `www` (a prefix added to or stripped from typed addresses).
- Hosts Helium's code would use, still in the patches' context lines but replaced: `push.helium.computer` (its push
  server, swapped for the placeholder), `clients2.9oo91e.qjz9zk` (Google's crash upload, already unresolvable), `goo.gl.qjz9zk` (a Chromium help link, already unresolvable).
- Not hosts, method names that read like one: `engine.info`, `host.info`, `engine.op`, `window.op`, `tab.op`, `profile.op`.
- Patch comments link to the web standards at `dom.spec.whatwg.org` and `infra.spec.whatwg.org`.

## Google and Chromium endpoints that are off

Ardia's engine is Chromium with Helium's and ungoogled-chromium's patches (pinned in
`engine/patches/build/helium-pins.ini`) and our own series. Helium's domain substitution rewrites Google hosts in
Chromium's source to unresolvable `*.qjz9zk` names, except the Web Store and extension update hosts listed in
`domsub-keep-store.txt`; that covers the many services ungoogled-chromium removes (Google sign-in and sync, metrics
upload, variations, Safe Browsing lookups, Translate, Google host detection, network time,
domain reliability, GCM). Spell-check dictionary downloads stay off on macOS (which uses AppKit) and use Chromium's `redirector.gvt1.com/edgedl/chrome/dict/` server on Linux and Windows when spell check is enabled (listed above). Each row cites the file that turns it off and a literal the test finds in its shipped lines (for a patch: the lines it adds or keeps; "removes" means a line it takes out). This is a citation check: it proves the cited change is still there, not that the service is unreachable at run time.

| Endpoint | What it was | Off by | Proof |
|---|---|---|---|
| Google hosts in Chromium's source | Every Google service Helium's list names | `engine/patches/build/03-helium.py`, `engine/patches/build/domsub-keep-store.txt` | `domain_substitution.py` |
| Google APIs (keys and OAuth client) | Sign-in, sync and Google API calls | `engine/patches/build/gn_defines.sh` | `google_api_key=""` |
| Safe Browsing (`safebrowsing.googleapis.com`) in Chromium | URL reputation lookups for Chromium tabs (WebKit tabs have their own opt-in check, listed above) | `engine/patches/build/gn_defines.sh` | `safe_browsing_mode=0` |
| Field trial config | Chromium's built-in experiment config | `engine/patches/build/gn_defines.sh` | `disable_fieldtrial_testing_config=true` |
| Chrome Remote Desktop and Hangouts services | Remoting host and the Hangouts extension | `engine/patches/build/gn_defines.sh` | `enable_remoting=false` |
| Chrome's own updater | Google Update / Keystone | `engine/patches/build/gn_defines.sh` | `enable_updater=false` |
| Helium's services (`services.helium.imput.net` from the engine), its update feed and crash server | Helium's services and updates | `engine/patches/chromium-helium-branding.patch` | `services-disabled.qjz9zk` |
| Helium's onboarding consent | The page that turns Helium's services on | `engine/patches/chromium-helium-onboarding-off.patch` | removes `//components/helium_onboarding:generated_resources` |
| Helium's services settings page | Switches for Helium's services | `engine/patches/chromium-helium-services-page-off.patch` | removes `routes.HELIUM_SERVICES` |
| Helium's web push server | An autopush WebSocket for site push messages | `engine/patches/chromium-helium-web-push-off.patch` | `ShouldAccessPushService`, `wss://services-disabled.qjz9zk/` |
| Helium's bang list in Chromium | `BangManager` fetching bangs | `engine/patches/chromium-helium-bangs-off.patch` | `std::vector<Bang>()` |
| Helium's translation providers | Page text sent to a translation provider | `engine/patches/chromium-helium-translate-providers-off.patch` | `HasTranslationProvider`, `return false;` |
| Helium's search engine assets | Non-free search engine icons fetched at build time | `engine/patches/chromium-helium-search-assets-off.patch` | `enable_builtin_search_provider_assets = is_internal_chrome_branded` |
| Helium's crash upload prompt (`crash.helium.computer`) | An infobar asking to upload crashes | `engine/patches/build/03-helium.py` | `crash-dialog.patch` |
| Helium's Sparkle updater in the engine | A second updater inside the framework | `engine/patches/build/03-helium.py` | `sparkle-glue.patch` |
| Component updater, everything but security components | Widevine (except on Linux), hints, models and other downloads | `engine/patches/chromium-component-updater-security-only.patch` | `kCrlSetId`, `kComponentDownloadHost` |
| Gemini in Chrome (Glic) and contextual cueing | Google's in-browser assistant | `engine/core/src/ardia/core/ac_main_delegate.cc` | `Glic,GlicActor` |
| Proxy and remote debugging switches | Command-line routes around the system proxy and into the profile | `engine/core/src/ardia/core/ac_main_delegate.cc` | `proxy-server` |
