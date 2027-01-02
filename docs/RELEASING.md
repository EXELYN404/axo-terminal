# Releasing

Two artefacts ship from this repository, and they move on different clocks.

| Artefact | Where | Cadence |
| --- | --- | --- |
| Android APK | prerelease tagged `android` | every push to `main` |
| Desktop / server engine | releases tagged `vX.Y.Z` | when the engine changes |

## Android: one rolling prerelease

`.github/workflows/build-apk.yml` runs on every push to `main` and on any `v*`
tag. It publishes to the single prerelease named `android`, which means the
download URLs never change:

```
https://github.com/EXELYN404/axo-terminal/releases/download/android/axo-terminal-<version>.apk
https://github.com/EXELYN404/axo-terminal/releases/download/android/version.json
```

`version.json` is the contract the app reads at launch:

```json
{
  "versionName": "0.1.5",
  "versionCode": 6,
  "apk_url": "https://github.com/…/axo-terminal-0.1.5.apk",
  "size_bytes": 8607408,
  "sha256": "cb1ea62c…",
  "changelog": "Add Isolated Linux sandbox, in-app updates, and the release documentation"
}
```

- `versionCode` is `github.run_number`, so it rises on every build and the
  updater can always tell whether a newer build exists.
- `versionName` is the newest `v*` tag, or `0.1.<run_number>` when the repository
  has no tag yet.
- `changelog` is the head commit subject.

Android builds deliberately stay out of the `v*` namespace: a tag push would
otherwise move the desktop "latest" pointer to an APK.

### Signing

Every APK must carry the same certificate, or Android refuses to install the
update. The key lives in repository secrets:

| Secret | Contents |
| --- | --- |
| `AXO_KEYSTORE_BASE64` | the keystore, base64 encoded |
| `AXO_KEYSTORE_PASSWORD` | keystore password |
| `AXO_KEY_ALIAS` | key alias |
| `AXO_KEY_PASSWORD` | key password |

Losing them means every installed copy has to be uninstalled by hand. Check the
certificate after a release:

```bash
apksigner verify --print-certs axo-terminal-<version>.apk | head -3
```

## Desktop: a tag per engine release

```bash
cargo test --workspace
cargo build --release -p axo
git tag -a v0.1.6 -m "v0.1.6"
git push origin v0.1.6
```

The tag drives the workflow, which attaches the Linux binary to a new release
and makes it the repository's "latest".

## Retention

Keep the newest desktop release and the `android` prerelease. Delete anything
older once its successor is published:

```bash
gh release list --repo EXELYN404/axo-terminal
gh release delete v0.1.4 --repo EXELYN404/axo-terminal --yes --cleanup-tag
```

## Checklist before tagging

1. `cargo test --workspace` is green.
2. `cd web && npm run build`, then commit `web/dist` if it changed.
3. `README.md` states the version the release carries, and the footprint table
   still matches a fresh measurement.
4. `docs/ENGINE-PROVENANCE.md` lists any prompt or schema change made since the last
   tag.
5. The APK in the `android` release is signed with the certificate the previous
   build used.
