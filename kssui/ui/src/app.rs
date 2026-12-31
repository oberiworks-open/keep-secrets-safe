//! The window: a passphrase screen while the store is locked, and the list of
//! secrets once it is open.

use crate::api;
use crate::passwords::Passwords;
use kssui_model::{KeepFor, SecretView, Shown, Status, Theme};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos::wasm_bindgen::JsCast;
use leptos::web_sys;
use std::time::Duration;

/// Whether a confirmation is on screen, so Esc answers it rather than hiding
/// the panel behind it.
#[derive(Clone, Copy)]
pub(crate) struct DialogOpen(pub(crate) RwSignal<bool>);

/// The stores there are, and the one chosen.
#[derive(Clone, Copy)]
struct StoreChoice {
    names: RwSignal<Vec<String>>,
    current: RwSignal<Option<String>>,
    problem: RwSignal<Option<String>>,
}

/// Where the last chosen store is kept, in the window's own storage.
const STORE_KEY: &str = "store";

impl StoreChoice {
    /// Asks again which stores there are: `kss` may have made or removed one.
    fn load(self) {
        spawn_local(async move {
            match api::stores().await {
                Ok(found) => {
                    let saved = window()
                        .local_storage()
                        .ok()
                        .flatten()
                        .and_then(|s| s.get_item(STORE_KEY).ok().flatten());
                    let pick =
                        found.pick(self.current.get_untracked().as_deref(), saved.as_deref());
                    // Only set what changed: setting rebuilds what reads it.
                    if self.names.get_untracked() != found.names {
                        self.names.set(found.names);
                    }
                    if self.current.get_untracked() != pick {
                        self.current.set(pick);
                    }
                    self.problem.set(None);
                }
                Err(e) => self.problem.set(Some(e)),
            }
        })
    }

    fn choose(self, name: String) {
        if let Ok(Some(storage)) = window().local_storage() {
            let _ = storage.set_item(STORE_KEY, &name);
        }
        self.current.set(Some(name));
    }
}

/// The name of the store that is open, for everything shown from it.
#[derive(Clone, Copy)]
struct InUse(StoredValue<String>);

pub(crate) fn in_use() -> String {
    expect_context::<InUse>().0.get_value()
}

#[component]
pub fn App() -> impl IntoView {
    let status = RwSignal::new(Status::locked());
    let dialog = DialogOpen(RwSignal::new(false));
    provide_context(dialog);

    let choice = StoreChoice {
        names: RwSignal::new(Vec::new()),
        current: RwSignal::new(None),
        problem: RwSignal::new(None),
    };
    provide_context(choice);
    choice.load();

    // The colours, as last chosen.
    let theme = RwSignal::new(saved_theme());
    provide_context(theme);
    Effect::new(move |_| apply_theme(theme.get()));

    // In `kssui --panel`, Esc puts the panel away.
    let panel = RwSignal::new(false);
    spawn_local(async move {
        panel.set(api::is_panel().await.unwrap_or(false));
    });
    let esc = window_event_listener(leptos::ev::keydown, move |ev| {
        if ev.key() == "Escape" && panel.get_untracked() && !dialog.0.get_untracked() {
            spawn_local(async {
                let _ = api::hide_panel().await;
            });
        }
    });
    on_cleanup(move || esc.remove());

    // The agent locks on its own clock (and when the screen locks), so ask it
    // rather than keep a countdown of our own.
    let refresh = move || {
        spawn_local(async move {
            if let Ok(now) = api::status().await {
                // `set` wakes everything reading the signal even when the value
                // is the same, so only set a change.
                if status.get_untracked() != now {
                    status.set(now);
                }
            }
        })
    };
    refresh();
    set_interval(refresh, Duration::from_secs(1));

    // Which screen to show, and of which store. A memo only wakes the switch
    // below when this changes: the status itself changes every second while the countdown runs,
    // and rebuilding the screen then would empty the passphrase box and lose
    // the selected secret.
    let screen = Memo::new(move |_| {
        // A store with a key of its own is open only while its key is.
        let current = choice.current.get();
        let unlocked = status.with(|s| s.open_for(current.as_deref()));
        // Choosing a store on the locked screen must not rebuild it.
        (unlocked, unlocked.then_some(current).flatten())
    });

    view! {
        <main class="h-screen flex flex-col bg-surface text-fg">
            {move || {
                match screen.get() {
                    (false, _) => view! { <Locked status /> }.into_any(),
                    (true, Some(store)) => view! { <Open status store /> }.into_any(),
                    (true, None) => view! { <NoStore status /> }.into_any(),
                }
            }}
        </main>
    }
}

/// A button among several, the chosen one filled in.
const CHOICE: &str = "rounded border border-control px-2 py-1 hover:bg-hover aria-pressed:bg-selected aria-pressed:font-semibold aria-pressed:text-on-selected disabled:opacity-50";

/// The stores, in a drop-down, when there is more than one to choose from.
///
/// Drawn here rather than a `select`, for the reason [`ThemePicker`] gives.
#[component]
fn StorePicker() -> impl IntoView {
    let choice = expect_context::<StoreChoice>();
    // A memo, so that typing elsewhere or asking again does not close the list.
    let several = Memo::new(move |_| choice.names.get().len() > 1);
    view! {
        {move || {
            choice.problem.get().map(|e| view! { <p class=ERROR role="alert">{e}</p> })
        }}
        {move || several.get().then(|| view! { <StoreMenu /> })}
    }
}

#[component]
fn StoreMenu() -> impl IntoView {
    let choice = expect_context::<StoreChoice>();
    view! {
        <DropDown
            label="Store"
            options=Signal::derive(move || choice.names.get())
            selected=Signal::derive(move || choice.current.get().unwrap_or_default())
            on_choose=Callback::new(move |name| choice.choose(name))
        />
    }
}

/// How long this unlock is to last. It is not saved: each time the store
/// locks, this starts again at the default.
#[component]
fn KeepUnlocked(chosen: RwSignal<KeepFor>) -> impl IntoView {
    view! {
        <DropDown
            label="Keep unlocked for"
            options=Signal::derive(|| KeepFor::ALL.map(|k| k.label().to_string()).to_vec())
            selected=Signal::derive(move || chosen.get().label().to_string())
            on_choose=Callback::new(move |label: String| chosen.set(KeepFor::from_label(&label)))
        />
    }
}

/// One of several, from a list that opens under a button.
#[component]
fn DropDown(
    label: &'static str,
    options: Signal<Vec<String>>,
    selected: Signal<String>,
    on_choose: Callback<String>,
) -> impl IntoView {
    let open = RwSignal::new(false);
    let root = NodeRef::<leptos::html::Div>::new();
    let toggle = NodeRef::<leptos::html::Button>::new();
    let list = NodeRef::<leptos::html::Div>::new();

    let close = move || {
        open.set(false);
        if let Some(button) = toggle.get_untracked() {
            let _ = button.focus();
        }
    };
    // The list opens on the one chosen.
    Effect::new(move |_| {
        if let Some(list) = list.get() {
            focus(list.query_selector("[aria-selected=true]").ok().flatten());
        }
    });
    // A click anywhere else puts the list away.
    let outside = window_event_listener(leptos::ev::pointerdown, move |ev| {
        let target = ev.target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
        if open.get_untracked()
            && let Some(root) = root.get_untracked()
            && !root.contains(target.as_ref())
        {
            open.set(false);
        }
    });
    on_cleanup(move || outside.remove());

    let keys = move |ev: leptos::ev::KeyboardEvent| {
        if !open.get_untracked() {
            return;
        }
        let Some(list) = list.get_untracked() else {
            return;
        };
        let at = document().active_element();
        let to = match ev.key().as_str() {
            "ArrowDown" => at.and_then(|e| e.next_element_sibling()),
            "ArrowUp" => at.and_then(|e| e.previous_element_sibling()),
            "Home" => list.first_element_child(),
            "End" => list.last_element_child(),
            "Escape" => {
                // Not also the panel's Escape, which would hide the window.
                ev.stop_propagation();
                ev.prevent_default();
                close();
                return;
            }
            "Tab" => {
                close();
                return;
            }
            _ => return,
        };
        ev.prevent_default();
        focus(to);
    };

    view! {
        <div node_ref=root class="relative flex flex-col gap-1 text-sm" on:keydown=keys>
            <span class="text-muted">{label}</span>
            <button
                node_ref=toggle
                type="button"
                class="flex w-full items-center justify-between gap-2 rounded border border-control px-3 py-1.5 text-left hover:bg-hover"
                aria-haspopup="listbox"
                aria-expanded=move || open.get().to_string()
                aria-label=move || format!("{label}: {}", selected.get())
                on:click=move |_| open.update(|o| *o = !*o)
            >
                <span class="truncate">{move || selected.get()}</span>
                <span aria-hidden="true">"▾"</span>
            </button>
            {move || {
                open
                    .get()
                    .then(|| {
                        view! {
                            <div
                                node_ref=list
                                role="listbox"
                                aria-label=label
                                class="absolute top-full right-0 left-0 z-10 mt-1 flex max-h-48 flex-col overflow-y-auto rounded border border-control bg-surface p-1 shadow-xl"
                            >
                                {options
                                    .get()
                                    .into_iter()
                                    .map(|name| {
                                        let (mine, text) = (name.clone(), name.clone());
                                        view! {
                                            <button
                                                type="button"
                                                role="option"
                                                class="shrink-0 truncate rounded px-2 py-1 text-left hover:bg-hover aria-selected:bg-selected aria-selected:font-semibold aria-selected:text-on-selected"
                                                aria-selected=move || {
                                                    (selected.get() == mine).to_string()
                                                }
                                                on:click=move |_| {
                                                    close();
                                                    on_choose.run(name.clone());
                                                }
                                            >
                                                {text}
                                            </button>
                                        }
                                    })
                                    .collect_view()}
                            </div>
                        }
                    })
            }}
        </div>
    }
}

fn focus(element: Option<web_sys::Element>) {
    if let Some(element) = element.and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()) {
        let _ = element.focus();
    }
}

/// Unlocked, but with no store to show: why, and a way back.
#[component]
fn NoStore(status: RwSignal<Status>) -> impl IntoView {
    let choice = expect_context::<StoreChoice>();
    choice.load();
    let lock = move |_| {
        spawn_local(async move {
            if let Ok(now) = api::lock().await {
                status.set(now);
            }
        })
    };
    view! {
        <div class="m-auto flex w-80 flex-col gap-3">
            {move || {
                choice.problem.get().map(|e| view! { <p class=ERROR role="alert">{e}</p> })
            }}
            <button class=BTN on:click=lock>
                "Lock now"
            </button>
        </div>
    }
}

/// Where the chosen theme is kept, in the window's own storage.
const THEME_KEY: &str = "theme";

fn saved_theme() -> Theme {
    window()
        .local_storage()
        .ok()
        .flatten()
        .and_then(|s| s.get_item(THEME_KEY).ok().flatten())
        .map(|id| Theme::from_id(&id))
        .unwrap_or_default()
}

fn apply_theme(theme: Theme) {
    if let Some(root) = document().document_element() {
        let _ = root.set_attribute("data-theme", theme.id());
    }
    // If it cannot be saved, it still applies until the window closes.
    if let Ok(Some(storage)) = window().local_storage() {
        let _ = storage.set_item(THEME_KEY, theme.id());
    }
}

/// The themes, as buttons. Not a `select`: WebKitGTK draws that, and its list,
/// in the system's colours but with ours for the writing, which can leave white
/// on white.
#[component]
fn ThemePicker(theme: RwSignal<Theme>) -> impl IntoView {
    view! {
        <div role="group" aria-label="Theme" class="flex flex-col gap-1 text-sm">
            <span class="text-muted">"Theme"</span>
            <div class="grid grid-cols-2 gap-1">
                {Theme::ALL
                    .into_iter()
                    .map(|t| {
                        view! {
                            <button
                                type="button"
                                class=CHOICE
                                aria-pressed=move || (theme.get() == t).to_string()
                                on:click=move |_| theme.set(t)
                            >
                                {t.label()}
                            </button>
                        }
                    })
                    .collect_view()}
            </div>
        </div>
    }
}

/// The passphrase screen.
#[component]
fn Locked(status: RwSignal<Status>) -> impl IntoView {
    let theme = expect_context::<RwSignal<Theme>>();
    let choice = expect_context::<StoreChoice>();
    choice.load();
    let passphrase = RwSignal::new(String::new());
    let error = RwSignal::new(None::<String>);
    let busy = RwSignal::new(false);
    let keep = RwSignal::new(KeepFor::default());

    let submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        if busy.get() {
            return;
        }
        busy.set(true);
        error.set(None);
        let typed = passphrase.get();
        let chosen = choice.current.get_untracked().unwrap_or_default();
        spawn_local(async move {
            match api::unlock(&chosen, &typed, keep.get_untracked()).await {
                Ok(now) => status.set(now),
                Err(e) => error.set(Some(e)),
            }
            // Do not keep what was typed once it has been sent.
            passphrase.set(String::new());
            busy.set(false);
        });
    };

    // In the header's colours, so the start page and the open store match.
    view! {
        <div class="on-panel flex flex-1 overflow-y-auto">
        <form class="m-auto w-80 flex flex-col gap-3 p-2" on:submit=submit>
            <h1 class="text-xl font-semibold">"Keep Secrets Safe"</h1>
            <p class="text-sm text-muted">"The store is locked."</p>
            <StorePicker />
            <label for="passphrase" class="text-sm font-medium">"Passphrase"</label>
            <input
                id="passphrase"
                type="password"
                autocomplete="off"
                class="rounded border border-control bg-surface px-3 py-2"
                prop:value=move || passphrase.get()
                on:input:target=move |ev| passphrase.set(ev.target().value())
            />
            <KeepUnlocked chosen=keep />
            <button
                type="submit"
                class="rounded bg-accent px-3 py-2 font-medium text-on-accent hover:bg-accent-hover disabled:opacity-50"
                disabled=move || busy.get() || passphrase.get().is_empty()
            >
                {move || if busy.get() { "Unlocking…" } else { "Unlock" }}
            </button>
            {move || error.get().map(|e| view! { <p class=ERROR role="alert">{e}</p> })}
            <ThemePicker theme />
        </form>
        </div>
    }
}

pub(crate) const BTN: &str =
    "rounded border border-control px-3 py-1 text-sm hover:bg-hover disabled:opacity-50";
pub(crate) const PRIMARY: &str = "rounded bg-accent px-3 py-1 text-sm font-medium text-on-accent hover:bg-accent-hover disabled:opacity-50";
pub(crate) const DANGER: &str = "rounded bg-danger px-3 py-1 text-sm font-medium text-on-danger hover:opacity-90 disabled:opacity-50";
pub(crate) const FIELD: &str = "w-full rounded border border-control bg-surface px-3 py-1.5";
pub(crate) const ERROR: &str = "break-words text-sm text-danger";

/// What the right-hand side shows.
#[derive(Clone, PartialEq)]
enum Pane {
    Empty,
    View(String),
    New,
    /// A secret's name and the text it had when editing began.
    Edit(String, String),
    Rename(String),
}

/// The open editor's Save and Cancel, which the header shows beside "Lock now"
/// so that they stay in sight however small the window is.
#[derive(Clone, Copy)]
struct EditorActions {
    save: Callback<()>,
    cancel: Callback<()>,
    busy: RwSignal<bool>,
}

/// Shows what the store said happened, for a few seconds.
pub(crate) fn tell(notice: RwSignal<Option<String>>, lines: Vec<String>) {
    if lines.is_empty() {
        return;
    }
    notice.set(Some(lines.join(" ")));
    set_timeout(move || notice.set(None), Duration::from_secs(5));
}

/// The open store: its secrets, and what is being done to one.
#[component]
fn Open(status: RwSignal<Status>, store: String) -> impl IntoView {
    let store = StoredValue::new(store);
    provide_context(InUse(store));
    let theme = expect_context::<RwSignal<Theme>>();
    let names = RwSignal::new(Vec::<String>::new());
    let filter = RwSignal::new(String::new());
    let pane = RwSignal::new(Pane::Empty);
    let problem = RwSignal::new(None::<String>);
    let notice = RwSignal::new(None::<String>);
    let actions = RwSignal::new(None::<EditorActions>);

    let reload = Callback::new(move |_: ()| {
        let store = store.get_value();
        spawn_local(async move {
            match api::list(&store).await {
                Ok(all) => names.set(all),
                Err(e) => problem.set(Some(e)),
            }
        })
    });
    reload.run(());

    // Another machine can unlock a shared store, or lock it, at any time. Each
    // check asks the store's remote, so not too often.
    let read_only = RwSignal::new(None::<String>);
    let check = move || {
        let store = store.get_value();
        spawn_local(async move {
            if let Ok(now) = api::read_only(&store).await {
                // The answer can come after the store has locked.
                let _ = read_only.try_set(now);
            }
        })
    };
    check();
    if let Ok(timer) = set_interval_with_handle(check, Duration::from_secs(20)) {
        on_cleanup(move || timer.clear());
    }

    let lock_now = move |_| {
        // Drop whatever is on the page before asking to lock.
        pane.set(Pane::Empty);
        spawn_local(async move {
            if let Ok(now) = api::lock().await {
                status.set(now);
            }
        });
    };

    let shown = move || {
        let needle = filter.get().to_lowercase();
        names
            .get()
            .into_iter()
            .filter(|n| n.to_lowercase().contains(&needle))
            .collect::<Vec<_>>()
    };

    view! {
        <header class="on-panel flex items-center gap-3 border-b border-divider px-4 py-2">
            // The store's name wraps rather than being cut off: it says where
            // a new secret will go.
            <div class="min-w-0">
                <h1 class="break-words font-semibold">
                    {move || format!("Current Store: {}", store.get_value())}
                </h1>
                <p class="whitespace-nowrap text-sm text-muted">
                    {move || format!("locks in {}", status.get().countdown())}
                </p>
            </div>
            // Always there, so that what is put in it is announced.
            <span role="status" class="min-w-0 truncate text-sm text-ok">
                {move || notice.get()}
            </span>
            <div class="ml-auto flex shrink-0 gap-2">
                {move || {
                    actions
                        .get()
                        .map(|a| {
                            view! {
                                <button
                                    class=PRIMARY
                                    disabled=move || a.busy.get()
                                    on:click=move |_| a.save.run(())
                                >
                                    "Save"
                                </button>
                                <button class=BTN on:click=move |_| a.cancel.run(())>
                                    "Cancel"
                                </button>
                            }
                        })
                }}
                <button class=format!("whitespace-nowrap {BTN}") on:click=lock_now>
                    "Lock now"
                </button>
            </div>
        </header>
        {move || {
            read_only
                .get()
                .map(|why| view! { <p class=format!("px-4 py-2 {ERROR}") role="status">{why}</p> })
        }}
        <div class="flex min-h-0 flex-1">
            <nav class="on-panel flex w-72 min-h-0 flex-col gap-2 border-r border-divider p-3">
                <div class="flex gap-2">
                    <input
                        type="search"
                        aria-label="Search secrets"
                        placeholder="Search"
                        class=FIELD
                        prop:value=move || filter.get()
                        on:input:target=move |ev| filter.set(ev.target().value())
                    />
                    <button class=PRIMARY title="New secret" on:click=move |_| pane.set(Pane::New)>
                        "New"
                    </button>
                </div>
                {move || problem.get().map(|e| view! { <p class=ERROR role="alert">{e}</p> })}
                <ul class="min-h-0 flex-1 overflow-y-auto">
                    <For each=shown key=|n| n.clone() let:name>
                        {
                            let pick = name.clone();
                            let label = name.clone();
                            let current = name.clone();
                            view! {
                                <li>
                                    <button
                                        class="w-full truncate rounded px-2 py-1 text-left hover:bg-hover aria-[current=true]:bg-selected aria-[current=true]:font-semibold aria-[current=true]:text-on-selected"
                                        aria-current=move || {
                                            (pane.get() == Pane::View(current.clone())).then_some("true")
                                        }
                                        on:click=move |_| pane.set(Pane::View(pick.clone()))
                                    >
                                        {label}
                                    </button>
                                </li>
                            }
                        }
                    </For>
                </ul>
                <ThemePicker theme />
            </nav>
            <section class="min-w-0 flex-1 overflow-y-auto p-4">
                {move || match pane.get() {
                    Pane::Empty => {
                        view! {
                            <p class="text-muted">"Choose a secret, or make a new one."</p>
                        }
                            .into_any()
                    }
                    Pane::View(name) => view! { <Secret name pane reload notice /> }.into_any(),
                    Pane::New => {
                        view! { <Editor original=None pane reload notice actions /> }.into_any()
                    }
                    Pane::Edit(name, text) => {
                        view! { <Editor original=Some((name, text)) pane reload notice actions /> }.into_any()
                    }
                    Pane::Rename(name) => view! { <RenameForm name pane reload notice /> }.into_any(),
                }}
            </section>
        </div>
    }
}

/// One secret: its passwords, then its notes, hidden until asked for.
#[component]
fn Secret(
    name: String,
    pane: RwSignal<Pane>,
    reload: Callback<()>,
    notice: RwSignal<Option<String>>,
) -> impl IntoView {
    let name = StoredValue::new(name);
    let store_name = StoredValue::new(in_use());
    let view = RwSignal::new(SecretView::default());
    // Whether the secret could be split into passwords and notes. A secret
    // that is not text cannot, and falls back to being shown whole.
    let loaded = RwSignal::new(None::<Result<(), String>>);
    let contents = RwSignal::new(None::<Result<Shown, String>>);
    let revealed = RwSignal::new(false);
    let confirming = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);

    {
        let (store, name) = (store_name.get_value(), name.get_value());
        spawn_local(async move {
            match api::open_secret(&store, &name).await {
                Ok(v) => {
                    view.set(v);
                    loaded.set(Some(Ok(())));
                }
                Err(e) => loaded.set(Some(Err(e))),
            }
        });
    }
    // What could be undone is forgotten when the secret is closed.
    on_cleanup(move || {
        let (store, name) = (store_name.get_value(), name.get_value());
        spawn_local(async move {
            let _ = api::close_secret(&store, &name).await;
        });
    });

    // The notes when the secret is split, else the whole text as before.
    let split = move || {
        matches!(loaded.get_untracked(), Some(Ok(()))) && view.get_untracked().unsupported.is_none()
    };
    let fetch = move || {
        let (store, name, split) = (in_use(), name.get_value(), split());
        async move {
            if split {
                api::secret_notes(&store, &name).await.map(Shown::Text)
            } else {
                api::show(&store, &name).await
            }
        }
    };

    // Fetch it only when revealed, so a secret you only looked at stays on
    // the other side of the boundary.
    let reveal = move |_| {
        if revealed.get() {
            revealed.set(false);
            contents.set(None);
            return;
        }
        let got = fetch();
        spawn_local(async move {
            contents.set(Some(got.await));
            revealed.set(true);
        });
    };

    // Editing needs the notes, so fetch them first if they are not already shown.
    let edit = move |_| {
        if view.get_untracked().unsupported.is_some() {
            error.set(Some(
                "The passwords in this secret cannot be read here, so it is not edited here. \
                 Use `kss edit`."
                    .to_string(),
            ));
            return;
        }
        let name = name.get_value();
        let have = contents.get_untracked();
        let got = fetch();
        spawn_local(async move {
            let got = match have {
                Some(Ok(shown)) => Ok(shown),
                _ => got.await,
            };
            // Another secret may have been chosen while this one was fetched.
            if pane.try_get_untracked() != Some(Pane::View(name.clone())) {
                return;
            }
            match got {
                Ok(Shown::Text(text)) => pane.set(Pane::Edit(name, text)),
                // Say why it cannot be edited.
                other => {
                    contents.set(Some(other));
                    revealed.set(true);
                }
            }
        });
    };

    // Passwords or Notes. Until chosen, a secret with passwords opens on them
    // and any other on its notes.
    let tab = RwSignal::new(None::<bool>);
    let on_passwords = move || {
        tab.get().unwrap_or_else(|| {
            matches!(loaded.get(), Some(Ok(())))
                && (!view.with(|v| v.names.is_empty()) || view.with(|v| v.unsupported.is_some()))
        })
    };
    let choose = move |passwords: bool| {
        tab.set(Some(passwords));
        // Notes are put away on leaving them, as Hide does.
        if passwords {
            revealed.set(false);
            contents.set(None);
        }
    };

    let delete = Callback::new(move |_: ()| {
        confirming.set(false);
        let (store, name) = (in_use(), name.get_value());
        spawn_local(async move {
            match api::remove(&store, &name).await {
                Ok(lines) => {
                    tell(notice, lines);
                    pane.set(Pane::Empty);
                    reload.run(());
                }
                Err(e) => error.set(Some(e)),
            }
        });
    });

    view! {
        <div class="mb-3 flex flex-wrap items-center gap-3 border-b border-divider pb-3">
            <h2 class="break-all text-lg font-semibold">{move || name.get_value()}</h2>
            <div class="flex gap-2">
                <button class=BTN on:click=move |_| pane.set(Pane::Rename(name.get_value()))>
                    "Rename"
                </button>
                <button class=BTN on:click=move |_| confirming.set(true)>
                    "Delete"
                </button>
            </div>
        </div>
        {move || error.get().map(|e| view! { <p class=ERROR role="alert">{e}</p> })}
        {move || {
            // Wait until it is known whether there are passwords, so the
            // window does not open on one tab and jump to the other.
            let split = matches!(loaded.get(), Some(Ok(())));
            split
                .then(|| {
                    view! {
                        <div class="mb-3 flex gap-2" role="group" aria-label="Show">
                            <button
                                type="button"
                                class=CHOICE
                                aria-pressed=move || on_passwords().to_string()
                                on:click=move |_| choose(true)
                            >
                                "Passwords"
                            </button>
                            <button
                                type="button"
                                class=CHOICE
                                aria-pressed=move || (!on_passwords()).to_string()
                                on:click=move |_| choose(false)
                            >
                                "Notes"
                            </button>
                        </div>
                    }
                })
        }}
        {move || match loaded.get() {
            Some(Ok(())) => {
                view! {
                    <section class:hidden=move || !on_passwords() aria-label="Passwords">
                        <Passwords name=name.get_value() view notice />
                    </section>
                }
                    .into_any()
            }
            _ => ().into_any(),
        }}
        <section
            class:hidden=move || loaded.get().is_none() || on_passwords()
            aria-labelledby="notes-heading"
        >
            <div class="mb-2 flex flex-wrap items-center gap-3">
                <h3 id="notes-heading" class="font-semibold">
                    "Notes"
                </h3>
                <div class="flex gap-2">
                    <button class=BTN on:click=reveal>
                        {move || if revealed.get() { "Hide" } else { "Reveal" }}
                    </button>
                    <button class=BTN on:click=edit>
                        "Edit"
                    </button>
                </div>
            </div>
            {move || {
                contents
                    .get()
                    .map(|result| match result {
                        Ok(Shown::Text(text)) => {
                            view! {
                                <pre class="whitespace-pre-wrap break-all rounded border border-divider bg-hover p-3 font-mono text-sm">
                                    {text}
                                </pre>
                            }
                                .into_any()
                        }
                        Ok(Shown::Binary { len }) => {
                            view! {
                                <p class="text-muted">
                                    {format!("Not text ({len} bytes), so it is not shown or edited here.")}
                                </p>
                            }
                                .into_any()
                        }
                        Err(e) => view! { <p class=ERROR role="alert">{e}</p> }.into_any(),
                    })
            }}
        </section>
        {move || {
            confirming
                .get()
                .then(|| {
                    view! {
                        <Confirm
                            message=format!(
                                "Delete '{}'? If the store is not under git there is no copy and no trash.",
                                name.get_value(),
                            )
                            label="Delete"
                            danger=true
                            on_yes=delete
                            on_no=Callback::new(move |_| confirming.set(false))
                        />
                    }
                })
        }}
    }
}

/// A new secret, or new text for one that is there.
#[component]
fn Editor(
    original: Option<(String, String)>,
    pane: RwSignal<Pane>,
    reload: Callback<()>,
    notice: RwSignal<Option<String>>,
    actions: RwSignal<Option<EditorActions>>,
) -> impl IntoView {
    let editing = original.is_some();
    let (first_name, first_text) = original.clone().unwrap_or_default();
    let name = RwSignal::new(first_name.clone());
    let text = RwSignal::new(first_text);
    let error = RwSignal::new(None::<String>);
    let busy = RwSignal::new(false);
    let confirming = RwSignal::new(false);

    let write = Callback::new(move |_: ()| {
        confirming.set(false);
        busy.set(true);
        error.set(None);
        let (store, n, t) = (in_use(), name.get(), text.get());
        spawn_local(async move {
            let done = if editing {
                api::update_notes(&store, &n, &t).await.map(|c| c.notes)
            } else {
                api::add(&store, &n, &t).await
            };
            match done {
                Ok(lines) => {
                    tell(notice, lines);
                    pane.set(Pane::View(n.trim().to_string()));
                    reload.run(());
                }
                Err(e) => error.set(Some(e)),
            }
            busy.set(false);
        });
    });

    // Updating replaces what is there, so it asks first; a new secret does not.
    let save = Callback::new(move |_: ()| {
        if editing {
            confirming.set(true);
        } else {
            write.run(());
        }
    });

    let cancel = Callback::new(move |_: ()| {
        pane.set(if editing {
            Pane::View(first_name.clone())
        } else {
            Pane::Empty
        })
    });

    actions.set(Some(EditorActions { save, cancel, busy }));
    on_cleanup(move || actions.set(None));

    view! {
        <div class="flex h-full max-w-2xl flex-col gap-3">
            <h2 class="text-lg font-semibold">{if editing { "Edit notes" } else { "New secret" }}</h2>
            <label for="secret-name" class="-mb-2 text-sm font-medium">"Name"</label>
            <input
                id="secret-name"
                class=FIELD
                placeholder="Such as notes/servers"
                disabled=editing
                prop:value=move || name.get()
                on:input:target=move |ev| name.set(ev.target().value())
            />
            {move || error.get().map(|e| view! { <p class=ERROR role="alert">{e}</p> })}
            <label for="secret-text" class="-mb-2 text-sm font-medium">
                {if editing { "Notes" } else { "Contents" }}
            </label>
            <textarea
                id="secret-text"
                class="min-h-24 w-full flex-1 resize-none rounded border border-control bg-surface px-3 py-2 font-mono text-sm"
                spellcheck="false"
                autocomplete="off"
                prop:value=move || text.get()
                on:input:target=move |ev| text.set(ev.target().value())
            ></textarea>
        </div>
        {move || {
            confirming
                .get()
                .then(|| {
                    view! {
                        <Confirm
                            message=format!("Replace the notes in '{}' with this text? The passwords are kept.", name.get())
                            label="Replace"
                            danger=false
                            on_yes=write
                            on_no=Callback::new(move |_| confirming.set(false))
                        />
                    }
                })
        }}
    }
}

/// Renames a secret, or moves it into another folder.
#[component]
fn RenameForm(
    name: String,
    pane: RwSignal<Pane>,
    reload: Callback<()>,
    notice: RwSignal<Option<String>>,
) -> impl IntoView {
    let from = StoredValue::new(name.clone());
    let to = RwSignal::new(name);
    let error = RwSignal::new(None::<String>);

    let go = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let target = to.get().trim().to_string();
        let (store, from) = (in_use(), from.get_value());
        spawn_local(async move {
            match api::rename(&store, &from, &target).await {
                Ok(lines) => {
                    tell(notice, lines);
                    pane.set(Pane::View(target));
                    reload.run(());
                }
                Err(e) => error.set(Some(e)),
            }
        });
    };

    view! {
        <h2 class="mb-3 text-lg font-semibold">"Rename secret"</h2>
        <form class="flex max-w-2xl flex-col gap-3" on:submit=go>
            <label for="new-name" class="-mb-2 text-sm font-medium">"New name"</label>
            <input
                id="new-name"
                class=FIELD
                prop:value=move || to.get()
                on:input:target=move |ev| to.set(ev.target().value())
            />
            {move || error.get().map(|e| view! { <p class=ERROR role="alert">{e}</p> })}
            <div class="flex gap-2">
                <button type="submit" class=PRIMARY>
                    "Rename"
                </button>
                <button
                    type="button"
                    class=BTN
                    on:click=move |_| pane.set(Pane::View(from.get_value()))
                >
                    "Cancel"
                </button>
            </div>
        </form>
    }
}

/// A question that blocks the window until it is answered. Esc says no.
///
/// Focus moves to "Cancel", stays between the two buttons, and goes back to
/// where it was once the question is answered.
#[component]
pub(crate) fn Confirm(
    message: String,
    label: &'static str,
    danger: bool,
    on_yes: Callback<()>,
    on_no: Callback<()>,
) -> impl IntoView {
    let esc = window_event_listener(leptos::ev::keydown, move |ev| {
        if ev.key() == "Escape" {
            on_no.run(());
        }
    });
    on_cleanup(move || esc.remove());

    let open = expect_context::<DialogOpen>().0;
    open.set(true);
    on_cleanup(move || open.set(false));

    let before = StoredValue::new_local(
        document()
            .active_element()
            .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()),
    );
    on_cleanup(move || {
        if let Some(Some(element)) = before.try_get_value() {
            // Once the page has settled: what had focus may be gone by then,
            // and then this does nothing.
            set_timeout(
                move || {
                    let _ = element.focus();
                },
                Duration::ZERO,
            );
        }
    });

    let no = NodeRef::<leptos::html::Button>::new();
    let yes = NodeRef::<leptos::html::Button>::new();
    // The safe answer is the one under the Enter key.
    Effect::new(move |_| {
        if let Some(button) = no.get() {
            let _ = button.focus();
        }
    });
    // There are only two places to be, so Tab and Shift+Tab both swap them.
    let keep_focus = move |ev: leptos::ev::KeyboardEvent| {
        if ev.key() != "Tab" {
            return;
        }
        ev.prevent_default();
        let (Some(no), Some(yes)) = (no.get_untracked(), yes.get_untracked()) else {
            return;
        };
        let on_no_button = document()
            .active_element()
            .is_some_and(|e| e.is_same_node(Some(&no)));
        let _ = if on_no_button {
            yes.focus()
        } else {
            no.focus()
        };
    };

    view! {
        <div class="fixed inset-0 z-10 flex items-center justify-center bg-black/50">
            <div
                role="alertdialog"
                aria-modal="true"
                aria-label=label
                aria-describedby="confirm-message"
                class="w-96 max-w-[90vw] rounded-lg border border-divider bg-surface p-4 text-fg shadow-xl"
                on:keydown=keep_focus
            >
                <p id="confirm-message" class="mb-4">{message}</p>
                <div class="flex justify-end gap-2">
                    <button node_ref=no class=BTN on:click=move |_| on_no.run(())>
                        "Cancel"
                    </button>
                    <button
                        node_ref=yes
                        class=if danger { DANGER } else { PRIMARY }
                        on:click=move |_| on_yes.run(())
                    >
                        {label}
                    </button>
                </div>
            </div>
        </div>
    }
}
