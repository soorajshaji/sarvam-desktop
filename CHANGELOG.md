# Changelog

All notable changes. Versions follow [semantic versioning](https://semver.org/).

## [0.1.0] - unreleased

First release as its own repository.

### Changed
- Studio is no longer copied into this repository. Desktop uses Sarvam Studio v0.1.0 (the
  `sarvam-studio-tauri` crate, the `sarvam-studio` npm package and the `sarvam-studio` server) and
  sarvam-sdk v0.1.0, pinned to release tags.
- The API key's keychain entry is now `sarvam` / `api-key`. A key saved under `sarvam-desktop` is copied
  there on first start, so nobody has to enter it again.
- `pnpm mock` and `pnpm dev:mock` install the mock server from sarvam-sdk.
