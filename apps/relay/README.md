# Gaz relay

A single Cloudflare Worker that passes sealed sync files between one person's devices. Each person runs their own on
Cloudflare's free plan; Gaz ships `src/relay.mjs` and deploys it as it is, so the tested file is the shipped one.

- The relay never gets the recovery phrase or a key that opens a file. It knows each file's random name, its size and
  when it arrived.
- Every request needs the token derived from the recovery phrase; the Worker holds only its SHA-256 (`TOKEN_HASH`). The
  one exception is the `door` route, which a device that isn't paired yet uses to ask to join.
- A file never changes once stored. A repeated upload of the same bytes succeeds, different bytes are refused.
- A deleted chain stays deleted. A new phrase needs a new token, so it needs a new setup.
- Files are stored in pieces under 2 MB because some versions of the runtime refuse larger rows.
- The module may export only the handler and the `Relay` class: Cloudflare refuses a Worker that exports a constant.
- `drops` (files sent from one device to another) live in a second object, so they can't fill the space sync needs.

Run the tests with `node --no-warnings --test "apps/relay/test/*.test.mjs"`.
