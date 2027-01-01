# KeepSecretsSafe

`kss` keeps secrets, codes and notes in one encrypted store on your own
machine. You choose a passphrase when you create the store, and opening it
takes that passphrase and a key file that `kss init` makes for you. Neither
is any use without the other, so a copy of the store on its own (a git
remote, a stolen backup) opens nothing.

The store stays open for 15 minutes after you unlock it, and locks sooner if
the screen locks or the machine sleeps or shuts down.

`kss` runs on Linux and macOS, and one git-backed store can be
[shared between them](#use-on-more-than-one-machine). See [On macOS](#on-macos)
for what differs there.

Encryption uses the Rust [`age`](https://crates.io/crates/age) crate built
into `kss`. There is no `age` program to install.

## Install

On Linux or macOS:

```bash
curl -fsSL https://oberiworks-open.github.io/keep-secrets-safe/install.sh | bash
```

It downloads the latest release, checks its SHA-256 and runs the `install.sh`
inside. Add `-s -- --version X.Y.Z` or `-s -- --bin-dir DIR` after `bash` to
choose, or `-s -- --uninstall` to remove it.

```bash
cargo install --path .
```

Or download `keepsecretssafe-<version>-<arch>-linux.tar.gz` from the
[releases](https://github.com/oberiworks-open/keep-secrets-safe/releases). It
holds `kss` and `kssui` of the same version, the release notes, `install.sh`
and `uninstall.sh`:

```bash
tar -xzf keepsecretssafe-<version>-x86_64-linux.tar.gz
cd keepsecretssafe-<version>
./install.sh               # or: ./install.sh --bin-dir ~/bin
```

It installs over the `kss` already on your PATH, else into `~/.local/bin`, and
adds kssui, with its padlock icon, to your launcher and dock.

## On macOS

Download `keepsecretssafe-<version>-<arch>-macos.tar.gz` (`aarch64` for Apple
silicon, `x86_64` for Intel), unpack it and run `./install.sh`. It puts `kss`
in `~/.local/bin` (or over the one on your `PATH`; `--bin-dir` chooses) and
**Keep Secrets Safe** (`kssui`) in `/Applications`, or in `~/Applications` if
your account cannot write there. `./uninstall.sh` removes
both and keeps your store, key and settings. `cargo install --path .` builds
`kss` alone.

The binaries are not signed by Apple, so copies from an archive downloaded with
a browser are quarantined; `install.sh` prints the `xattr` command that lets
them run.

The commands, the store and the key file are the same as on Linux, in the same
places (`~/.local/share` and `~/.config`). These differ:

- **The window** has its own `kss` inside the app. For the tray panel, run
  `open -a "Keep Secrets Safe" --args --panel`. An app opened from Finder does
  not see variables from your shell's start-up files, such as `KSS_STORE`:
  choose the store on the locked screen.
- **The unlock agent's socket** is in your private per-user temporary folder,
  as macOS has no `XDG_RUNTIME_DIR`.
- **Locking.** It locks before the machine sleeps, and when the screen locks.
  A `kss unlock` made over ssh cannot see the screen lock: it locks on sleep
  and on its timer.
- **`kss edit` needs `--tmp-ok`.** macOS has no RAM-backed temporary folder,
  so the decrypted copy is on disk, readable by you only, while the editor is
  open. It is removed afterwards, but removing a file does not wipe the disk:
  keep FileVault on.

## Uninstall

```bash
./uninstall.sh --dry-run   # list what would go
./uninstall.sh             # or: ./uninstall.sh --bin-dir ~/.local/bin
```

It removes `kss`, `kssui`, the launcher entry and the icon, and keeps your
store, key and settings. For a copy installed with `cargo install`, use
`cargo uninstall keepsecretssafe kssui`.

## kssui, the desktop window

`kssui` is a window onto the same store: unlock it with your passphrase, see
and search your secrets, reveal one, and add, edit, rename or delete them. It
uses the same unlock agent as `kss`, so unlocking in one unlocks both, and
`kss lock` locks the window. Editing a secret and deleting one each ask first.

```bash
kssui            # an ordinary window
kssui --panel    # a small panel behind a tray icon
kssui --version  # the same version as kss --version
```

The window reopens at the size you left it, and in the same place on X11.
Wayland does not let an application choose where its window goes. The panel is
not affected.

The window uses the Light theme, white and dark sky blue. At the foot of the list
(or on the locked screen) you can choose "Dark", "High contrast" or "Follow
system", which is Light or Dark as your system is set. The choice is
remembered.

"Keep unlocked for" on the locked screen sets how long this unlock lasts, from
5 minutes to 8 hours. It applies once and is not saved. "Default" uses
`KSS_LOCK_AFTER` or `lock_after`, else 15 minutes (see
[Unlock and lock](#unlock-and-lock)). The screen locking or the machine
sleeping still locks the store early.

When you have more than the default store, the locked screen has a drop-down
to choose one. The header shows which is open; to change it, lock and choose
again. kssui starts with the one `KSS_STORE` names (a store name or a full
path), else the one you chose last, else the default.
Make, rename and delete stores with
`kss store`. An app started from the dock or launcher does not see
variables set in your shell's start-up files; to give it one, put
`KSS_STORE=OberiWorks` in `~/.config/environment.d/kss.conf` and log in again.

`kssui --panel` starts hidden. Use the tray icon's menu to show or hide the
panel, see whether the store is locked, lock it, or quit. The panel hides on
Esc or when you click elsewhere, and does not lock the store. A second
`kssui` brings the running one forward instead of starting another.

On GNOME the tray icon needs the AppIndicator extension (Ubuntu has it on).
Without a tray, `kssui --panel` opens the ordinary window instead. On Linux a
tray icon can only show a menu, not react to a click, so the panel is shown
from the menu.

`kssui` starts the unlock agent through `kss`, so keep the two together and
on the same version: the release archive holds both. From source (needs the Tauri system libraries for
your distribution, and [Trunk](https://trunkrs.dev)):

```bash
(cd kssui/ui && trunk build --release)
cargo install --path . && cargo install --path kssui
```

### Passwords and notes in kssui

An open secret has two tabs. **Notes** is the text you have always had,
behind Reveal and Edit. **Passwords** has a generator (letters, numbers, and
special characters: none, safe `- _ . ~`, or all; a length of 8 to 128; an
option to leave out look-alikes such as `0 O 1 l I`) and a **New** button that
asks for a name and saves the password on show. Each password has Show, Copy,
Update and Delete, and History when the store is under git. Update and Delete
ask first, and Undo is offered until you close the secret. Copy clears the
clipboard after 30 seconds if it still holds the password. A clipboard
manager may keep its own copy.

Passwords are kept in the same file as the notes, so `kss show`, `kss edit`
and git all keep working. A secret whose text starts with the line
`kss-passwords: v1` is read as passwords and then notes:

```text
kss-passwords: v1
password.github: <value>
password.bank: <value>
kss-notes:
<the notes, exactly as written>
```

Any secret that does not start with that line is all notes and is never
changed by looking at it. A name has no `:` or line break, and a value is one
line. A block the window cannot read is shown as it is and not edited there;
use `kss edit`. Deleting the last password removes the block. A deleted or
replaced password stays in git history, and is lost for good where the store
is not under git. There are no one-time codes (TOTP) in kss, on purpose:
keeping them beside the passwords they protect defeats their point.

## Start

```bash
kss init                 # asks you to choose a passphrase
kss unlock               # asks for it, then the store stays open for 15 minutes
kss edit notes/servers   # write a note (opens $VISUAL / $EDITOR)
kss ls
kss show notes/servers
```

**Two things to keep safe:**

- **The passphrase.** There is no way to recover a forgotten one. Keep it in
  your password manager or write it down somewhere safe. It must be at least
  8 characters, because it protects the key file.
- **The key file**, which every store has of its own, in
  `~/.config/keepsecretssafe/keys/` (named for the store's public key). `kss
  init` and `kss store add` print it, and where it is, when they make it.
  **Back it up as soon as you have made a store**, for example in a password
  manager, and [check the copy restores](#test-your-backup). Without it the
  store cannot be opened, even with the right passphrase. A copy is safe to
  keep because it is locked with your passphrase. Stores made before version
  0.14 share one key file, `~/.config/keepsecretssafe/identity`; it keeps
  working, and it is the one to back up for those.

The store is the directory `~/.local/share/keepsecretssafe/` (mode 0700).
To use it on another machine, copy the store directory and the key file, then
type the passphrase. This works between Linux and macOS. For a second store, see [More than one store](#more-than-one-store).

### Test your backup

A backup you have not restored is a guess. Do this once after you make it, in
a scratch folder, using a **copy** of the store and the key file **from your
backup**, with the settings that would otherwise find your real key and your
unlocked store switched off:

```bash
kss lock                                   # so your real unlock can't answer for the test
mkdir -p ~/kss-restore-test && cd ~/kss-restore-test
# save the key file from your backup here as ./identity-from-backup, then:
chmod 600 identity-from-backup
cp -r ~/.local/share/keepsecretssafe ./store
(
  export KSS_IDENTITY=$PWD/identity-from-backup
  export XDG_RUNTIME_DIR=$(mktemp -d /tmp/kssr.XXXXXX)   # no agent from your real setup
  export XDG_CONFIG_HOME=$PWD/nocfg                      # so the usual key file isn't found
  kss secret show --store $PWD/store NAME | sha256sum    # asks for the passphrase
)
kss show NAME | sha256sum                                # the same secret from your real store
cd ~ && rm -rf ~/kss-restore-test /tmp/kssr.*
```

Use any secret from `kss ls` for `NAME`. The two hashes match when the backup
works, and no secret is printed. For a fuller test, repeat it on another
computer with the store cloned from a remote.

**Where to keep the key file.** It is a few lines of text, and a password
manager can change those on the way in. A single-line field turns each line
break into a space, for example. kss reads a key file that has lost its line
breaks, or has Windows line endings or stray indentation, so that alone no
longer stops a restore. Even so, prefer a place that keeps the file as it is:
a file attachment, or a note field that keeps line breaks. To keep it in a
one-line field, turn it into one line first and turn it back to restore:

```bash
KEY=~/.config/keepsecretssafe/keys/age1...             # the store's key file
base64 -w0 "$KEY"                                      # keep this text
printf '%s' 'THE TEXT' | base64 -d > "$KEY"
chmod 600 "$KEY"
```

## How it works

`kss init` and `kss store add` make a random key for the new store and write
it to a key file of its own, locked with your passphrase (age's scrypt, the
same as `age -p`). The store keeps only the key's public half, in
`.kss/recipient`, and each file you add is encrypted to it. So adding a file
never asks for the passphrase, and opening one needs both the key file and the
passphrase. kss finds a store's key file from that public half, so renaming a
store loses nothing. A key file is never overwritten.

`kss passwd` changes the key file's passphrase. It does not re-encrypt your
files, so if you change it because the old one leaked, anyone holding an old
copy of the key file and the old passphrase can still open files made before.
Back up the key file again after changing it.

## Stores and secrets

A **store** is a container: a folder that holds zero or more **secrets**,
each one an encrypted file. `kss store` manages the containers and
`kss secret` manages what is in them.

```bash
kss store list                      # the default store and every named store
kss store add OberiWorks            # a new, empty store (add --git for a git repo)
kss store rename OberiWorks work    # not the default store
kss store delete work               # only an empty store; never the default

kss secret list                     # the secrets in the default store
kss secret add notes.txt work/notes --store OberiWorks
kss secret show work/notes --store OberiWorks
```

`kss secret` works on the default store unless you pass `--store NAME`. The
short forms `kss ls`, `kss show` and `kss edit` mean the same as
`kss secret list`, `show` and `edit`.

- **The default store** is `~/.local/share/keepsecretssafe`. It is made by
  `kss init`, and it can't be renamed or deleted.
- **A named store** (no slashes in the name, and not `default`) lives in
  `~/.local/share/keepsecretssafe-stores/NAME`. `kss store list` shows each
  with how many secrets it holds, and whether it is under git.
- **Deleting a store** only works when it holds no secrets. Delete or move
  them first. It asks you to confirm, since it also removes the store's git
  history. Pass `--yes` to skip the question in a script. The store's key
  file is never deleted: kss says where it is, so you can delete it yourself
  once no copy of the store is needed.
- **A store at a full path** (`--store /mnt/usb/secrets`, or `~/secrets`)
  works with every `kss secret` command, but `kss store` doesn't list,
  rename or delete it. A relative path such as `secrets` or `./work` is
  refused rather than put in whatever folder you are in, so stores don't end
  up scattered around your disk. `kss init` and `kss store add` also refuse a
  folder that already has other things in it.

Every new store gets a key of its own, so a leaked key file and passphrase
opens one store and not the others. `kss store add` asks for a passphrase for
it: type a new one, or one you already use (then one passphrase opens several
stores, but each still needs its own key file). It prints the key file and where
it is, and you back that up. Each store you make adds a key file to back up.

`kss unlock` opens one store, the one `--store` or `KSS_STORE` chooses, and
`kss status` says which. The agent holds one key at a time: to open a store
with a different key, `kss lock` first (`kssui` swaps keys when you unlock
another store in its window). Stores made before 0.14 still share the old key
file, so unlocking one of them opens the others that share it. Nothing needs
migrating.

Set `KSS_STORE=OberiWorks` to make another store the default for a shell.
`kss store` ignores it, since it works on names.

## Unlock and lock

```bash
kss unlock                 # asks for the passphrase; locks after 15 minutes
kss unlock --timeout 1h
kss status                 # "unlocked; locks in 12m 03s", or "locked"
kss lock                   # lock now
```

While the store is locked, any command that needs to open a file asks for
the passphrase itself.

`kss unlock` starts a small background agent, like ssh-agent, that holds the
store's key in memory. The agent locks, forgets the key and exits when the
first of these happens:

- **15 minutes pass.** The time counts from when you unlocked, not from last
  use, so using the store does not extend it.
- **The screen locks.** GNOME's lock screen, and other desktops that use the
  freedesktop screensaver service, or `loginctl lock-session`.
- **The machine goes to sleep or starts shutting down.**
- You run `kss lock`.

To change the 15 minutes, set `KSS_LOCK_AFTER=30m` or put this in
`~/.config/keepsecretssafe/config.toml`:

```toml
lock_after = "30m"
```

`--timeout` takes priority over both. Durations are written like `90s`,
`15m`, `1h`, or as a plain number of minutes.

The agent listens on a socket in `$XDG_RUNTIME_DIR/kss/` that only you can
open, and it never hands the key out: other `kss` commands send it an
encrypted file and get the plaintext back. While it is running, any process
of yours can do the same. That is the trade-off ssh-agent makes, and the
timeout limits it. The agent can't be inspected with ptrace and doesn't write
core dumps.

**What is and is not kept out of swap.** The agent locks the memory that holds
the key (a page or two, so it fits under the default `ulimit -l`). It does not
lock all of its memory: a secret being decrypted, and short-lived copies made
while decrypting, are not covered, so they could reach swap in principle. If the
system refuses to lock the key's memory, `kss unlock` still unlocks and warns
you. Encrypted swap, or a higher `ulimit -l`, covers it.

The screen-lock, sleep and shutdown signals come from D-Bus (logind and the
desktop's screensaver service). Where there is no D-Bus, such as over ssh,
only the timer applies.

## Import from GNOME Secrets

GNOME Secrets keeps its data in a KeePass `.kdbx` database. `kss import`
reads it with `keepassxc-cli` (from the `keepassxc` package), which asks for
the database's password, and writes each entry as its own encrypted file. The
export stays in memory and is never written to disk.

```bash
kss import ~/Passwords.kdbx                      # into gnome-secrets/<group>/<title>
kss import ~/Passwords.kdbx --prefix old/keepass --key-file ~/db.keyx
```

Each file holds `title:`, `username:`, `password:`, `url:` and `totp:` lines
(only the ones that are set), followed by `notes:`. Entries already in the
store are skipped unless you pass `--force`. Attachments aren't exported, so
copy any across with `kss secret add`. KeePassXC databases import the same way.

## Use

```bash
kss ls                            # list secrets (same as kss secret list)
kss show aws/root-mfa             # print decrypted to stdout (nothing written to disk)
kss edit notes/servers.md         # edit in $VISUAL/$EDITOR (creates the file if new; asks before replacing)
kss secret add ~/Downloads/codes.txt backup-codes/github --remove   # encrypt a file, delete the original
echo -n "$TOKEN" | kss secret add - tokens/github                   # encrypt stdin
kss secret delete tokens/old      # asks first: it cannot be undone
kss secret rename "gnome-secrets/Personal/GitHub (work)" logins/github   # rename or move one
kss secret rename gnome-secrets/Personal personal                        # or a whole folder
kss passwd                        # change the passphrase
```

Names are paths inside the store, and the `.age` extension is optional. A
bare file name works when it matches only one file.

`kss secret rename` (also `mv`) needs no passphrase, since it only renames the
encrypted files. It never overwrites: if the new name is already taken it
stops and changes nothing, so use `kss secret delete` first if you really mean to
replace something. A folder moves with everything in it, and folders left
empty are tidied away. In a git-backed store each rename is one commit.

`kss secret delete` asks you to confirm first, and says plainly that it cannot
be undone: there is no trash. In a store under git the encrypted file stays in
the history, so `kss git log` can still find it, but kss won't restore it for
you. Pass `--yes` to skip the question in a script. Without a terminal and
without `--yes` it refuses rather than guess.

When you change a secret that already exists, `kss edit` asks before it
replaces it, and anything but `y` or `yes` leaves the secret as it was and
throws your changes away. A new secret, or text you did not change, is not
asked about. Pass `--yes` (`-y`) to skip the question in a script. Without a
terminal and without `--yes` nothing is replaced.

`kss edit` decrypts to a file with mode 0600 under `$XDG_RUNTIME_DIR`,
which is RAM-backed. It removes that file however the editor exits,
including Ctrl-C. If `XDG_RUNTIME_DIR` isn't set, it refuses unless you pass
`--tmp-ok`.

## Git backing

```bash
kss init --git
kss store add work --git      # the same for a named store
```

This makes the store a **local** git repository, so every change becomes a
commit in a history on your own disk. It does **not** create a repository on
GitHub or anywhere else, and nothing leaves your machine. A local history is
useful by itself, but it is not a backup: if the disk is lost, the history
goes with it.

`--git` works on a store you already have too: `kss init --git` on an
existing store adds git (a `.gitignore`, the pre-commit check and a first
commit of what is there) and leaves its key and files alone. It needs no
passphrase.

### Keeping a copy somewhere else (optional)

To keep a copy off your machine, or to use the store on other computers, make
a remote repository yourself and push to it. kss does not do this for you, so
that nothing is published unless you chose to.

1. **Create an empty private repository** on your git host, with no README
   or other files, either on the website or with the `gh` tool:

   ```bash
   gh repo create <owner>/<name> --private
   ```

2. **Check that it is private.** The secrets' contents are encrypted, but
   file names are not, so a public repository would still show the names of
   your secrets.

   ```bash
   gh repo view <owner>/<name> --json visibility
   ```

3. **Connect the store to it and push:**

   ```bash
   kss git remote add origin git@github.com:<owner>/<name>.git
   kss git push -u origin HEAD
   ```

   `HEAD` pushes whichever branch the store is on, so it works whether your
   git calls the first branch `main` or `master`. For a named store, put
   `--store NAME` before `git`: `kss --store work git push -u origin HEAD`.

After that first push, `kss` pushes when you lock and pulls when you unlock
(see [Use on more than one machine](#use-on-more-than-one-machine)). Before it,
nothing is sent anywhere.

Commit messages use the simple style `add: <name>`, `update: <name>` and
`delete: <name>`. Set `KSS_NO_COMMIT=1` to turn that off.

The key file is not in the repository, so a pushed copy of the store opens
nothing without it. Keep your key file backup somewhere other than the git
remote.

`kss check` fails if git tracks anything in the store that isn't
age-encrypted, including a plain file renamed to `.age`. It also warns about
stray plaintext. `kss init --git` installs it as the store's pre-commit hook.

## Use on more than one machine

Use one store and one key on every machine. All of them hold a copy of the
store's key file, so this is still a single key: there are no extra recipients
to manage.

**On the first machine**, create the store with git and push it to a private
remote:

```bash
kss init --git
kss git remote add origin git@github.com:<you>/<private-store-repo>.git
kss git push -u origin HEAD
```

Then back up the key file (the one `kss init` printed, in
`~/.config/keepsecretssafe/keys/`) in your password manager, as it told you to.

**On each other machine:**

```bash
cargo install --path .                    # or download a release binary
git clone git@github.com:<you>/<private-store-repo>.git ~/.local/share/keepsecretssafe
mkdir -p ~/.config/keepsecretssafe/keys
# put the key file from your password manager at:
#   ~/.config/keepsecretssafe/keys/<the name it had>    (mode 0600)
kss init --git                            # adds the pre-commit check
kss unlock                                # asks for the passphrase
kss ls
```

Check that the copy works by running `kss show` on the new machine before you
rely on it.

**One writer at a time.** While a shared store is unlocked on one machine, the
others can read it but not change it:

```
kss: read-only: Tims-MacBook has this store unlocked, for up to 12m 03s more. ...
```

It can be changed again as soon as that machine locks, by `kss lock`, its
timer, its screen lock or sleep. To do this `kss` keeps a small claim on the
store's remote (the git ref `refs/kss/writer`, outside the history), so
`kss unlock`, `kss lock`, `kss status` and each change now contact the remote,
without ever stopping to ask for a password. An ssh key with a passphrase
therefore needs to be in your ssh agent.

- **No connection:** the change is allowed, with a warning.
- **A machine lost, or stuck unlocked:** its claim runs out when its unlock
  timer would have. To take over sooner: `kss lock`, then
  `kss unlock --take-over`.
- **It guards against mistakes only.** Plain `git`, and older versions of
  `kss`, take no notice of the claim.

**Keeping them in step.** `kss` does it for you:

- **On unlock**, and before a change, it pulls.
- **On lock**, by any route, it pushes, then gives up the claim.
- A change made while the store is locked is pushed straight away.

It only does this when the store is a repository of its own and its branch
already tracks a remote one, so the first `kss git push -u origin HEAD` is
yours to make, and a repository that merely contains the store is never touched.

If the push fails (no connection, say), the commits stay here and go at the next
lock; `kss status` says they are waiting. A lock from the timer or the screen
has nowhere to print that. The window shows a clash in a banner, but not the
other messages. If two machines changed the same secret while out of
touch, git cannot merge the encrypted files: `kss` leaves your copy as it is and
says so. `kss git pull --rebase` shows the clash; keep one version and redo the
other by hand.

The store's pre-commit check lives in `.git/hooks`, which git does not clone.
`kss init --git` on a cloned store adds it, and touches nothing else.

**Between Linux and macOS** the steps and paths are the same. macOS disks
usually ignore case, so `GitHub` and `github` cannot both be kept there. `kss`
refuses a name that differs only in case from one already in the store, on
both systems, and finds a secret only by its own spelling. A store that
already has such a pair fails `kss check`: rename one on Linux with
`kss secret rename`.

**A lost or stolen machine.** The key file on it is locked with your
passphrase, and the repository holds nothing that opens without the key file.
To be careful, run `kss passwd` on a machine you trust and copy the new key
file to your other machines and your password manager. This does not
re-encrypt the files, so copies of the old key file still open them with the
old passphrase.

## This repository

- `src/`: the `kss` source. No secrets live here.
- Pushes to `main` are blocked by the pre-push hook (`scripts/block-main-push.sh`).

Set up the hooks with:

```bash
pre-commit install --hook-type pre-commit --hook-type pre-push
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md): conventional commits, branch names, and how a release is made.

## Licence

Apache License 2.0: see [LICENSE](LICENSE) and [NOTICE](NOTICE). Versions up to 0.14.0
were released under the BSD 3-Clause licence and stay under it.
