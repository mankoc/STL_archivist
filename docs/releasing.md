# Releasing: the audit gate and the update signing key

## The audit gate

The Release workflow's first job runs `python tools/audit.py`:

- Any RustSec vulnerability in `rust/Cargo.lock` stops the release.
- So does any high or critical npm advisory in the web client's shipped packages (`npm audit --omit=dev`).
- So does a critical npm advisory in the build tools (Vite, ESLint, the test tools): they do not
  ship, but run on the machine that builds the release.
- Unmaintained or yanked crates and lower npm severities are only reported.

`rust.yml`'s audit job runs the same check, among its reports.

When an advisory cannot be fixed by updating, and does not affect StlArchivist (for example the
affected function is never called), add its id to `.github/audit-allowlist.txt` with the reason
and the date, in a pull request like any change. The script names allowlisted ids that are no
longer found: take them off.

## The update signing key

The desktop app installs an update only if the installer carries a valid
[minisign](https://jedisct1.github.io/minisign/) signature from one of the public keys built
into it (`UPDATE_KEYS` in `rust/stl-desktop/src/update_sig.rs`). The signature's trusted
comment must also name the installer's file, `file:StlArchivist_<version>_x64-setup.exe`. The
Release workflow's `sign` job signs each installer and publishes the `.minisig` file beside it.

The checksum GitHub reports for a release asset comes from the same place as the file. It
catches a damaged download, but not an installer replaced by someone who can write to the
repository. The signature catches that too, as long as the secret key stays out of their reach.

### Setting up the keys (once)

1. Install minisign (`winget install minisign` / `scoop install minisign`, or a release from
   GitHub) and make two Ed25519 key pairs, each with a strong password: the **current** key and
   the **next** one, kept for replacing the current one later.

   ```text
   minisign -G -p stlarchivist-1.pub -s stlarchivist-1.key
   minisign -G -p stlarchivist-2.pub -s stlarchivist-2.key
   ```

   minisign 2 makes post-quantum (SLH-DSA) keys by default: make Ed25519 keys instead (see
   `minisign -h`). The app verifies both kinds, but the workflow signs with Ubuntu's minisign,
   which knows only Ed25519.

2. Keep both `.key` files and their passwords offline (a password manager and a backup), never
   in the repository.

3. In GitHub: *Settings → Environments → New environment* `release`. Add yourself as a
   *Required reviewer*, and limit *Deployment branches and tags* to the `v*` tags and
   `development`. Add two environment secrets: `MINISIGN_SECRET_KEY` (the whole content of
   `stlarchivist-1.key`) and `MINISIGN_PASSWORD` (its password).

4. Put the second line of each `.pub` file into `UPDATE_KEYS`, the current key first, and
   commit it like any change. Builds made from then on install signed updates.

A release whose `sign` job fails (no key, wrong password) is not published: the draft stays
until the job is run again, and Docker's `latest` stays on the release before. Each release
waits at the `sign` job for your approval.

### Replacing the key

When the current key may be exposed, or as routine:

1. Put the next key (`stlarchivist-2.key` and its password) into the environment's secrets.
2. Make a new next key (`stlarchivist-3`). In `UPDATE_KEYS`, drop the old current key and list
   `stlarchivist-2` and `stlarchivist-3`.
3. Release. Apps from before the change already trust `stlarchivist-2`, so they still update.

If both keys are lost or exposed at once, the apps already installed cannot trust a new key:
users then install the next version from the release page by hand.

### Before the first signed release

Builds with an empty `UPDATE_KEYS` refuse to install updates and point to the release page.
Apps older than this change (checksum only) still update from any release, signed or not.

The keys `stlarchivist-1` (current, `2BB75B430A85D144`) and `stlarchivist-2` (next, `BB41CEF0EF32D983`) were made
on 2026-12-27. 2026.52.2 was the first signed release; the builds after it carry both keys.
