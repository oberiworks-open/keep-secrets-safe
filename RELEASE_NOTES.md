# KeepSecretsSafe

## v0.14.1

Released 2026-12-08.

### Licence

- From this release KeepSecretsSafe is licensed under Apache-2.0 instead of
  BSD-3-Clause. It keeps the same freedoms and adds an express patent grant. The
  copyright holder is OberiWorks Ltd and KeepSecretsSafe contributors, and the
  `NOTICE` file, now included in the release bundle, says so. Versions up to
  0.14.0 stay under BSD-3-Clause.
- Contributions now need a `Signed-off-by` line (`git commit -s`), the Developer
  Certificate of Origin. `CONTRIBUTING.md` explains it.

### Features

- `kss store delete` now says where the store's key file is, and that it was left
  in place. For a store on the old shared key it says other stores still use that
  file. `kss` never deletes a key file.

### Fixed

- Fixed `kssui` opening as a borderless panel that could not be resized and hid
  itself when you clicked away. If `kssui --panel` was already running, starting
  `kssui` without `--panel` now turns that panel into the ordinary window, with a
  frame, resizable, and staying open when focus moves.
