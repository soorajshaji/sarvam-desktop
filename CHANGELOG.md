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
- The app identifier is now `io.github.soorajshaji.sarvamdesktop` (was `ai.sarvam.desktop`).

### Upgrading
- Windows sees this as a new app: install it, then uninstall the old "Sarvam Desktop" from Settings > Apps.
  Chats, settings and the API key are kept (they live in `~/.sarvam` and the keychain). The sidebar,
  Chat/Studio view, plan/edit mode and approval choice go back to their defaults once.
