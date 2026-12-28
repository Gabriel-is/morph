# Security

Morph lets programs drive a browser that may be signed in as you, so reports are very welcome.

## Report a problem

**Please don't open a public issue.** Use
[Report a vulnerability](https://github.com/Gabriel-is/morph/security/advisories/new), which only the
maintainer can read. If that page isn't available to you, open an issue that says only that you'd like a
private contact.

Say what you did, what happened, and which commit. A made-up page that shows it helps most. One person
maintains Morph, so there's no promised response time and no bounty.

Only the newest commit on `main` gets fixes. There are no releases yet.

## What Morph is meant to stop

Any of these failing is a vulnerability:

- **A web page:** leaving Chromium's sandbox; reading another site's data; changing what an agent's click or
  keystroke lands on; or getting its text to an agent outside the "untrusted page" fence.
- **A program or person without permission controlling Morph:** connecting without the token, impersonating
  Morph to an agent, another user of the same Mac getting in, or getting past the "wants to control Morph"
  question.
- **A remix or theme:** running scripts, loading anything from the network, reading what's in a
  password or payment field, rewriting what a field or button says, or being kept without the person's click.
  A built-in theme changing password or payment fields at all.
- **Secrets:** passwords, card numbers or one-time codes showing up in snapshots, screenshots, logs or a
  program's arguments; or a kept profile that can be read without the Keychain.

## What it doesn't stop

- Malware already running as you. It can read your files, whatever Morph does.
- An agent you allowed doing something you didn't want. A page can still talk an agent into things; the fence
  lowers the odds and doesn't remove them. Give agents a profile of their own (`morph-mcp --launch`).
- History and site storage being read from disk. Chromium never encrypts them; use FileVault.
- A remix hiding or restyling something, even a password field, or covering part of a button. That's what
  remixes do; you see a mark while one is on, and can turn it off.
- Being recognised by your IP address or by a site you sign in to. See the
  [tracking matrix](docs/tracking-matrix.md).
- Anything with `--no-sandbox` or `--insecure-mock-keychain`. They're for debugging and tests.

A Morph you build yourself gets Chromium's security fixes only when you update and rebuild. Those fixes also
reach Morph later than Chrome: [where it stands now](docs/design/security.md#behind-chromes-fixes).

The reasoning is in [docs/design/security.md](docs/design/security.md).
