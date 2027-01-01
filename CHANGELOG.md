# KeepSecretsSafe

All notable changes to this project are documented in this file,
grouped by release and referenced by short commit SHA.

## v0.15.1, 2027-01-01 ([1cd204d](https://github.com/oberiworks-open/keep-secrets-safe/commit/1cd204d))

### Bug Fixes

- install the macOS app into /Applications (ticket 043) ([1cd204d](https://github.com/oberiworks-open/keep-secrets-safe/commit/1cd204da605db343451b8a1cfa4e95741b729a79))

## v0.15.0, 2026-12-31 ([7643165](https://github.com/oberiworks-open/keep-secrets-safe/commit/7643165))

### Features

- add a website and a curl installer (ticket 008) ([1afb8ca](https://github.com/oberiworks-open/keep-secrets-safe/commit/1afb8ca8f4bd9509dd0a980d91299d904f29a8fa))
- push a shared store on lock and pull it on unlock ([b01f7fc](https://github.com/oberiworks-open/keep-secrets-safe/commit/b01f7fceddfb0d41646ef772b1c7239ed2944c7f))
- only one machine at a time can change a shared store ([dd4a89f](https://github.com/oberiworks-open/keep-secrets-safe/commit/dd4a89f0729e42f3681d66c49df0828123665195))
- kssui on macOS, packaged and released as an application ([d32d5b1](https://github.com/oberiworks-open/keep-secrets-safe/commit/d32d5b151a9b2e59e02e8771d0078453028768c8))
- share a git-backed store between Linux and macOS ([dfdd0ac](https://github.com/oberiworks-open/keep-secrets-safe/commit/dfdd0acee4133b603620136a11ab481bb5e9d121))
- run kss on macOS ([865694b](https://github.com/oberiworks-open/keep-secrets-safe/commit/865694b084a910fe17cafb6d753bdd6c96d19654))
- choose how long to keep the store unlocked (ticket 040) ([cf8859d](https://github.com/oberiworks-open/keep-secrets-safe/commit/cf8859d7279c4f8a169f5a7cc29f9b999985be18))
- type a password by hand, with Edit and an optional field in New ([d4fd35f](https://github.com/oberiworks-open/keep-secrets-safe/commit/d4fd35fa9a322eba4eeedca48b5201e52bb3932b))
- Passwords and Notes tabs, overlay for a shown password ([36f78df](https://github.com/oberiworks-open/keep-secrets-safe/commit/36f78df1365fe4cb44ca48fc5624b2c6281bf8bd))
- open the window at 1648 by 1031 ([8f5bc7c](https://github.com/oberiworks-open/keep-secrets-safe/commit/8f5bc7c56eaa473ccda8958e178f4d70366d83e3))
- Passwords and Notes regions in the window ([dc789f8](https://github.com/oberiworks-open/keep-secrets-safe/commit/dc789f83df660237a18967d794f5f9b4d542b5ff))
- passwords and notes in a secret, generator and history backend ([0d37bac](https://github.com/oberiworks-open/keep-secrets-safe/commit/0d37bac283ce53c94563bf501ec68ceecdb05f29))

### Bug Fixes

- a commit made from kssui finds kss for the pre-commit hook ([e258ede](https://github.com/oberiworks-open/keep-secrets-safe/commit/e258edec17897a68e70062dee0c8121e30c770f9))
- lock the key's memory in a way that works under the default limit (ticket 015) ([979c1e9](https://github.com/oberiworks-open/keep-secrets-safe/commit/979c1e9824a88ec5eee068b299c606827f7de221))

### Other Changes

- one writer at a time for a shared store ([b946da6](https://github.com/oberiworks-open/keep-secrets-safe/commit/b946da6f294ccdef7d421c4b4354ca0dc9e799c8))
- installing and using Keep Secrets Safe on macOS ([78c012e](https://github.com/oberiworks-open/keep-secrets-safe/commit/78c012e27583956f62ec96a08905b2a7225fc449))
- kss on macOS and sharing a store with Linux ([4629baa](https://github.com/oberiworks-open/keep-secrets-safe/commit/4629baafc656be9d9711d4ef07adf149c9fc8bb4))
- build, test and release kss on macOS ([b59093c](https://github.com/oberiworks-open/keep-secrets-safe/commit/b59093c7d5b265812f75eb9a9d41ab240305f708))
- passwords and notes in kssui, and the file format ([ca794b2](https://github.com/oberiworks-open/keep-secrets-safe/commit/ca794b23d8881778f0b7839a0d9a2cc2d8856f7e))

## v0.14.0, 2026-12-06 ([3652199](https://github.com/oberiworks-open/KeepSecretsSafe/commit/3652199))

### Features

- each new store gets a key and passphrase of its own; `kss init` and `kss store add` print the locked key file with a backup reminder; `kss unlock` opens the chosen store, `kss status` says which is open, and `kssui` unlocks the store picked on its locked screen. Stores made before keep the shared key ([3b7351b](https://github.com/oberiworks-open/KeepSecretsSafe/commit/3b7351b))
- a key file is never overwritten, so `kss init` stops when `KSS_IDENTITY` points at one that exists ([3b7351b](https://github.com/oberiworks-open/KeepSecretsSafe/commit/3b7351b))

### Other Changes

- release notes for 0.14.0 ([eab4af9](https://github.com/oberiworks-open/KeepSecretsSafe/commit/eab4af9))
- add the release notes reorder to the changelog ([d1fb6b2](https://github.com/oberiworks-open/KeepSecretsSafe/commit/d1fb6b2))
- link the commit SHAs in the changelog ([636e4e6](https://github.com/oberiworks-open/KeepSecretsSafe/commit/636e4e6))
- list every commit in the changelog, with a version on each release ([656bec7](https://github.com/oberiworks-open/KeepSecretsSafe/commit/656bec7))

## v0.13.0, 2026-12-05 ([e8f72a1](https://github.com/oberiworks-open/KeepSecretsSafe/commit/e8f72a1))

### BREAKING CHANGES

- `kss edit` asks before replacing a secret you changed, so a script with no terminal that changes one now needs `--yes` or `-y` ([a9dd1ec](https://github.com/oberiworks-open/KeepSecretsSafe/commit/a9dd1ec))

### Features

- kss edit asks before replacing a secret you changed ([a9dd1ec](https://github.com/oberiworks-open/KeepSecretsSafe/commit/a9dd1ec))

### Other Changes

- put breaking changes at the top of the 0.13.0 release notes ([df915e2](https://github.com/oberiworks-open/KeepSecretsSafe/commit/df915e2))
- add the code owners removal to the 0.13.0 changelog ([092c1c9](https://github.com/oberiworks-open/KeepSecretsSafe/commit/092c1c9))
- date the 0.13.0 release notes and mark the breaking change ([6db86a8](https://github.com/oberiworks-open/KeepSecretsSafe/commit/6db86a8))
- put the code owners change back in the 0.13.0 changelog ([56164bc](https://github.com/oberiworks-open/KeepSecretsSafe/commit/56164bc))
- leave the code owners change out of the 0.13.0 changelog ([f7608c2](https://github.com/oberiworks-open/KeepSecretsSafe/commit/f7608c2))
- release notes for 0.13.0 ([58ec841](https://github.com/oberiworks-open/KeepSecretsSafe/commit/58ec841))
- remove MrDClaudeBot from code owners ([38421c6](https://github.com/oberiworks-open/KeepSecretsSafe/commit/38421c6))
- add oberijoe as a code owner ([83584c0](https://github.com/oberiworks-open/KeepSecretsSafe/commit/83584c0))

## v0.12.0, 2026-12-04 ([429de60](https://github.com/oberiworks-open/KeepSecretsSafe/commit/429de60))

### Features

- kssui picks the store from a drop-down at unlock, and is called Keep Secrets Safe ([d24b5f5](https://github.com/oberiworks-open/KeepSecretsSafe/commit/d24b5f5))

### Other Changes

- release notes for 0.12.0 ([d7eef18](https://github.com/oberiworks-open/KeepSecretsSafe/commit/d7eef18))

## v0.11.0, 2026-12-04 ([df119fd](https://github.com/oberiworks-open/KeepSecretsSafe/commit/df119fd))

### Features

- choose a store in kssui, before or after unlocking ([8e0e4ca](https://github.com/oberiworks-open/KeepSecretsSafe/commit/8e0e4ca))

### Bug Fixes

- kssui opens the store KSS_STORE names ([42e9fe2](https://github.com/oberiworks-open/KeepSecretsSafe/commit/42e9fe2))

### Other Changes

- release notes for 0.11.0 ([4de95fa](https://github.com/oberiworks-open/KeepSecretsSafe/commit/4de95fa))

## v0.10.2, 2026-12-04 ([bb95ccd](https://github.com/oberiworks-open/KeepSecretsSafe/commit/bb95ccd))

### Bug Fixes

- kssui's theme choice is readable: buttons in place of the dropdown ([1541d19](https://github.com/oberiworks-open/KeepSecretsSafe/commit/1541d19))
- kssui's start page matches the header and sidebar ([7102bab](https://github.com/oberiworks-open/KeepSecretsSafe/commit/7102bab))

### Other Changes

- release notes for 0.10.2 ([c11080a](https://github.com/oberiworks-open/KeepSecretsSafe/commit/c11080a))

## v0.10.1, 2026-12-04 ([0920aad](https://github.com/oberiworks-open/KeepSecretsSafe/commit/0920aad))

### Bug Fixes

- kssui's boxes have labels, its confirmation is a real dialog, and messages are announced ([f50b501](https://github.com/oberiworks-open/KeepSecretsSafe/commit/f50b501))
- kssui's Light theme uses a darker sky blue, with WCAG contrast ([4272347](https://github.com/oberiworks-open/KeepSecretsSafe/commit/4272347))

### Other Changes

- release notes for 0.10.1 ([b8bd022](https://github.com/oberiworks-open/KeepSecretsSafe/commit/b8bd022))

## v0.10.0, 2026-12-04 ([92349c7](https://github.com/oberiworks-open/KeepSecretsSafe/commit/92349c7))

### Features

- kssui has colour themes: Light, Dark, High contrast and Follow system ([04d2b64](https://github.com/oberiworks-open/KeepSecretsSafe/commit/04d2b64))

### Other Changes

- release notes for 0.10.0 ([2c5a683](https://github.com/oberiworks-open/KeepSecretsSafe/commit/2c5a683))

## v0.9.1, 2026-12-04 ([cec79d9](https://github.com/oberiworks-open/KeepSecretsSafe/commit/cec79d9))

### Bug Fixes

- install.sh refreshes the icon cache, so kssui's padlock shows in the dock ([a8b8270](https://github.com/oberiworks-open/KeepSecretsSafe/commit/a8b8270))

### Other Changes

- release notes for 0.9.1 ([a18000f](https://github.com/oberiworks-open/KeepSecretsSafe/commit/a18000f))

## v0.9.0, 2026-12-03 ([df9de3a](https://github.com/oberiworks-open/KeepSecretsSafe/commit/df9de3a))

### Features

- release archives are named with their version ([17e4366](https://github.com/oberiworks-open/KeepSecretsSafe/commit/17e4366))

### Other Changes

- release notes for 0.9.0 ([a4fe917](https://github.com/oberiworks-open/KeepSecretsSafe/commit/a4fe917))

## v0.8.0, 2026-12-03 ([e182857](https://github.com/oberiworks-open/KeepSecretsSafe/commit/e182857))

### Features

- install.sh gives kssui a launcher entry and a padlock icon in the dock ([7f93319](https://github.com/oberiworks-open/KeepSecretsSafe/commit/7f93319))
- kssui remembers its window's size and position ([27daddd](https://github.com/oberiworks-open/KeepSecretsSafe/commit/27daddd))

### Bug Fixes

- the selected secret in kssui stays readable in dark mode ([b851354](https://github.com/oberiworks-open/KeepSecretsSafe/commit/b851354))

### Other Changes

- release notes for 0.8.0 ([9320a19](https://github.com/oberiworks-open/KeepSecretsSafe/commit/9320a19))

## v0.7.0, 2026-12-03 ([90bc5a4](https://github.com/oberiworks-open/KeepSecretsSafe/commit/90bc5a4))

### Features

- one release archive with kss, kssui, the release notes and an uninstall script ([84fc574](https://github.com/oberiworks-open/KeepSecretsSafe/commit/84fc574))

### Bug Fixes

- kssui's Edit button works without Reveal, and Save and Cancel stay in sight ([e27e03d](https://github.com/oberiworks-open/KeepSecretsSafe/commit/e27e03d))

### Other Changes

- release notes for 0.7.0 ([b6bd2a6](https://github.com/oberiworks-open/KeepSecretsSafe/commit/b6bd2a6))

## v0.6.1, 2026-12-02 ([19ca197](https://github.com/oberiworks-open/KeepSecretsSafe/commit/19ca197))

### Bug Fixes

- kssui no longer rebuilds its screen every second, which emptied the passphrase box ([7e9e1de](https://github.com/oberiworks-open/KeepSecretsSafe/commit/7e9e1de))

### Other Changes

- release notes for 0.6.1 ([93434cc](https://github.com/oberiworks-open/KeepSecretsSafe/commit/93434cc))
- name the release notes branch release/X-Y-Z, not with dots ([962c350](https://github.com/oberiworks-open/KeepSecretsSafe/commit/962c350))

## v0.6.0, 2026-12-02 ([c5c6186](https://github.com/oberiworks-open/KeepSecretsSafe/commit/c5c6186))

### Features

- kssui --version and --help, the same version as kss ([ed3e875](https://github.com/oberiworks-open/KeepSecretsSafe/commit/ed3e875))

### Other Changes

- let the release builds upload, and let cleanup find the repository ([4b7d3d1](https://github.com/oberiworks-open/KeepSecretsSafe/commit/4b7d3d1))
- release notes for 0.6.0 ([edee9ba](https://github.com/oberiworks-open/KeepSecretsSafe/commit/edee9ba))
- contributing guide, conventional commits and how a release is made ([747d964](https://github.com/oberiworks-open/KeepSecretsSafe/commit/747d964))
- release from a committed RELEASE_NOTES.md, all builds or nothing ([f80c51a](https://github.com/oberiworks-open/KeepSecretsSafe/commit/f80c51a))
- build, test and release kssui in CI (ticket 006) ([c0efd5e](https://github.com/oberiworks-open/KeepSecretsSafe/commit/c0efd5e))
- kssui --panel, a tray icon and a small panel, and one kssui at a time (ticket 006) ([569f643](https://github.com/oberiworks-open/KeepSecretsSafe/commit/569f643))
- add, edit, rename and delete secrets in kssui, with confirmation (ticket 006) ([12e0acb](https://github.com/oberiworks-open/KeepSecretsSafe/commit/12e0acb))
- kssui, a desktop window that unlocks the store and lists its secrets (ticket 006) ([9440cf4](https://github.com/oberiworks-open/KeepSecretsSafe/commit/9440cf4))
- unlock with a passphrase the caller already has, for kssui (ticket 006) ([6bfc00a](https://github.com/oberiworks-open/KeepSecretsSafe/commit/6bfc00a))
- move add, delete and rename into a shared ops module (ticket 006) ([495eb9c](https://github.com/oberiworks-open/KeepSecretsSafe/commit/495eb9c))
- split kss into a library and the CLI so kssui can share it (ticket 006) ([06e3b71](https://github.com/oberiworks-open/KeepSecretsSafe/commit/06e3b71))

## v0.5.1, 2026-12-01 ([7edce93](https://github.com/oberiworks-open/KeepSecretsSafe/commit/7edce93))

### Bug Fixes

- read a key file whose line breaks were lost in a password manager (ticket 022) ([c1a7b76](https://github.com/oberiworks-open/KeepSecretsSafe/commit/c1a7b76))

### Other Changes

- say --git is a local repository only, and how to add a private remote (ticket 021) ([07c4f82](https://github.com/oberiworks-open/KeepSecretsSafe/commit/07c4f82))

## v0.5.0, 2026-12-01 ([710427b](https://github.com/oberiworks-open/KeepSecretsSafe/commit/710427b))

### Features

- kss store and kss secret commands (ticket 020) ([cc40ccf](https://github.com/oberiworks-open/KeepSecretsSafe/commit/cc40ccf))

## v0.4.1, 2026-11-30 ([d81d3f5](https://github.com/oberiworks-open/KeepSecretsSafe/commit/d81d3f5))

### Bug Fixes

- seal the key file at a fixed scrypt cost so kss can always open it (ticket 019) ([9c8173a](https://github.com/oberiworks-open/KeepSecretsSafe/commit/9c8173a))

## v0.4.0, 2026-11-30 ([5c01ccf](https://github.com/oberiworks-open/KeepSecretsSafe/commit/5c01ccf))

### Features

- a second store reuses your key, and stores never land in the current folder (ticket 017) ([848432d](https://github.com/oberiworks-open/KeepSecretsSafe/commit/848432d))

## v0.3.1, 2026-11-30 ([cad667e](https://github.com/oberiworks-open/KeepSecretsSafe/commit/cad667e))

### Bug Fixes

- kss init --git works on an existing store (ticket 016) ([2f8352c](https://github.com/oberiworks-open/KeepSecretsSafe/commit/2f8352c))

## v0.3.0, 2026-11-30 ([7794547](https://github.com/oberiworks-open/KeepSecretsSafe/commit/7794547))

### Features

- kss mv renames or moves a file or folder, never overwriting (ticket 014) ([18db604](https://github.com/oberiworks-open/KeepSecretsSafe/commit/18db604))

## v0.2.0, 2026-11-30 ([0a8facc](https://github.com/oberiworks-open/KeepSecretsSafe/commit/0a8facc))

### Features

- one passphrase-protected store that locks on screen lock and sleep (ticket 013) ([05afa45](https://github.com/oberiworks-open/KeepSecretsSafe/commit/05afa45))

### Other Changes

- README section for using one store on several machines (ticket 013) ([9838d2b](https://github.com/oberiworks-open/KeepSecretsSafe/commit/9838d2b))
- stop recommending a backup key (ticket 004) ([ad8ad8a](https://github.com/oberiworks-open/KeepSecretsSafe/commit/ad8ad8a))
- point Cargo.toml repository at oberiworks-open ([5308774](https://github.com/oberiworks-open/KeepSecretsSafe/commit/5308774))

## v0.1.0, 2026-11-30 ([5467ee0](https://github.com/oberiworks-open/KeepSecretsSafe/commit/5467ee0))

### Other Changes

- license holder is OberiWorks and KeepSecretsSafe contributors (ticket 007) ([4fd0407](https://github.com/oberiworks-open/KeepSecretsSafe/commit/4fd0407))
- cargo fmt store.rs ([889021b](https://github.com/oberiworks-open/KeepSecretsSafe/commit/889021b))
- CI and release workflows for Linux amd64 and arm64 ([0989a66](https://github.com/oberiworks-open/KeepSecretsSafe/commit/0989a66))
- cargo fmt ([81640f8](https://github.com/oberiworks-open/KeepSecretsSafe/commit/81640f8))
- Initial implementation ([73bb788](https://github.com/oberiworks-open/KeepSecretsSafe/commit/73bb788))
- Initial commit ([f26ee8a](https://github.com/oberiworks-open/KeepSecretsSafe/commit/f26ee8a))
