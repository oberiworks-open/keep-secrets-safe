//! The Passwords region of an open secret: a generator, a New button, and each
//! password with Show, Copy, Update, Delete and History.
//!
//! The window never holds a password it was not asked for. The list is names;
//! a value is fetched when Show or Copy is pressed and dropped when it is hidden.

use crate::api;
use crate::app::{BTN, Confirm, DialogOpen, ERROR, FIELD, PRIMARY, in_use, tell};
use kssui_model::{Changed, GenerateOptions, Generated, PastValue, SecretView, Special};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::time::Duration;

/// How long a copied password stays on the clipboard.
const CLIPBOARD_SECS: u64 = 30;
const MASK: &str = "••••••••••••";

/// A password's name and its earlier values, or why they could not be read.
type Earlier = (String, Result<Vec<PastValue>, String>);

/// What a dialog is asking about.
#[derive(Clone, PartialEq)]
enum Ask {
    Update(String),
    Delete(String),
}

/// Everything the region's parts share.
#[derive(Clone, Copy)]
struct Shared {
    name: StoredValue<String>,
    view: RwSignal<SecretView>,
    notice: RwSignal<Option<String>>,
    error: RwSignal<Option<String>>,
    candidate: RwSignal<Option<Result<Generated, String>>>,
    options: RwSignal<GenerateOptions>,
    /// Bumped by every change, so rows are rebuilt and never show a stale value.
    epoch: RwSignal<u32>,
}

impl Shared {
    /// A new candidate password from the current options.
    fn regenerate(self) {
        let options = self.options.get_untracked();
        spawn_local(async move {
            self.candidate
                .set(Some(api::generate_password(&options).await));
        });
    }

    /// Takes what a change returned: the new view, git's note, fresh rows.
    fn changed(self, result: Result<Changed, String>) {
        match result {
            Ok(done) => {
                self.error.set(None);
                self.view.set(done.view);
                tell(self.notice, done.notes);
                self.epoch.update(|e| *e += 1);
                self.regenerate();
            }
            Err(e) => self.error.set(Some(e)),
        }
    }

    /// The generated password that is on show, if there is one.
    fn password(self) -> Option<String> {
        match self.candidate.get_untracked() {
            Some(Ok(g)) => Some(g.password),
            _ => None,
        }
    }
}

/// The Passwords region of the secret `name`.
#[component]
pub fn Passwords(
    name: String,
    view: RwSignal<SecretView>,
    notice: RwSignal<Option<String>>,
) -> impl IntoView {
    let shared = Shared {
        name: StoredValue::new(name),
        view,
        notice,
        error: RwSignal::new(None),
        candidate: RwSignal::new(None),
        options: RwSignal::new(GenerateOptions::default()),
        epoch: RwSignal::new(0),
    };
    let ask = RwSignal::new(None::<Ask>);
    let naming = RwSignal::new(false);
    let history = RwSignal::new(None::<Earlier>);
    let removed = RwSignal::new(None::<Result<Vec<String>, String>>);

    // A new candidate whenever an option changes, and once on opening.
    Effect::new(move |_| {
        let options = shared.options.get();
        spawn_local(async move {
            shared
                .candidate
                .set(Some(api::generate_password(&options).await));
        });
    });

    let on_update = Callback::new(move |entry: String| ask.set(Some(Ask::Update(entry))));
    let on_delete = Callback::new(move |entry: String| ask.set(Some(Ask::Delete(entry))));
    let on_history = Callback::new(move |entry: String| {
        let (store, name) = (in_use(), shared.name.get_value());
        spawn_local(async move {
            let found = api::entry_history(&store, &name, &entry).await;
            history.set(Some((entry, found)));
        });
    });

    let undo = move |_| {
        let (store, name) = (in_use(), shared.name.get_value());
        spawn_local(async move { shared.changed(api::entry_undo(&store, &name).await) });
    };

    let show_removed = move |_| {
        let (store, name) = (in_use(), shared.name.get_value());
        spawn_local(async move { removed.set(Some(api::removed_passwords(&store, &name).await)) });
    };

    let do_update = Callback::new(move |entry: String| {
        ask.set(None);
        let Some(value) = shared.password() else {
            shared
                .error
                .set(Some("there is no generated password to use".into()));
            return;
        };
        let (store, name) = (in_use(), shared.name.get_value());
        spawn_local(async move {
            shared.changed(api::entry_set(&store, &name, &entry, &value).await);
        });
    });

    let do_delete = Callback::new(move |entry: String| {
        ask.set(None);
        let (store, name) = (in_use(), shared.name.get_value());
        spawn_local(async move {
            shared.changed(api::entry_delete(&store, &name, &entry).await);
        });
    });

    let create = Callback::new(move |entry: String| {
        naming.set(false);
        let Some(value) = shared.password() else {
            shared
                .error
                .set(Some("there is no generated password to use".into()));
            return;
        };
        let (store, name) = (in_use(), shared.name.get_value());
        spawn_local(async move {
            shared.changed(api::entry_add(&store, &name, &entry, &value).await);
        });
    });

    view! {
        {move || {
            view.get()
                .unsupported
                .map(|why| {
                    view! {
                        <p class="text-sm text-muted">
                            {format!(
                                "The passwords in this secret cannot be changed here: {why}. \
                                 Edit it with `kss edit`.",
                            )}
                        </p>
                    }
                })
        }}
        {move || {
            view.get()
                .unsupported
                .is_none()
                .then(|| {
                    view! {
                        <Generator shared on_new=Callback::new(move |_| naming.set(true)) />
                        {move || {
                            shared.error.get().map(|e| view! { <p class=ERROR role="alert">{e}</p> })
                        }}
                        {move || {
                            view.get()
                                .undo
                                .map(|what| {
                                    view! {
                                        <button class=format!("mb-2 {BTN}") on:click=undo>
                                            {format!("Undo {what}")}
                                        </button>
                                    }
                                })
                        }}
                        <ul aria-label="Passwords">
                            <For
                                each=move || {
                                    let e = shared.epoch.get();
                                    view.get().names.into_iter().map(move |n| (n, e)).collect::<Vec<_>>()
                                }
                                key=|(n, e)| format!("{e}:{n}")
                                let:item
                            >
                                <Row
                                    shared
                                    entry=item.0
                                    on_update
                                    on_delete
                                    on_history
                                />
                            </For>
                        </ul>
                        {move || {
                            view.get().names.is_empty().then(|| view! { <p class="text-sm text-muted">"No passwords yet."</p> })
                        }}
                        {move || {
                            view.get()
                                .git
                                .then(|| {
                                    view! {
                                        <button class=format!("mt-2 {BTN}") on:click=show_removed>
                                            "Removed passwords"
                                        </button>
                                    }
                                })
                        }}
                        {move || {
                            removed
                                .get()
                                .map(|found| match found {
                                    Ok(names) if names.is_empty() => {
                                        view! { <p class="text-sm text-muted">"No removed passwords in the history."</p> }
                                            .into_any()
                                    }
                                    Ok(names) => {
                                        view! {
                                            <ul class="mt-2 text-sm">
                                                {names
                                                    .into_iter()
                                                    .map(|n| {
                                                        let shown = n.clone();
                                                        view! {
                                                            <li class="flex items-center gap-2 py-1">
                                                                <span class="break-all">{shown}</span>
                                                                <button
                                                                    class=BTN
                                                                    on:click=move |_| on_history.run(n.clone())
                                                                >
                                                                    "History"
                                                                </button>
                                                            </li>
                                                        }
                                                    })
                                                    .collect_view()}
                                            </ul>
                                        }
                                            .into_any()
                                    }
                                    Err(e) => view! { <p class=ERROR role="alert">{e}</p> }.into_any(),
                                })
                        }}
                        {move || {
                            history
                                .get()
                                .map(|(entry, found)| {
                                    view! { <History entry found history /> }
                                })
                        }}
                    }
                })
        }}
        {move || {
            ask.get()
                .map(|what| match what {
                    Ask::Update(entry) => {
                        let go = entry.clone();
                        view! {
                            <Confirm
                                message=format!(
                                    "Replace the password '{entry}' with the generated one on show above? \
                                     You can undo this until you close the secret.",
                                )
                                label="Replace"
                                danger=false
                                on_yes=Callback::new(move |_| do_update.run(go.clone()))
                                on_no=Callback::new(move |_| ask.set(None))
                            />
                        }
                            .into_any()
                    }
                    Ask::Delete(entry) => {
                        let go = entry.clone();
                        let kept = if view.get_untracked().git {
                            "It stays in this store's git history, where you can find it again."
                        } else {
                            "This store is not under git, so no copy is kept once the secret is closed."
                        };
                        view! {
                            <Confirm
                                message=format!(
                                    "Delete the password '{entry}'? {kept} You can undo this until you close the secret.",
                                )
                                label="Delete"
                                danger=true
                                on_yes=Callback::new(move |_| do_delete.run(go.clone()))
                                on_no=Callback::new(move |_| ask.set(None))
                            />
                        }
                            .into_any()
                    }
                })
        }}
        {move || {
            naming
                .get()
                .then(|| {
                    view! {
                        <NameDialog
                            taken=Signal::derive(move || view.get().names)
                            on_yes=create
                            on_no=Callback::new(move |_| naming.set(false))
                        />
                    }
                })
        }}
    }
}

/// The options, the password on show, and the New button.
#[component]
fn Generator(shared: Shared, on_new: Callback<()>) -> impl IntoView {
    let options = shared.options;
    let bits = move || match shared.candidate.get() {
        Some(Ok(g)) => format!("about {} bits", g.bits),
        _ => String::new(),
    };
    view! {
        <div class="mb-3 rounded border border-divider p-3">
            <div class="flex flex-wrap items-end gap-x-4 gap-y-2 text-sm">
                <label class="flex items-center gap-1">
                    <input
                        type="checkbox"
                        prop:checked=move || options.get().letters
                        on:change:target=move |ev| options.update(|o| o.letters = ev.target().checked())
                    />
                    "Letters"
                </label>
                <label class="flex items-center gap-1">
                    <input
                        type="checkbox"
                        prop:checked=move || options.get().digits
                        on:change:target=move |ev| options.update(|o| o.digits = ev.target().checked())
                    />
                    "Numbers"
                </label>
                <label class="flex items-center gap-1">
                    "Special"
                    <select
                        class="rounded border border-control bg-surface px-2 py-1"
                        on:change:target=move |ev| {
                            let chosen = match ev.target().value().as_str() {
                                "none" => Special::None,
                                "all" => Special::All,
                                _ => Special::Safe,
                            };
                            options.update(|o| o.special = chosen);
                        }
                    >
                        <option value="none" selected=move || options.get().special == Special::None>
                            "None"
                        </option>
                        <option value="safe" selected=move || options.get().special == Special::Safe>
                            "Safe only: - _ . ~"
                        </option>
                        <option value="all" selected=move || options.get().special == Special::All>
                            "All"
                        </option>
                    </select>
                </label>
                <label class="flex items-center gap-1">
                    <input
                        type="checkbox"
                        prop:checked=move || options.get().no_lookalikes
                        on:change:target=move |ev| {
                            options.update(|o| o.no_lookalikes = ev.target().checked())
                        }
                    />
                    "No look-alikes"
                </label>
                <label class="flex items-center gap-1">
                    "Length"
                    <input
                        type="number"
                        min="8"
                        max="128"
                        class="w-20 rounded border border-control bg-surface px-2 py-1"
                        prop:value=move || options.get().length.to_string()
                        on:change:target=move |ev| {
                            if let Ok(n) = ev.target().value().trim().parse::<u32>() {
                                options.update(|o| o.length = n);
                            }
                        }
                    />
                </label>
            </div>
            <div class="mt-3 flex items-center gap-2">
                <output
                    aria-label="Generated password"
                    class="min-w-0 flex-1 break-all rounded border border-control bg-hover px-3 py-1.5 font-mono text-sm"
                >
                    {move || match shared.candidate.get() {
                        Some(Ok(g)) => g.password,
                        Some(Err(e)) => e,
                        None => String::new(),
                    }}
                </output>
                <button class=BTN title="Make another" on:click=move |_| shared.regenerate()>
                    "Again"
                </button>
                <button
                    class=PRIMARY
                    title="Keep the password on show as a new entry"
                    disabled=move || !matches!(shared.candidate.get(), Some(Ok(_)))
                    on:click=move |_| on_new.run(())
                >
                    "New"
                </button>
            </div>
            <p class="mt-1 text-xs text-muted">{bits}</p>
        </div>
    }
}

/// One password: its name, masked until Show, and what can be done to it.
#[component]
fn Row(
    shared: Shared,
    entry: String,
    on_update: Callback<String>,
    on_delete: Callback<String>,
    on_history: Callback<String>,
) -> impl IntoView {
    let entry = StoredValue::new(entry);
    let value = RwSignal::new(None::<String>);
    let problem = RwSignal::new(None::<String>);

    let toggle = move |_| {
        if value.get_untracked().is_some() {
            value.set(None);
            return;
        }
        let (store, name, entry) = (in_use(), shared.name.get_value(), entry.get_value());
        spawn_local(async move {
            match api::entry_value(&store, &name, &entry).await {
                Ok(v) => value.set(Some(v)),
                Err(e) => problem.set(Some(e)),
            }
        });
    };

    let copy = move |_| {
        let (store, name, entry) = (in_use(), shared.name.get_value(), entry.get_value());
        spawn_local(async move {
            let got = api::entry_value(&store, &name, &entry).await;
            let text = match got {
                Ok(t) => t,
                Err(e) => return problem.set(Some(e)),
            };
            match api::copy_to_clipboard(&text).await {
                Ok(()) => {
                    problem.set(None);
                    tell(
                        shared.notice,
                        vec![format!(
                            "copied; the clipboard is cleared in {CLIPBOARD_SECS} seconds"
                        )],
                    );
                    set_timeout(
                        move || {
                            spawn_local(async move {
                                // Clear it unless something else has been copied since.
                                if api::clipboard_text().await.is_none_or(|now| now == text) {
                                    let _ = api::copy_to_clipboard("").await;
                                }
                            });
                        },
                        Duration::from_secs(CLIPBOARD_SECS),
                    );
                }
                Err(e) => problem.set(Some(format!("could not copy: {e}"))),
            }
        });
    };

    view! {
        <li class="border-b border-divider py-2">
            <div class="flex flex-wrap items-center gap-2">
                <span class="w-40 break-all font-medium">{move || entry.get_value()}</span>
                <code class="min-w-0 flex-1 break-all font-mono text-sm">
                    {move || value.get().unwrap_or_else(|| MASK.to_string())}
                </code>
                <button class=BTN on:click=toggle>
                    {move || if value.get().is_some() { "Hide" } else { "Show" }}
                </button>
                <button class=BTN on:click=copy>
                    "Copy"
                </button>
                <button class=BTN on:click=move |_| on_update.run(entry.get_value())>
                    "Update"
                </button>
                <button class=BTN on:click=move |_| on_delete.run(entry.get_value())>
                    "Delete"
                </button>
                {move || {
                    shared
                        .view
                        .get()
                        .git
                        .then(|| {
                            view! {
                                <button class=BTN on:click=move |_| on_history.run(entry.get_value())>
                                    "History"
                                </button>
                            }
                        })
                }}
            </div>
            {move || problem.get().map(|e| view! { <p class=ERROR role="alert">{e}</p> })}
        </li>
    }
}

/// The earlier values of one password, each masked until Show.
#[component]
fn History(
    entry: String,
    found: Result<Vec<PastValue>, String>,
    history: RwSignal<Option<Earlier>>,
) -> impl IntoView {
    view! {
        <section class="mt-3 rounded border border-divider p-3" aria-label="Earlier values">
            <div class="mb-2 flex items-center gap-2">
                <h4 class="font-medium">{format!("Earlier values of '{entry}'")}</h4>
                <button class=format!("ml-auto {BTN}") on:click=move |_| history.set(None)>
                    "Close"
                </button>
            </div>
            {match found {
                Err(e) => view! { <p class=ERROR role="alert">{e}</p> }.into_any(),
                Ok(list) if list.is_empty() => {
                    view! {
                        <p class="text-sm text-muted">
                            "Nothing earlier in this store's history."
                        </p>
                    }
                        .into_any()
                }
                Ok(list) => {
                    view! {
                        <ul>
                            {list
                                .into_iter()
                                .map(|past| {
                                    let shown = RwSignal::new(false);
                                    view! {
                                        <li class="flex flex-wrap items-center gap-2 py-1 text-sm">
                                            <span class="w-44 text-muted">{past.date.clone()}</span>
                                            <code class="min-w-0 flex-1 break-all font-mono">
                                                {move || {
                                                    if shown.get() { past.value.clone() } else { MASK.to_string() }
                                                }}
                                            </code>
                                            <button class=BTN on:click=move |_| shown.update(|s| *s = !*s)>
                                                {move || if shown.get() { "Hide" } else { "Show" }}
                                            </button>
                                        </li>
                                    }
                                })
                                .collect_view()}
                        </ul>
                    }
                        .into_any()
                }
            }}
        </section>
    }
}

/// Asks for the new password's name.
#[component]
fn NameDialog(
    taken: Signal<Vec<String>>,
    on_yes: Callback<String>,
    on_no: Callback<()>,
) -> impl IntoView {
    let name = RwSignal::new(String::new());
    let input = NodeRef::<leptos::html::Input>::new();
    let open = expect_context::<DialogOpen>().0;
    open.set(true);
    on_cleanup(move || open.set(false));
    Effect::new(move |_| {
        if let Some(field) = input.get() {
            let _ = field.focus();
        }
    });
    let esc = window_event_listener(leptos::ev::keydown, move |ev| {
        if ev.key() == "Escape" {
            on_no.run(());
        }
    });
    on_cleanup(move || esc.remove());

    let problem = move || {
        let text = name.get();
        if text.is_empty() {
            return None;
        }
        kssui_model::secret::check_name(&text).err().or_else(|| {
            taken
                .get()
                .contains(&text)
                .then(|| format!("there is already a password called '{text}'"))
        })
    };
    let submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let text = name.get_untracked();
        if problem().is_none() && !text.is_empty() {
            on_yes.run(text);
        }
    };

    view! {
        <div class="fixed inset-0 z-10 flex items-center justify-center bg-black/50">
            <form
                role="dialog"
                aria-modal="true"
                aria-label="New password"
                class="w-96 max-w-[90vw] rounded-lg border border-divider bg-surface p-4 text-fg shadow-xl"
                on:submit=submit
            >
                <label for="password-name" class="mb-1 block text-sm font-medium">
                    "Name for the password on show"
                </label>
                <input
                    id="password-name"
                    node_ref=input
                    class=FIELD
                    placeholder="Such as github"
                    autocomplete="off"
                    prop:value=move || name.get()
                    on:input:target=move |ev| name.set(ev.target().value())
                />
                {move || problem().map(|e| view! { <p class=format!("mt-1 {ERROR}") role="alert">{e}</p> })}
                <div class="mt-4 flex justify-end gap-2">
                    <button type="button" class=BTN on:click=move |_| on_no.run(())>
                        "Cancel"
                    </button>
                    <button
                        type="submit"
                        class=PRIMARY
                        disabled=move || name.get().is_empty() || problem().is_some()
                    >
                        "Create"
                    </button>
                </div>
            </form>
        </div>
    }
}
