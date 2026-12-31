//! kss (KeepSecretsSafe): secrets, codes and notes kept age-encrypted in one
//! local store, opened with a passphrase and locked again after a while.

use clap::{Parser, Subcommand};
use keepsecretssafe::crypto::{Opener, RECIPIENT_FILE};
use keepsecretssafe::store::{default_root, read, write_atomic, Store};
use keepsecretssafe::{agent, crypto, edit, git, import, store, stores};
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use zeroize::Zeroizing;

#[derive(Parser, Debug)]
#[command(name = "kss", version = env!("KSS_BUILD_VERSION"), about = "KeepSecretsSafe: secrets kept in one encrypted store, opened with a passphrase")]
struct Cli {
    /// The store to use [default: the default store, ~/.local/share/keepsecretssafe].
    /// A store name (see `kss store list`) or a full path
    #[arg(long, global = true, env = "KSS_STORE")]
    store: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Create the store. Asks you to choose a passphrase: you need it to
    /// open the store, and there is no way to recover it if you forget it
    Init {
        /// Back the store with git: every change becomes a commit. A local
        /// repository only: nothing is created on a remote or pushed. On a
        /// cloned store, adds the pre-commit check, which git does not copy
        #[arg(long)]
        git: bool,
    },
    /// Manage stores: list, add, rename, delete
    Store {
        #[command(subcommand)]
        command: StoreCmd,
    },
    /// Manage the secrets in a store, the default one unless you pass --store
    Secret {
        #[command(subcommand)]
        command: SecretCmd,
    },
    /// Short for `kss secret list`
    Ls,
    /// Short for `kss secret show`
    Show { name: PathBuf },
    /// Short for `kss secret edit`
    Edit {
        name: PathBuf,
        /// Allow the decrypted copy in the system temp directory when
        /// XDG_RUNTIME_DIR is not set (as it never is on macOS)
        #[arg(long)]
        tmp_ok: bool,
        /// Save a changed secret without asking
        #[arg(long, short = 'y')]
        yes: bool,
    },
    /// Import a KeePass database (GNOME Secrets, KeePassXC): one encrypted
    /// file per entry. Needs keepassxc-cli; prompts for the database password
    Import {
        /// The .kdbx file
        database: PathBuf,
        /// Where in the store the entries go
        #[arg(long, default_value = "gnome-secrets")]
        prefix: PathBuf,
        /// The database's key file, if it has one
        #[arg(long)]
        key_file: Option<PathBuf>,
        /// The database has no password (key file only)
        #[arg(long)]
        no_password: bool,
        /// Replace entries already in the store
        #[arg(long)]
        force: bool,
    },
    /// Fail if git tracks anything in the store that is not age-encrypted
    /// (for a pre-commit hook)
    Check,
    /// Unlock: ask for the passphrase once and keep the store open in a
    /// background agent. It locks again after 15 minutes (counted from now,
    /// not from last use), when the screen locks, and on sleep or shutdown.
    /// While a store shared through a git remote is unlocked here, other
    /// machines can only read it
    Unlock {
        /// How long until it locks: 90s, 15m, 1h [default: KSS_LOCK_AFTER,
        /// else lock_after in ~/.config/keepsecretssafe/config.toml, else 15m]
        #[arg(long)]
        timeout: Option<String>,
        /// For a shared store that another machine has unlocked: make this
        /// the machine that can change it. For one that is lost or stuck
        #[arg(long)]
        take_over: bool,
    },
    /// Lock now: the agent forgets the key and exits
    Lock,
    /// Locked, or how long until it locks
    Status,
    #[command(name = "__agent", hide = true)]
    Agent {
        #[arg(long)]
        lock_at: u64,
    },
    /// Change the store's passphrase
    Passwd,
    /// Run git in the store: `kss git push`, `kss git log`
    #[command(disable_help_flag = true)]
    Git {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

#[derive(Subcommand, Debug)]
enum StoreCmd {
    /// List the default store and every named store, with how many secrets
    /// each holds
    #[command(visible_alias = "ls")]
    List,
    /// Create a named store. It reuses your key: asks for its passphrase once
    Add {
        /// The name: no slashes, and not `default`
        name: String,
        /// Back the store with git: every change becomes a commit. A local
        /// repository only: nothing is created on a remote or pushed
        #[arg(long)]
        git: bool,
    },
    /// Rename a named store. Never overwrites; the default store can't be renamed
    Rename { old: String, new: String },
    /// Delete a named store. Only an empty one can be deleted, and never the
    /// default store
    #[command(visible_alias = "rm")]
    Delete {
        name: String,
        /// Don't ask for confirmation
        #[arg(long, short = 'y')]
        yes: bool,
    },
}

#[derive(Subcommand, Debug)]
enum SecretCmd {
    /// List the secrets in the store
    #[command(visible_alias = "ls")]
    List,
    /// Encrypt a plaintext file (or `-` for stdin) into the store
    Add {
        source: PathBuf,
        /// Name in the store [default: the source's file name]
        name: Option<PathBuf>,
        /// Delete the plaintext source once it is encrypted
        #[arg(long)]
        remove: bool,
        /// Replace a secret already in the store
        #[arg(long)]
        force: bool,
    },
    /// Rename or move a secret, or a whole folder of them. Needs no
    /// passphrase, and never overwrites: if the new name is taken it stops
    #[command(visible_alias = "mv")]
    Rename { from: PathBuf, to: PathBuf },
    /// Delete a secret. Asks first, because it cannot be undone
    #[command(visible_alias = "rm")]
    Delete {
        name: PathBuf,
        /// Don't ask for confirmation
        #[arg(long, short = 'y')]
        yes: bool,
    },
    /// Print a secret decrypted to stdout (nothing is written to disk)
    Show { name: PathBuf },
    /// Edit a secret in $VISUAL / $EDITOR, creating it if new; encrypted on
    /// save. Asks before replacing a secret you changed
    Edit {
        name: PathBuf,
        /// Allow the decrypted copy in the system temp directory when
        /// XDG_RUNTIME_DIR is not set (as it never is on macOS)
        #[arg(long)]
        tmp_ok: bool,
        /// Save a changed secret without asking
        #[arg(long, short = 'y')]
        yes: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let root = match default_root(cli.store.as_deref()) {
        Ok(root) => root,
        Err(e) => return fail(e),
    };
    let result = match cli.command {
        Commands::Init { git } => init(&root, git),
        Commands::Passwd => passwd(&root),
        Commands::Unlock { timeout, take_over } => {
            agent::unlock(&root, timeout.as_deref(), take_over)
        }
        Commands::Lock => agent::lock(),
        Commands::Status => status(&root),
        Commands::Agent { lock_at } => return agent::serve(lock_at, &root),
        Commands::Store { command } => store_cmd(&root, command),
        command => match Store::open(&root) {
            Err(e) => Err(e),
            Ok(store) => match command {
                Commands::Secret { command } => secret_cmd(&store, command),
                Commands::Ls => secret_cmd(&store, SecretCmd::List),
                Commands::Show { name } => secret_cmd(&store, SecretCmd::Show { name }),
                Commands::Edit { name, tmp_ok, yes } => {
                    secret_cmd(&store, SecretCmd::Edit { name, tmp_ok, yes })
                }
                Commands::Import {
                    database,
                    prefix,
                    key_file,
                    no_password,
                    force,
                } => import(
                    &store,
                    &import::ImportArgs {
                        database: &database,
                        prefix: &prefix,
                        key_file: key_file.as_deref(),
                        no_password,
                        force,
                    },
                ),
                Commands::Check => check(&store),
                Commands::Git { args } => return git::passthrough(&store.root, &args),
                Commands::Init { .. }
                | Commands::Store { .. }
                | Commands::Passwd
                | Commands::Unlock { .. }
                | Commands::Lock
                | Commands::Status
                | Commands::Agent { .. } => unreachable!(),
            },
        },
    };
    match result {
        Ok(lines) => {
            for line in lines {
                eprintln!("kss: {line}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    }
}

/// Runs one `kss secret` command on `store`.
fn secret_cmd(store: &Store, command: SecretCmd) -> Done {
    match command {
        SecretCmd::List => ls(store),
        SecretCmd::Show { name } => show(store, &name),
        SecretCmd::Edit { name, tmp_ok, yes } => {
            // Ctrl-C reaches the editor; kss stays alive to clean up.
            let _ = ctrlc::set_handler(|| {});
            edit(store, &name, tmp_ok, yes)
        }
        SecretCmd::Add {
            source,
            name,
            remove,
            force,
        } => add(store, &source, name.as_deref(), remove, force),
        SecretCmd::Rename { from, to } => mv(store, &from, &to),
        SecretCmd::Delete { name, yes } => rm(store, &name, yes),
    }
}

/// Runs one `kss store` command. Stores are named here, so `--store` plays no
/// part (and a `KSS_STORE` left in the environment is ignored).
fn store_cmd(default_root: &Path, command: StoreCmd) -> Done {
    let dir = stores::stores_dir()?;
    match command {
        StoreCmd::List => {
            let all = stores::list(default_root, &dir)?;
            let width = all
                .iter()
                .map(|s| s.name.chars().count())
                .max()
                .unwrap_or(4)
                .max(4);
            let mut out = std::io::stdout().lock();
            let mut line = |text: String| writeln!(out, "{text}").map_err(|e| e.to_string());
            line(format!("{:<width$}  SECRETS  GIT  PATH", "NAME"))?;
            for s in &all {
                let secrets = s.secrets.map_or("-".to_string(), |n| n.to_string());
                let git = if s.git { "yes" } else { "no" };
                line(format!(
                    "{:<width$}  {secrets:>7}  {git:<3}  {}",
                    s.name,
                    s.path.display()
                ))?;
            }
            if all.first().is_some_and(|d| d.secrets.is_none()) {
                eprintln!("kss: the default store is not made yet: run `kss init`");
            }
            Ok(vec![])
        }
        StoreCmd::Add { name, git } => init(&stores::named_root(&dir, &name)?, git),
        StoreCmd::Rename { old, new } => {
            let (_, to) = stores::rename(&dir, &old, &new)?;
            Ok(vec![format!(
                "renamed store '{old}' to '{new}' ({})",
                to.display()
            )])
        }
        StoreCmd::Delete { name, yes } => {
            let path = stores::deletable(&dir, &name)?;
            let history = if path.join(".git").exists() {
                " Its git history goes with it."
            } else {
                ""
            };
            confirm(
                &format!(
                    "Delete the empty store '{name}' ({})?{history} This cannot be undone.",
                    path.display()
                ),
                yes,
                "nothing was deleted",
            )?;
            // Asked before the store goes: its key file is found from it.
            let key_note = crypto::key_file_note(&path);
            stores::delete(&path)?;
            let mut lines = vec![format!("deleted store '{name}'")];
            lines.extend(key_note);
            Ok(lines)
        }
    }
}

/// Asks "[y/N]" on the terminal. Anything but `y` or `yes` cancels. With
/// `yes` it does not ask, which is how a script goes ahead; without a
/// terminal and without `yes` it refuses, rather than guess. `otherwise` says
/// what a refusal leaves behind.
fn confirm(question: &str, yes: bool, otherwise: &str) -> Result<(), String> {
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        return Err(format!(
            "this needs your confirmation and there is no terminal to ask on, so {otherwise}: \
             pass --yes to go ahead"
        ));
    }
    eprint!("kss: {question} [y/N] ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .map_err(|e| format!("stdin: {e}"))?;
    if matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
        Ok(())
    } else {
        Err(format!("cancelled: {otherwise}"))
    }
}

fn fail(message: String) -> ExitCode {
    eprintln!("kss: {message}");
    ExitCode::FAILURE
}

use keepsecretssafe::ops::{self, committed, Done};

fn init(root: &Path, with_git: bool) -> Done {
    use std::os::unix::fs::DirBuilderExt;
    let mut lines = Vec::new();
    let key_path = crypto::identity_path()?;
    // Nothing new goes into a folder that already holds other things: a store
    // made in the wrong place would mix with them.
    if !root.join(RECIPIENT_FILE).exists() && non_empty_dir(root) {
        return Err(format!(
            "{} is not empty and is not a kss store. Use a new name or an empty folder",
            root.display()
        ));
    }
    if root.join(RECIPIENT_FILE).exists() {
        // An existing store: the only thing left to add is git. Its key and
        // files are not touched, and no passphrase is needed.
        let store = Store::open(root)?;
        if !with_git {
            return Err(format!(
                "{} is already a kss store; nothing to do (`kss init --git` puts it under git)",
                root.display()
            ));
        }
        if git::is_repo(&store.root) {
            // A clone: git does not bring hooks with it.
            if store.root.join(".git").is_dir() && git::install_hook(&store.root)? {
                lines.push(
                    "added the pre-commit hook that runs `kss check`: git does not copy \
                     hooks when it clones"
                        .to_string(),
                );
                return Ok(lines);
            }
            return Err(format!(
                "{} is already a kss store inside a git repository; nothing to do",
                root.display()
            ));
        }
        lines.push(format!(
            "{} is already a kss store: its key and files are untouched",
            store.root.display()
        ));
        return put_under_git(&store, lines);
    }
    // Every new store gets a key of its own, so one leaked key file and
    // passphrase opens one store, not all. Ask first, so a mistyped
    // passphrase leaves nothing behind.
    let pinned = std::env::var_os("KSS_IDENTITY").is_some_and(|p| !p.is_empty());
    if pinned && key_path.exists() {
        return Err(format!(
            "KSS_IDENTITY points at {}, which already exists, and a key file is never \
             overwritten: unset KSS_IDENTITY so the new store gets its own key",
            key_path.display()
        ));
    }
    eprintln!(
        "kss: this store gets a key of its own. Choose a passphrase for it: a new one, or one \
         you already use. You need it, and the key file kss makes, to open the store. There \
         is no way to recover a forgotten passphrase."
    );
    let (key, public) = crypto::new_key(crypto::ask_new_passphrase("Passphrase")?)?;
    let key_path = if pinned {
        key_path
    } else {
        crypto::keys_dir()?.join(&public)
    };
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(root.join(crypto::META_DIR))
        .map_err(|e| format!("{}: {e}", root.display()))?;
    let store = Store::open(root)?;
    if let Some(dir) = key_path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    write_new(&key_path, &key)?;
    write_atomic(
        &store.root.join(RECIPIENT_FILE),
        format!("{public}\n").as_bytes(),
        0o644,
    )?;
    lines.push(format!("store ready at {}", store.root.display()));
    lines.push(format!("key file: {}", key_path.display()));
    // Printed as it is, with nothing in front of it, so it can be copied whole.
    eprintln!(
        "kss: BACK UP THE KEY FILE NOW, somewhere safe (a password manager is a good place): \
         without it the store cannot be opened, even with the passphrase. A copy is safe to \
         keep: it is locked with your passphrase. Here it is:\n\n{}",
        String::from_utf8_lossy(&key)
    );
    if with_git && !git::is_repo(&store.root) {
        return put_under_git(&store, lines);
    }
    lines.push("next: `kss unlock`, then `kss add`, `kss edit` or `kss import`".to_string());
    Ok(lines)
}

/// Writes a file that must not exist yet, readable by its owner only.
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("{}: {e} (a key file is never overwritten)", path.display()))?;
    file.write_all(bytes)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// `kss status`: whether the agent is unlocked and which store's key it holds.
fn status(root: &Path) -> Done {
    let mut lines = agent::status()?;
    lines.extend(keepsecretssafe::claim::status_line(root));
    let open = agent::public_keys();
    if !open.is_empty() {
        let dir = stores::stores_dir()?;
        let default = default_root(None)?;
        let names: Vec<String> = stores::list(&default, &dir)
            .unwrap_or_default()
            .into_iter()
            .filter(|s| crypto::recipient(&s.path).is_ok_and(|r| open.contains(&r.to_string())))
            .map(|s| s.name)
            .collect();
        if names.is_empty() {
            lines.push("open: a store that kss does not list".to_string());
        } else {
            lines.push(format!("open: {}", names.join(", ")));
        }
    }
    Ok(lines)
}

/// Whether `dir` exists and has anything in it.
fn non_empty_dir(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|e| !store::is_finder_litter(&e.file_name()))
    })
}

/// Makes the store a git repository: `git init`, the `.gitignore` that lets
/// only encrypted files through, the pre-commit check, and a first commit of
/// the store as it is now.
fn put_under_git(store: &Store, mut lines: Vec<String>) -> Done {
    git::init(&store.root)?;
    let ignore = store.root.join(".gitignore");
    if !ignore.exists() {
        write_atomic(&ignore, git::GITIGNORE.as_bytes(), 0o644)?;
    }
    git::install_hook(&store.root)?;
    lines.push(
        "git repository created (its pre-commit hook runs `kss check`). The key file is \
         not in it, so the repository alone opens nothing"
            .to_string(),
    );
    let files = store.encrypted()?;
    let mut paths: Vec<&Path> = vec![Path::new(".gitignore"), Path::new(RECIPIENT_FILE)];
    paths.extend(files.iter().map(PathBuf::as_path));
    committed(store, &paths, "add: kss store", lines)
}

fn ls(store: &Store) -> Done {
    let mut out = std::io::stdout().lock();
    for name in ops::list(store)? {
        writeln!(out, "{name}").map_err(|e| e.to_string())?;
    }
    Ok(vec![])
}

fn show(store: &Store, name: &Path) -> Done {
    let plain = ops::show(store, name, &Opener::load(&store.root)?)?;
    let mut out = std::io::stdout().lock();
    out.write_all(&plain)
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())?;
    Ok(vec![])
}

fn edit(store: &Store, name: &Path, tmp_ok: bool, yes: bool) -> Done {
    let approve = |shown: &str| {
        // The editor has closed and the decrypted copy is gone, so Ctrl-C
        // can end kss here: nothing has been saved.
        // SAFETY: putting back the default action installs no code of ours.
        unsafe { libc::signal(libc::SIGINT, libc::SIG_DFL) };
        let before = if git::is_repo(&store.root) {
            "The store is under git, so earlier versions stay in its history."
        } else {
            "The old text cannot be brought back."
        };
        confirm(
            &format!(
                "Replace the secret '{shown}' in the store {} with your changes? {before} \
                 Answering no throws the changes away.",
                store.root.display()
            ),
            yes,
            "nothing was saved and your changes are gone",
        )
    };
    match edit::edit(store, name, tmp_ok, approve)? {
        None => Ok(vec![format!("{}: no changes", name.display())]),
        Some(edited) => {
            let verb = if edited.created { "add" } else { "update" };
            let message = format!("{verb}: {}", store.name(&edited.path));
            committed(
                store,
                &[edited.path.as_path()],
                &message,
                vec![edited.message],
            )
        }
    }
}

fn add(store: &Store, source: &Path, name: Option<&Path>, remove: bool, force: bool) -> Done {
    let stdin = source == Path::new("-");
    if store::is_age_name(source) {
        return Err(format!(
            "{} is already encrypted; copy it into {} instead",
            source.display(),
            store.root.display()
        ));
    }
    let plain: Zeroizing<Vec<u8>> = if stdin {
        if std::io::stdin().is_terminal() {
            eprintln!("kss: type or paste the secret, then Ctrl-D:");
        }
        let mut buffer = Zeroizing::new(Vec::new());
        std::io::stdin()
            .read_to_end(&mut buffer)
            .map_err(|e| format!("stdin: {e}"))?;
        buffer
    } else {
        Zeroizing::new(read(source)?)
    };
    let name: PathBuf = match (name, stdin) {
        (Some(name), _) => name.to_path_buf(),
        (None, true) => return Err("give a name for what is read from stdin".to_string()),
        (None, false) => {
            // Plain text already inside the store keeps its place there.
            let inside = source
                .canonicalize()
                .ok()
                .and_then(|s| s.strip_prefix(&store.root).ok().map(Path::to_path_buf));
            match inside {
                Some(rel) => rel,
                None => PathBuf::from(
                    source
                        .file_name()
                        .ok_or_else(|| format!("{}: no file name", source.display()))?,
                ),
            }
        }
    };
    if !force && ops::exists(store, &name)? {
        return Err(format!(
            "{} is already in the store (use `kss edit`, or --force to replace it)",
            store.name(&store.target(&name)?)
        ));
    }
    let (shown, mut lines) = ops::put(store, &name, &plain, true)?;
    lines.insert(
        0,
        format!(
            "encrypted {} -> {shown}",
            if stdin {
                "stdin".to_string()
            } else {
                source.display().to_string()
            }
        ),
    );
    if remove && !stdin {
        std::fs::remove_file(source).map_err(|e| format!("{}: {e}", source.display()))?;
        lines.insert(1, format!("removed {}", source.display()));
    }
    Ok(lines)
}

fn rm(store: &Store, name: &Path, yes: bool) -> Done {
    let path = store.existing(name)?;
    let shown = store.name(&path);
    let after = if git::is_repo(&store.root) {
        "kss cannot undo this: the store is under git, so an earlier version stays in its \
         history (see `kss git log`)."
    } else {
        "This cannot be undone: there is no copy and no trash."
    };
    confirm(
        &format!(
            "Delete the secret '{shown}' from the store {}? {after}",
            store.root.display()
        ),
        yes,
        "nothing was deleted",
    )?;
    ops::delete(store, name)
}

fn mv(store: &Store, from: &Path, to: &Path) -> Done {
    ops::rename(store, from, to)
}

fn import(store: &Store, args: &import::ImportArgs) -> Done {
    let imported = import::import(store, args)?;
    let mut lines: Vec<String> = imported
        .skipped
        .iter()
        .map(|s| format!("skipped {s}"))
        .collect();
    let count = imported.written.len();
    let s = if count == 1 { "y" } else { "ies" };
    lines.push(format!(
        "imported {count} entr{s} into {} (attachments are not exported; check the database for any)",
        args.prefix.display()
    ));
    if count == 0 {
        return Ok(lines);
    }
    let paths: Vec<&Path> = imported.written.iter().map(PathBuf::as_path).collect();
    let source = args
        .database
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    committed(
        store,
        &paths,
        &format!("add: import {count} entr{s} from {source}"),
        lines,
    )
}

fn check(store: &Store) -> Done {
    if !git::is_repo(&store.root) {
        return Err(format!(
            "{} is not in a git repository",
            store.root.display()
        ));
    }
    let mut bad = Vec::new();
    let mut good = 0;
    let tracked = git::tracked(&store.root)?;
    let mut spellings = std::collections::HashMap::new();
    for name in &tracked {
        if let Some(other) = spellings.insert(store::fold_case(name.as_ref()), name) {
            bad.push(format!(
                "{other} and {name} differ only in case, and macOS can keep only one: \
                 rename one with `kss secret rename`"
            ));
        }
    }
    for name in tracked {
        let file = Path::new(&name);
        let base = file.file_name().map(|n| n.to_string_lossy().into_owned());
        if matches!(base.as_deref(), Some(".gitkeep" | ".gitignore")) || name == RECIPIENT_FILE {
            continue;
        }
        if !store::is_age_name(file) {
            bad.push(format!("{name}: not a .age file"));
        } else if !crypto::is_age(&git::staged(&store.root, &name)?) {
            bad.push(format!("{name}: named .age but not age-encrypted"));
        } else {
            good += 1;
        }
    }
    for leftover in store.plaintext()? {
        eprintln!(
            "kss: warning: {} is plain text in the store (git ignores it): `kss add --remove` it, or delete it",
            leftover.display()
        );
    }
    if bad.is_empty() {
        Ok(vec![format!("{good} tracked file(s), all age-encrypted")])
    } else {
        Err(format!("refusing: {}", bad.join("; ")))
    }
}

fn passwd(root: &Path) -> Done {
    let file = crypto::store_key_path(root)?;
    let bytes = Zeroizing::new(read(&file)?);
    let text = crypto::open_key(&bytes, crypto::ask_passphrase("Current passphrase")?)?;
    let new = crypto::ask_new_passphrase("New passphrase")?;
    write_atomic(
        &file,
        &crypto::encrypt_with_passphrase(text.as_bytes(), new)?,
        0o600,
    )?;
    Ok(vec![
        format!("changed the passphrase on {}", file.display()),
        "back up the key file again: copies made before now still open with the old passphrase"
            .to_string(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use keepsecretssafe::crypto::{encrypt, recipient};

    /// A finished store with one secret, as `kss init` and `kss add` leave it.
    fn existing_store() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let (_, public) = crypto::new_key(age::secrecy::SecretString::from(
            "correct horse".to_string(),
        ))
        .unwrap();
        write_atomic(
            &dir.path().join(RECIPIENT_FILE),
            format!("{public}\n").as_bytes(),
            0o644,
        )
        .unwrap();
        let recipient = recipient(dir.path()).unwrap();
        write_atomic(
            &dir.path().join("logins/github.age"),
            &encrypt(b"pw: one\n", &recipient).unwrap(),
            0o644,
        )
        .unwrap();
        dir
    }

    #[test]
    fn a_key_file_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("key");
        write_new(&file, b"first").unwrap();
        let err = write_new(&file, b"second").unwrap_err();
        assert!(err.contains("never overwritten"), "{err}");
        assert_eq!(std::fs::read(&file).unwrap(), b"first");
    }

    #[test]
    fn init_refuses_a_folder_that_has_other_things_in_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("holiday-photos.txt"), b"x").unwrap();
        let err = init(dir.path(), false).unwrap_err();
        assert!(err.contains("not empty"), "{err}");
        assert!(!dir.path().join(".kss").exists(), "nothing was added to it");
    }

    #[test]
    fn init_git_puts_an_existing_store_under_git_without_touching_it() {
        // One test, because it sets process-wide environment variables: git
        // must not read this machine's config (signing keys, hooks).
        for (k, v) in [
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_CONFIG_SYSTEM", "/dev/null"),
            ("GIT_AUTHOR_NAME", "test"),
            ("GIT_AUTHOR_EMAIL", "test@example.com"),
            ("GIT_COMMITTER_NAME", "test"),
            ("GIT_COMMITTER_EMAIL", "test@example.com"),
        ] {
            std::env::set_var(k, v);
        }
        std::env::remove_var("KSS_NO_COMMIT");
        let dir = existing_store();
        let before = std::fs::read(dir.path().join("logins/github.age")).unwrap();

        // Without --git there is nothing to do.
        assert!(init(dir.path(), false)
            .unwrap_err()
            .contains("already a kss store"));
        assert!(!dir.path().join(".git").exists());

        let lines = init(dir.path(), true).unwrap();
        assert!(lines.iter().any(|l| l.contains("untouched")), "{lines:?}");
        let tracked = git::tracked(dir.path()).unwrap();
        assert_eq!(
            tracked,
            vec![".gitignore", ".kss/recipient", "logins/github.age"]
        );
        assert!(dir.path().join(".git/hooks/pre-commit").is_file());
        assert_eq!(
            std::fs::read(dir.path().join("logins/github.age")).unwrap(),
            before
        );

        // And once it is under git, doing it again is refused.
        let again = init(dir.path(), true).unwrap_err();
        assert!(again.contains("inside a git repository"), "{again}");
    }
}
