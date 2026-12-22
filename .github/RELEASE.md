# Releasing Zephium

For local packaging run `python3 scripts/release/bundle.py` on macOS or
`python scripts/release/bundle.py` on Windows with NSIS installed. CI checks the
built package with `scripts/release/smoke.py` on both hosts. The Windows check
installs and removes per-user registrations on a disposable runner.

Packaging runs the native `package_blocker` tool first and sets `ZEPHIUM_BLOCKER_BUNDLE` for the shell build, which rejects missing, stale or damaged lists.

The signing template lives in [packaging/signing.yml](../packaging/signing.yml).
Provision a restricted, ephemeral Apple Silicon runner labelled
`zephium-signing-macos-arm64` with the Developer ID Application identity
available for noninteractive signing. Restrict its use to the protected release
workflow. Activate the template as `.github/workflows/release.yml` when ready.
Once enabled, pushing a `v*` tag runs the workflow. It builds and
verifies macOS (Apple Silicon) and Windows (x64), then creates a **draft**
GitHub release. Nothing is public until a maintainer publishes the draft.

## One-time setup

### Secrets

Add these under **Settings → Secrets and variables → Actions** as repository
secrets. The release gate fails with the names of any that are missing.

| Secret | Value |
| --- | --- |
| `APPLE_SIGNING_IDENTITY` | `Developer ID Application: <Name> (<TEAMID>)` |
| `APPLE_TEAM_ID` | The 10-character team ID; the workflow checks the app is signed by it |
| `APPLE_API_ISSUER` | App Store Connect API issuer ID (Users and Access → Integrations → Keys) |
| `APPLE_API_KEY` | That API key's key ID |
| `APPLE_API_KEY_PATH` | The **contents** of `AuthKey_<KEYID>.p8`; the workflow writes it to disk |
| `TAURI_SIGNING_PRIVATE_KEY` | The updater private key (file contents) |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Its password |

The API key needs the Developer role to notarize.

### Updater key

Use the existing updater private key matching `plugins.updater.pubkey` in
`packaging/release.json`. Keep the key and its password backed up securely.
Installed copies trust only that key. Rotating it requires a transition signed
by the previous key.

### Repository

- The repository must be public: build provenance attestations and the
  `releases/latest/download/…` links depend on it.
- Protect `v*` tags with a ruleset so only maintainers can create them.

## Cutting a release

1. **Refresh the blocker seed.** The release gate rejects a seed whose oldest
   list is more than 30 days old, and quick fixes changes several times a day,
   so do this right before tagging:

   ```sh
   mkdir -p /tmp/blocker-seed && cd /tmp/blocker-seed
   curl -fsSL -o easylist.txt https://easylist.to/easylist/easylist.txt
   curl -fsSL -o easyprivacy.txt https://easylist.to/easylist/easyprivacy.txt
   curl -fsSL -o ublock-filters.txt https://ublockorigin.github.io/uAssets/filters/filters.min.txt
   curl -fsSL -o ublock-quick-fixes.txt https://ublockorigin.github.io/uAssets/filters/quick-fixes.txt
   curl -fsSL -o ublock-link-shorteners.txt https://ublockorigin.github.io/uAssets/filters/ubo-link-shorteners.txt
   curl -fsSL -o ublock-privacy.txt https://ublockorigin.github.io/uAssets/filters/privacy.min.txt
   curl -fsSL -o ublock-resource-abuse.txt https://ublockorigin.github.io/uAssets/filters/resource-abuse.txt
   curl -fsSL -o ublock-unbreak.txt https://ublockorigin.github.io/uAssets/filters/unbreak.min.txt
   curl -fsSL -o ublock-badware.txt https://ublockorigin.github.io/uAssets/filters/badware.min.txt
   cd -
   cargo xtask update-blocker-seed --sources /tmp/blocker-seed \
     --license assets/blocker-seed/v1/LICENSE-CC-BY-SA-3.0.txt \
     --gpl-license assets/blocker-seed/v1/LICENSE-GPL-3.0.txt
   ```

   Then copy the new WebKit digest into the native seed probe and its policy
   test, which pin it (`scripts/ci/probe_macos_blocker_seed.swift` and
   `scripts/ci/test_macos_blocker_seed_probe.sh`):

   ```sh
   jq -r '.compilers[] | select(.target == "webkit") | .native_artifact_sha256' \
     assets/blocker-seed/v1/compile-report.json
   ```

   The tests in `crates/zephium-host/src/blocker_service.rs` pin the seed's revision, source
   bytes, manifest digest, rule counts (runtime `accepted_rules` on Windows,
   WebKit's on macOS) and the YouTube marker its quick fixes key on. Update them
   from the refreshed catalog and compile report, then verify the production
   loader and worker:

   ```sh
   cargo test -p zephium-host --lib --locked blocker_service::tests
   ```

2. **Bump the version** in `crates/zephium-shell/Cargo.toml` (`[package] version`, e.g.
   `2.0.0-beta.1`). It is the only version source: `packaging/release.json` has none.
   Run `cargo check -p zephium-shell` so `Cargo.lock` follows.
3. **Run the release gate locally.** It is the same check the workflow runs
   first: strict engine-floor and advisory reviews, seed freshness, and
   outstanding vendor fixes.

   ```sh
   cargo xtask check-release-engine-security
   ```

4. Merge to `main` with CI green.
5. **Tag and push** the merged commit:

   ```sh
   git tag -a v2.0.0-beta.1 -m "Zephium 2.0.0-beta.1"
   git push origin v2.0.0-beta.1
   ```

6. **Review the draft** once the workflow finishes. For a stable version,
   review the final assets below and use **Publish stable draft**. For a prerelease,
   install the DMG and Windows installer and review the notes before publication.
   After a stable release exists, publish betas with "Set as a pre-release"
   checked and "Set as the latest release" unchecked: both the website and the
   updater resolve through `releases/latest`, which skips pre-releases.

To rebuild a tag (for example after a flaky runner), select the same tag in
both **Actions → Release → Run workflow → Use workflow from** and the `tag`
input. The gate binds that tag to the workflow commit; CI and both build jobs
then check out the immutable `github.sha`, even if the tag moves later. With the
CLI, pass the tag ref explicitly:

```sh
gh workflow run release.yml --ref v2.0.0-beta.1 -f tag=v2.0.0-beta.1
```

The [CLI defaults to the default branch](https://cli.github.com/manual/gh_workflow_run)
without `--ref`. Release refuses a different workflow ref or checkout commit so
its workflow `head_sha` and provenance describe the candidate's tag commit.
An existing draft for that tag is replaced; a published release is never
touched.

## Draft review and stable publication

Draft creation requires main CI for the exact release commit, both build/sign
jobs, the release security gate and every WebKit component shard. Components use
one retry (`--retry=1`) to tolerate an isolated runner failure.

For an urgent release, dispatch **Release** from the candidate tag with the same
`tag` input and set the boolean **`emergency`** input to `true`. This skips only
components; main CI, security, build and signing checks still gate the draft.
The generated release notes visibly state **EMERGENCY: Component tests were
skipped for this release.** Review that disclosure before publishing.

Install the draft's final DMG and Windows installer and review native behavior,
platform signing, updater signatures and provenance on the shipping platforms.
Hosted checks provide source/API coverage; retain useful device results with the
candidate commit and artifact hashes so a rebuild cannot be mistaken for the
bytes reviewed.

For a stable `vMAJOR.MINOR.PATCH`, dispatch **Publish stable draft** with the
existing annotated tag. It requires successful main-push CI and a successful
Release run from that tag for the same commit. The Release run has already gated
components, or recorded the explicit emergency bypass. The publisher downloads
the existing draft's assets and verifies the DMG, macOS updater archive and
Windows installer attestations against that commit and `release.yml` before
publishing. It never builds or replaces assets. Release and publication share a
same-tag workflow lock, and publication jobs serialize their latest-release check
and edit across tags. A stable draft becomes latest only when its canonical
semantic version is newer than the current latest stable release; equal or older
versions explicitly use `--latest=false`. An absent latest release (HTTP 404)
allows the first stable promotion; other lookup errors or malformed latest tags
stop publication. Maintainers can also publish
reviewed drafts through GitHub's release UI.

## Published assets

The website links `releases/latest/download/<name>`, so these names are a
contract:

| Asset | Purpose |
| --- | --- |
| `Zephium-macOS-arm64.dmg` | macOS download |
| `Zephium-macOS-arm64.app.tar.gz` + `.sig` | macOS updater payload |
| `Zephium-Windows-x64-setup.exe` + `.sig` | Windows download and updater payload |
| `latest.json` | Updater manifest (`darwin-aarch64[-app]`, `windows-x86_64[-nsis]`) |
| `SHA256SUMS` | Digests of every other asset |

Renaming does not invalidate an updater signature. Signatures bind the
release version, target (`windows-x86_64-nsis` or `darwin-aarch64-app`) and final bytes.
The updater rejects an unbound or mismatched signature.

## What the workflow verifies

- The tag is `v` + the `zephium-shell` version, valid semver, and
  `packaging/release.json` carries no competing version.
- `cargo xtask check-release-engine-security` passes.
- macOS: `codesign --verify --deep --strict`, the signing team is
  `APPLE_TEAM_ID`, Gatekeeper (`spctl`) accepts the app, the app and the DMG
  are notarized and stapled, the main executable's entitlements are exactly
  camera, location and microphone, and no other Mach-O carries any.
- Both updater signatures verify against the public key in
  `packaging/release.json`, and the asset set is exactly the one above.
- Build provenance is attested for the DMG, the updater archive and the
  installer (`gh attestation verify <file> --repo zephium-browser/Zephium`).

The macOS dSYM and Windows PDB are kept as workflow artifacts for 90 days.
Download them for any release you need to symbolicate later.

## Windows signing

SignPath integration is **inactive** until the accepted project's certificate is
issued and the owner completes the setup below. No signing request is sent while
all three configuration values are absent. Partial configuration fails the release;
drafts remain explicitly labelled unsigned
while setup is pending. No secret belongs in an untrusted PR job.

If the repository already holds a shared `SIGNPATH_API_TOKEN` for signing tests,
an owner may explicitly set Actions variable `SIGNPATH_RELEASE_MODE` to `unsigned`
while waiting for the production certificate. This keeps Windows drafts unsigned
without removing the test token. It is allowed only while
`SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_SIGNER_SUBJECT` and the forthcoming
`SIGNPATH_RELEASE_CERT_THUMBPRINT` are absent. Remove the
variable before configuring production signing; a stale unsigned mode alongside
any production setting fails the release. macOS signing and updater signatures
remain mandatory in this mode. With the variable unset, partial configuration
still fails rather than silently producing unsigned Windows assets.

The owner creates these exact SignPath resources:

- Project slug **`zephium`**, linked to the public
  `zephium-browser/Zephium` repository and GitHub.com Trusted Build System.
- Signing policy **`release-signing`**, using the issued production certificate,
  approved release submitters and human approval, restricted to this repository's
  `.github/workflows/release.yml`, protected `v*` tags and GitHub-hosted runners.
- Artifact configuration **`windows-nsis`**: a ZIP root (the upload-artifact
  envelope) containing exactly one PE `Zephium_*_x64-setup.exe`, with
  Authenticode signing and timestamping. NSIS is treated as a PE file; this signs
  the downloaded setup, and does not claim signatures on its embedded payload.
- Install the SignPath GitHub App and grant this repository access as required
  by SignPath's origin verification policy.

Then add repository Actions secrets **`SIGNPATH_API_TOKEN`** (a submitter token
restricted to the project/policy) and **`SIGNPATH_ORGANIZATION_ID`** (the UUID
from the dashboard), plus Actions variable **`SIGNPATH_SIGNER_SUBJECT`** with
the issued certificate's complete, exact X.500 Subject. Do not guess the subject
from the product name or activate using a test certificate. The existing updater
key secrets are still required independently.

The Windows job uploads `signpath-unsigned-windows-x64`, waits for approval,
verifies `Get-AuthenticodeSignature` is `Valid`, checks the exact subject and a
timestamp, then replaces the setup. Only afterwards does
`cargo run --locked -p xtask -- sign-windows-updater <setup> <version>`
regenerates the updater signature over the final bytes, binding the version and
target. This step also runs when SignPath is inactive; the draft job verifies
the signature against the configured public key. Signing failures never
fall back to unsigned assets. The action is pinned to verified v3.0 commit
`f6d04783b4569d051e0c80105fe66e82819d0092`.

The Windows job has a bounded 180-minute budget: up to 75 minutes for the build,
75 for the signing action, and 30 for setup and final verification/uploads. Within
the signing action, human approval waits at most 60 minutes, service availability
five minutes and download three minutes. Its explicit step cap bounds other
request/processing overhead; a signing timeout fails rather than falling back.

Before the first signed public release, qualify the exact downloaded setup on
a clean Windows device: expected publisher, trust chain, timestamp, final hash,
installation, updater signature and provenance. The accepted project and pending
certificate alone do not establish those results. Follow the
[SignPath GitHub integration](https://docs.signpath.io/trusted-build-systems/github)
and [artifact reference](https://docs.signpath.io/artifact-configuration/reference).

Until then, SmartScreen judges each installer by its own download reputation.
After publishing, submit `Zephium-Windows-x64-setup.exe` at
<https://www.microsoft.com/wdsi/filesubmission> as a software developer
("Incorrectly detected as malware/malicious" when it is flagged). Keep the
asset name and download URL unchanged between releases, and keep the bundle's
`publisher` at `Zephium`: Windows keys the per-user install by it.

## Recovery

- **Before publishing**, anything can be redone: delete the draft, fix the
  cause, and rerun. If the tagged source was wrong, delete and recreate the
  tag, or simply bump the version.
- **After publishing**, never replace assets, edit binaries, or delete the
  release or tag. Users and the updater may already hold those bytes. Fix
  forward with a higher version (`1.0.0-beta.2`).
- If the updater private key leaks, ship a release whose embedded key is new,
  signed with the old key, and treat it as a security incident.
