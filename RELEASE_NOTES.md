# KeepSecretsSafe

## v0.15.0

### Before you upgrade

- A git-backed store whose branch tracks a remote now syncs by itself: it
  pushes when the store locks, or at once for a change made while locked, and
  pulls when it is unlocked. Commits you have not pushed yet go with the first
  of these. To keep a store local, remove its branch's upstream
  (`kss git branch --unset-upstream`).
- While one machine has a shared store unlocked, it is read-only on the others.

### Features

- add a website and a curl installer (ticket 008)
- push a shared store on lock and pull it on unlock
- only one machine at a time can change a shared store
- kssui on macOS, packaged and released as an application
- share a git-backed store between Linux and macOS
- run kss on macOS
- choose how long to keep the store unlocked (ticket 040)
- type a password by hand, with Edit and an optional field in New
- Passwords and Notes tabs, overlay for a shown password
- open the window at 1648 by 1031
- Passwords and Notes regions in the window
- passwords and notes in a secret, generator and history backend

### Fixes

- a commit made from kssui finds kss for the pre-commit hook
- lock the key's memory in a way that works under the default limit (ticket 015)

