# Authenticator: two-factor codes in the browser

Gaz keeps the accounts that make two-factor codes and shows their codes once it is unlocked. `packages/core-rs/crates/ardia-otp`
holds the codes, the encryption, the import and export formats and the site matching for every platform.
`crates/ardia-authenticator` holds locking, saving and syncing for every app. `crates/ardia-app/src/authenticator/` is the
desktop host and `crates/ardia-ui/src/authenticator/` its panel and dialogs. The phones reach the same code through
`crates/ardia-mobile/src/authenticator.rs`; the iPhone screens are in `apps/iphone/ArdiaUI/Sources/ArdiaAuthenticator`.

## 1. What protects what

**Protects against** someone who copies the data folder or a backup, another person at an unlocked computer once the
authenticator has locked itself, web pages, plugins, AI Chat and the `ardia` command.

- Someone with the files learns how many accounts there are, their random ids, when each was added or changed, roughly
  how long each record is, the password's cost settings, and the settings in `device.json`. Names, sites and keys are
  encrypted.
- A page is told nothing until the person clicks. Gaz looks for a code box from an isolated world the page's own
  scripts can't see into, and the page then receives the one code that was clicked. It is asked for setup links and a
  picture of itself only when the person chooses to add an account from the page.
- Plugins, AI Chat, the control socket and logs have no call that reads an account or a code. `openAuthenticator` waits
  for the person at the computer, and `lockAuthenticator` can only lock.

**Out of scope:** malware running as the same user while the authenticator is open, someone watching the screen, and
offline guessing of a weak password from a copied file (slowed by Argon2id only).

If both the password and the recovery key are lost, the accounts can't be recovered.

## 2. Encryption

| Step | Construction |
| --- | --- |
| Password key | Argon2id over the NFKC password, 16-byte salt, 64 MiB, 3 passes, 1 lane. Files asking for less than 19 MiB or more than 256 MiB are refused |
| Vault key | 32 random bytes, sealed once under the password key and once under the recovery key. Never stored any other way, apart from the device key below |
| Account | One AES-256-GCM record each, under a key derived from the vault key with HKDF-SHA256 |
| Recovery key | 24 random bytes and one check byte, in base32 groups of five |
| Backup file | One AES-256-GCM record under its own password's Argon2id key |

- Each record has a fresh random 96-bit nonce, and its associated data names the vault, the record and its purpose. A
  record moved to another account, or a key slot given another cost, fails to open.
- Plain text is padded to 128 bytes, so a record's length says little about a name.
- Locking drops the vault key and every decrypted account, and wipes them from memory.
- **Changing the password doesn't change the vault key.** It seals the same key again and writes the file twice, so the
  spare copy no longer opens with the old password. Someone who has an older copy of the file and the old password can
  still open that copy, and the key inside it opens later copies too. Someone in that position should delete the
  authenticator and set up the accounts again on each site.

### Unlocking with the device

| Platform | How |
| --- | --- |
| Mac | A Secure Enclave key that only a currently enrolled fingerprint releases (`biometryCurrentSet`). The Mac's password doesn't open it |
| Windows | A Windows Hello key signs a random challenge, and the vault key is sealed under that signature. Hello also accepts the Windows PIN |
| iPhone | The same as the Mac, with Face ID or Touch ID. The iPhone's passcode doesn't open it |
| Linux | None: its fingerprint check answers yes or no and can't protect a key |

If the fingerprints or faces change, the shortcut turns off until the authenticator password is typed.

## 3. Locking

It locks after 5 minutes without use (adjustable), when Gaz quits, and on a Mac when the screen locks or the Mac
sleeps. Windows and Linux report neither event yet (`tracked:#13149`), so there the idle delay does the work. The iPhone app also locks as soon as it goes to the background.

Time spent asleep counts towards the delay. Every request for a code checks the delay first, so nothing is shown between
the computer waking and the timer firing. On Linux, whose timers stop during sleep, the vault key can stay in memory
until that first request, or until the rest of the delay has passed.

Five wrong passwords are free. After that each one adds a wait, from 5 seconds up to 5 minutes. Restarting Gaz starts the
count again. This slows someone at the keyboard, not someone with the file.

## 4. What stays readable while it is locked

To know whether to offer a code on a site before it is unlocked, Gaz keeps a keyed fingerprint of each site
(HMAC-SHA256, 16 bytes) in `device.json`. The key is in the system's secret store. Someone who can read both can test
whether a given site is in the list. Turning site suggestions off removes both.

On iPhone, once the person turns Gaz on under AutoFill & Passwords, iOS keeps a list of its own for the suggestions above
the keyboard: each account's name and website, never a key or a code. Gaz writes it only while it is on there, and clears
it when site suggestions are turned off or the codes are deleted.

## 5. Copying

A copied code, key or recovery key is marked private, so clipboard managers that respect the mark skip it. It is
cleared after 30 seconds if it is still what the clipboard holds. Copying something else first leaves the newer copy
alone. On iPhone the copy expires by itself after 30 seconds and never reaches the other devices' clipboards.

## 6. Files

`<data folder>/Authenticator/vault.json` holds the encrypted accounts and `device.json` this device's settings. Each has a
spare copy beside it, and a crash in the middle of a save leaves the last good one. A file from a newer Gaz is never
overwritten.

On iPhone the folder is `Codes` in the App Group, so the AutoFill extension can read it (section 10). The extension never
writes to it.

## 7. Offering and filling a code on a page

`crates/ardia-app/src/authenticator/filling.rs` runs `code_field.js` in an isolated world, only on a page whose address
matches a saved account. The script answers when a code box appears, moves, fills up or goes, so nothing polls. The
iPhone runs the same script from `ArdiaWeb/Host/WebTab+Codes.swift` and shows the suggestion at the bottom of the page,
where it offers passwords.

- **What counts as a code box:** `autocomplete="one-time-code"`, a field whose name or label says so, or a row of six to
  eight one-digit boxes. Fields for cards, coupons, postcodes, recovery codes and phone numbers are left out.
- **Which account:** a site saved with the account, or a well-known service of that name on that service's own address
  (`packages/core-rs/crates/ardia-otp/src/sites.rs`). Only https, and only the same registrable site.
- **First time:** a match made from the name is offered as a first use. Filling it saves the site with the account, except
  in a private window.
- **Before filling,** the tab, the page and its address are checked again in Gaz, and the address once more by the script
  in the page. If any of them changed, nothing is sent.
- **A code with 2 seconds or less left** isn't sent. Gaz waits for the next one.
- **If the page doesn't take the code,** Gaz copies it instead and says so.
- **A page can lie about its box.** It can move the suggestion around inside its own area, or make it appear where there
  is no box. It can't draw it over the browser's controls, choose the account or press it. A suggestion that has just
  appeared or moved ignores clicks for half a second, so a page can't slide it under a click.

## 8. Import and export

| App | In | Out |
| --- | --- | --- |
| Google Authenticator | Export pictures, joined across several | Pictures to scan |
| Apple Passwords | CSV; passwords in it are ignored | CSV |
| Aegis, 2FAS, Bitwarden | Their readable and password-protected exports are recognised; only readable ones are opened | |
| Ente and others | A list of `otpauth://` links | The same list |
| Gaz | Backup file | Backup file |
| Another app on the same iPhone | Apple's transfer between password apps | The same |

- Every import is previewed first, with accounts already saved left unticked and unreadable ones listed with a reason.
- A readable source file can be moved to the Trash afterwards. That doesn't erase it from backups or from the disk.
- Every export asks for the authenticator password again.
- A setup code read from a page is saved with that page's site only when it is the only account found.
- Apple's transfer (`ASCredentialImportManager`, `ASCredentialExportManager`) makes no file: iOS carries the items between
  the two apps after the person picks one. Gaz takes only the codes and shows the same preview. Checked both ways with
  Apple Passwords in the iOS 27 simulator.

## 9. Setup links from other apps

Gaz registers for `otpauth:` and `otpauth-migration:` links in the app's own registration on each system: `Info.plist` on
the Mac and iPhone, `Ardia.iss` on Windows and the desktop entry on Linux. On iPhone that is what lists Gaz under Settings ›
General › AutoFill & Passwords › Set Up Codes In, which also covers QR codes scanned with the Camera (checked in the iOS
27 simulator). Nothing makes Gaz the default: the person chooses it there.

- Opening one goes straight to Settings › Authenticator (the authenticator sheet on iPhone): first use or unlocking if
  needed, then the import preview. Nothing is saved until the person confirms. Links that arrive together are read together.
- The link holds the account's key, so it is taken out before anything else sees it: no tab, no history, no plugin's
  `tab.opening` hook or address bar provider, and never the folder where a second launch leaves links for a Gaz that is
  still starting. The same goes for one typed or pasted into the address bar.
- A page has to ask. If another app is the system's choice, Gaz offers that app as for any other link. Otherwise the
  page's site asks to open the authenticator.
- On a desktop where Gaz itself is the system's choice, Chromium drops a setup link clicked on a page without asking
  anyone, because it never hands a link to its own app (`OnDefaultSchemeClientWorkerFinished`). WebKit tabs aren't
  affected. Changing that needs an engine build. Adding the account from the page (the panel's `+`) reads the same link.

## 10. Codes in other iPhone apps

`apps/iphone/Extensions/CodeFill` is an AutoFill extension. iOS offers Gaz in Safari and other apps once the person turns
it on under Settings › General › AutoFill & Passwords. Gaz's own settings open that page and can't turn it on alone.

- It opens the vault read-only through `open_autofill_codes`, unlocks it for one fill and locks it as soon as its screen
  closes. It asks for Face ID, Touch ID or the authenticator password every time.
- iOS says which site is asking. A code saved for that site fills on a tap. Any other code needs a second yes that names
  the site.
- It never answers without showing its screen, and it offers no passwords or passkeys.
- A new face or fingerprint is refused by the Secure Enclave key itself. The extension doesn't also compare iOS's face
  state as the app does, because Apple doesn't say whether that value is the same in both.
- The simulator has neither the service behind the suggestions above the keyboard nor Secure Enclave keys tied to a face.
  Both need a real iPhone, and so does the memory the password check takes inside an extension (64 MB).

The Mac has the same extension point, but it needs an entitlement that only a provisioning profile grants, and the Mac app
is signed without one. Windows and Linux have nothing like it.

## 11. Sync

Codes sync with Gaz Sync under Settings › General › Sync › What syncs › Two-Factor Codes, on by default once Sync is set up.
Only ciphertext leaves this file, sealed again by Sync. `packages/sync/sync.md#two-factor-codes` has the rules.

- Someone who opens the sync folder with Sync's keys learns what someone with `vault.json` learns, and still needs the
  authenticator password or recovery key.
- `device.json` never syncs: biometric unlock, the lock delay, site suggestions and their fingerprints are set per device.
- Sites added by another device are offered while locked only after the next unlock here, because the fingerprints need
  the readable names.

## 12. Not done yet

- Code boxes inside another site's embedded frame aren't noticed. The panel covers those.
- Android, left out for now by choice. Its Gaz has no authenticator, and doesn't open setup links.
- Filling codes in other Mac apps (section 10).
- Setup links clicked on a Chromium page while Gaz is the desktop's own choice for them (section 9).
