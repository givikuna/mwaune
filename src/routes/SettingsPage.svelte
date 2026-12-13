<script lang="ts">
    import { onMount } from "svelte";
    import { open } from "@tauri-apps/plugin-dialog";
    import * as E from "fp-ts/Either";
    import * as O from "fp-ts/Option";
    import {
        backfillMissingPages,
        clearSyncPassword,
        getAllSyncStatuses,
        openLibrary,
        saveConfig,
        setSyncPassword,
    } from "../lib/api";
    import {
        applyLibraryStatus,
        applyLoadedLibraries,
        books,
        config,
        error,
        nixManagedConfig,
        route,
    } from "../lib/stores";
    import { slugifyLibraryId } from "../lib/utils";
    import TuiSelect, {
        type SelectOption,
    } from "../components/TuiSelect.svelte";
    import {
        ALL_GIT_PROVIDERS,
        ALL_THEMES,
        type AppError,
        type Book,
        type Config,
        type GitProvider,
        type GitRemoteConfig,
        type LibraryStatus,
        type LoadedLibrary,
        type SecondaryLibraryConfig,
        type SyncTargetStatus,
        type Theme,
    } from "../lib/types";

    const providerOptions: readonly SelectOption[] = ALL_GIT_PROVIDERS.map(
        (p: GitProvider): SelectOption => ({ value: p, label: p }),
    );

    let genreDraft: string = $state<string>("");
    let typeDraft: string = $state<string>("");
    let isBackfillingPages: boolean = $state<boolean>(false);
    let backfillNotice: string | null = $state<string | null>(null);

    let primaryProvider: GitProvider = $state<GitProvider>("github");
    let primaryRemoteUrl: string = $state<string>("");
    let primaryEncrypted: boolean = $state<boolean>(true);
    let primaryAutoPull: boolean = $state<boolean>(false);
    let primaryPasswordDraft: string = $state<string>("");

    let newLibName: string = $state<string>("");
    let newLibId: string = $state<string>("");
    let newLibIdTouched: boolean = $state<boolean>(false);
    let newLibPath: string = $state<string>("");
    let newLibHasRemote: boolean = $state<boolean>(false);
    let newLibProvider: GitProvider = $state<GitProvider>("github");
    let newLibRemoteUrl: string = $state<string>("");
    let newLibEncrypted: boolean = $state<boolean>(false);
    let newLibAutoPull: boolean = $state<boolean>(true);

    // Per-remote keyring password drafts & sync status
    let syncStatuses: readonly SyncTargetStatus[] = $state<
        readonly SyncTargetStatus[]
    >([]);
    let secretDraftByRemote: Readonly<Record<string, string>> = $state<
        Readonly<Record<string, string>>
    >({});
    let settingsNotice: string | null = $state<string | null>(null);
    let lastSyncedConfigKey: string = "";

    const missingPagesCount: number = $derived(
        $books.filter((b: Book): boolean => O.isNone(b.pages)).length,
    );

    const syncStatusFor: (libId: string) => SyncTargetStatus | undefined = (
        libId: string,
    ): SyncTargetStatus | undefined =>
        syncStatuses.find(
            (s: SyncTargetStatus): boolean => s.library_id === libId,
        );

    const syncPrimaryDraftFromConfig: (cfg: Config) => void = (
        cfg: Config,
    ): void => {
        if (cfg.git_remote) {
            primaryProvider = cfg.git_remote.provider;
            primaryRemoteUrl = cfg.git_remote.url;
            primaryEncrypted = cfg.git_remote.encrypted;
            primaryAutoPull = cfg.git_remote.auto_pull ?? false;
        } else {
            primaryProvider = "github";
            primaryRemoteUrl = "";
            primaryEncrypted = true;
            primaryAutoPull = false;
        }
    };

    $effect(() => {
        if (O.isNone($config)) {
            return;
        }
        const cfg: Config = $config.value;
        const key: string = JSON.stringify([cfg.data_dir, cfg.git_remote]);
        if (key !== lastSyncedConfigKey) {
            lastSyncedConfigKey = key;
            syncPrimaryDraftFromConfig(cfg);
        }
    });

    const refreshSyncStatuses: () => Promise<void> =
        async (): Promise<void> => {
            const res: E.Either<AppError, readonly SyncTargetStatus[]> =
                await getAllSyncStatuses()();
            if (E.isRight(res)) {
                syncStatuses = res.right;
            }
        };

    const updateSetting: (patch: Partial<Config>) => Promise<void> = async (
        patch: Partial<Config>,
    ): Promise<void> => {
        if (O.isNone($config)) {
            return;
        }
        settingsNotice = null;
        const next: Config = { ...$config.value, ...patch };
        const res: E.Either<AppError, LibraryStatus> = await saveConfig(next)();
        if (E.isRight(res)) {
            applyLibraryStatus(res.right);
            syncPrimaryDraftFromConfig(res.right.config);
            await refreshSyncStatuses();
        } else {
            $error = O.some(res.left);
        }
    };

    const runBackfillPages: (targetDataDir: string) => Promise<void> = async (
        targetDataDir: string,
    ): Promise<void> => {
        if (isBackfillingPages) {
            return;
        }
        const beforeMissing: number = $books.filter((b: Book): boolean =>
            O.isNone(b.pages),
        ).length;
        isBackfillingPages = true;
        backfillNotice = null;

        const res: E.Either<AppError, readonly LoadedLibrary[]> =
            await backfillMissingPages()();
        isBackfillingPages = false;

        if (E.isLeft(res)) {
            $error = O.some(res.left);
            return;
        }

        if (O.isSome($config) && $config.value.data_dir === targetDataDir) {
            applyLoadedLibraries(res.right, $config.value);
            const afterMissing: number = res.right.reduce<number>(
                (sum: number, lib: LoadedLibrary): number =>
                    sum
                    + lib.books.filter((b: Book): boolean => O.isNone(b.pages))
                        .length,
                0,
            );
            const filled: number = Math.max(0, beforeMissing - afterMissing);
            backfillNotice =
                filled > 0
                    ? `Detected page counts for ${filled} item${filled === 1 ? "" : "s"}.`
                    : "All page counts are up to date.";
        }
    };

    const toDialogDefaultPath: (dirPath: string) => O.Option<string> = (
        dirPath: string,
    ): O.Option<string> => {
        const trimmed: string = dirPath.trim();
        if (!trimmed) {
            return O.none;
        }
        if (trimmed === "/") {
            return O.some("/");
        }
        return O.some(`${trimmed.replace(/\/+$/, "")}/`);
    };

    const buildFolderDialogOptions: (
        title: string,
        startDir: string,
    ) => {
        readonly title:        string;
        readonly directory:    true;
        readonly multiple:     false;
        readonly defaultPath?: string;
    } = (
        title: string,
        startDir: string,
    ): {
        readonly title:        string;
        readonly directory:    true;
        readonly multiple:     false;
        readonly defaultPath?: string;
    } => {
        const maybePath: O.Option<string> = toDialogDefaultPath(startDir);
        return O.isSome(maybePath)
            ? {
                  title,
                  directory:   true,
                  multiple:    false,
                  defaultPath: maybePath.value,
              }
            : {
                  title,
                  directory: true,
                  multiple:  false,
              };
    };

    const pickLibraryFolder: () => Promise<void> = async (): Promise<void> => {
        const startDir: string = O.isSome($config)
            ? $config.value.data_dir
            : "";
        const selected: string | string[] | null = await open(
            buildFolderDialogOptions("Open Library Folder", startDir),
        );
        if (typeof selected !== "string") {
            return;
        }
        const res: E.Either<AppError, LibraryStatus> =
            await openLibrary(selected)();
        if (E.isRight(res)) {
            applyLibraryStatus(res.right);
            syncPrimaryDraftFromConfig(res.right.config);
            backfillNotice = null;
            await refreshSyncStatuses();

            const hasMissingPages: boolean = res.right.libraries.some(
                (lib: LoadedLibrary): boolean =>
                    lib.books.some((b: Book): boolean => O.isNone(b.pages)),
            );
            if (hasMissingPages) {
                void runBackfillPages(res.right.config.data_dir);
            }
        } else {
            $error = O.some(res.left);
        }
    };

    const pickSecondaryFolder: () => Promise<void> =
        async (): Promise<void> => {
            const startDir: string =
                newLibPath.trim()
                || (O.isSome($config) ? $config.value.data_dir : "");
            const selected: string | string[] | null = await open(
                buildFolderDialogOptions(
                    "Select Secondary Library Folder",
                    startDir,
                ),
            );
            if (typeof selected === "string") {
                newLibPath = selected;
            }
        };

    const savePrimaryRemote: () => Promise<void> = async (): Promise<void> => {
        const cleanUrl: string = primaryRemoteUrl.trim();
        const existingPasswordFile: string | null =
            O.isSome($config) && $config.value.git_remote
                ? $config.value.git_remote.password_file
                : null;
        const nextRemote: GitRemoteConfig | null = cleanUrl
            ? {
                  provider:      primaryProvider,
                  url:           cleanUrl,
                  encrypted:     primaryEncrypted,
                  password_file: existingPasswordFile,
                  auto_pull:     primaryAutoPull,
              }
            : null;
        await updateSetting({ git_remote: nextRemote });
        settingsNotice = nextRemote
            ? "Saved primary Git remote."
            : "Cleared primary Git remote.";
    };

    const saveKeyringSecret: (
        remoteUrl: string,
        password: string,
        onClearedDraft: () => void,
    ) => Promise<void> = async (
        remoteUrl: string,
        password: string,
        onClearedDraft: () => void,
    ): Promise<void> => {
        const clean: string = password.trim();
        if (!clean) {
            return;
        }
        const res: E.Either<AppError, void> = await setSyncPassword(
            remoteUrl,
            clean,
        )();
        if (E.isRight(res)) {
            onClearedDraft();
            settingsNotice = "Stored vault password in OS keyring.";
            await refreshSyncStatuses();
        } else {
            $error = O.some(res.left);
        }
    };

    const removeKeyringSecret: (remoteUrl: string) => Promise<void> = async (
        remoteUrl: string,
    ): Promise<void> => {
        const res: E.Either<AppError, void> =
            await clearSyncPassword(remoteUrl)();
        if (E.isRight(res)) {
            settingsNotice = "Removed vault password from OS keyring.";
            await refreshSyncStatuses();
        } else {
            $error = O.some(res.left);
        }
    };

    const addSecondaryLibrary: () => Promise<void> =
        async (): Promise<void> => {
            if (O.isNone($config)) {
                return;
            }
            const cleanName: string = newLibName.trim();
            const cleanId: string = slugifyLibraryId(newLibId || cleanName);
            const cleanPath: string = newLibPath.trim();
            if (!cleanName || !cleanId) {
                $error = O.some<AppError>({
                    kind:    "Validation",
                    message: "Secondary library requires a name and id.",
                });
                return;
            }
            if (!cleanPath && !newLibHasRemote) {
                $error = O.some<AppError>({
                    kind:    "Validation",
                    message:
                        "Provide a local folder path or attach a Git remote.",
                });
                return;
            }

            const remoteUrl: string = newLibRemoteUrl.trim();
            if (newLibHasRemote && !remoteUrl) {
                $error = O.some<AppError>({
                    kind:    "Validation",
                    message: "Enter a Git remote URL or disable Git sync.",
                });
                return;
            }

            const entry: SecondaryLibraryConfig = {
                id:         cleanId,
                name:       cleanName,
                local_path: cleanPath ? cleanPath : null,
                git_remote: newLibHasRemote
                    ? {
                          provider:      newLibProvider,
                          url:           remoteUrl,
                          encrypted:     newLibEncrypted,
                          password_file: null,
                          auto_pull:     newLibAutoPull,
                      }
                    : null,
            };

            await updateSetting({
                libraries: [...$config.value.libraries, entry],
            });

            newLibName = "";
            newLibId = "";
            newLibIdTouched = false;
            newLibPath = "";
            newLibHasRemote = false;
            newLibRemoteUrl = "";
            newLibEncrypted = false;
            newLibAutoPull = true;
            settingsNotice = `Added library '${cleanName}'.`;
        };

    const removeSecondaryLibrary: (id: string) => Promise<void> = async (
        id: string,
    ): Promise<void> => {
        if (O.isNone($config)) {
            return;
        }
        await updateSetting({
            libraries: $config.value.libraries.filter(
                (l: SecondaryLibraryConfig): boolean => l.id !== id,
            ),
        });
        settingsNotice = `Removed library '${id}' from config (files on disk untouched).`;
    };

    const addCustomGenre: () => Promise<void> = async (): Promise<void> => {
        const clean: string = genreDraft.trim();
        if (!clean || O.isNone($config)) {
            return;
        }
        const existing: readonly string[] = $config.value.custom_genres;
        if (!existing.includes(clean)) {
            await updateSetting({ custom_genres: [...existing, clean] });
        }
        genreDraft = "";
    };

    const removeCustomGenre: (genre: string) => Promise<void> = async (
        genre: string,
    ): Promise<void> => {
        if (O.isNone($config)) {
            return;
        }
        await updateSetting({
            custom_genres: $config.value.custom_genres.filter(
                (g: string): boolean => g !== genre,
            ),
        });
    };

    const addCustomType: () => Promise<void> = async (): Promise<void> => {
        const clean: string = typeDraft.trim();
        if (!clean || O.isNone($config)) {
            return;
        }
        const existing: readonly string[] = $config.value.custom_types;
        if (!existing.includes(clean)) {
            await updateSetting({ custom_types: [...existing, clean] });
        }
        typeDraft = "";
    };

    const removeCustomType: (bookType: string) => Promise<void> = async (
        bookType: string,
    ): Promise<void> => {
        if (O.isNone($config)) {
            return;
        }
        await updateSetting({
            custom_types: $config.value.custom_types.filter(
                (t: string): boolean => t !== bookType,
            ),
        });
    };

    onMount((): void => {
        void refreshSyncStatuses();
    });
</script>

<svelte:window
    onkeydown={(e: KeyboardEvent): void => {
        if (e.key === "Escape" && !(e.target instanceof HTMLInputElement)) {
            $route = { page: "main" };
        }
    }}
/>

<div class="settings-shell">
    <header class="settings-header">
        <button
            type="button"
            class="tui-btn"
            onclick={(): void => {
                $route = { page: "main" };
            }}
        >
            [← back (Esc)]
        </button>
        <h1>Settings</h1>
    </header>

    {#if $nixManagedConfig}
        <p class="nix-notice">
            config.json is a symlink (Nix-managed). Declarative settings are
            read-only here; OS keyring vault passwords remain editable below.
        </p>
    {/if}

    {#if O.isSome($error)}
        <div class="error-banner">
            <span>Error: {$error.value.message}</span>
            <button
                type="button"
                class="tui-btn ghost"
                onclick={(): void => {
                    $error = O.none;
                }}
            >
                Dismiss
            </button>
        </div>
    {/if}

    {#if settingsNotice}
        <p class="info-notice">{settingsNotice}</p>
    {/if}

    {#if O.isSome($config)}
        {@const cfg = $config.value}
        {@const primarySync = syncStatusFor("primary")}

        <section>
            <h2>Primary Library Directory</h2>
            <p class="dir-path">{cfg.data_dir}</p>
            <div class="inline-row">
                <button
                    type="button"
                    class="tui-btn accent"
                    onclick={(): void => {
                        void pickLibraryFolder();
                    }}
                >
                    [open library folder]
                </button>
                <button
                    type="button"
                    class="tui-btn"
                    disabled={isBackfillingPages || missingPagesCount === 0}
                    onclick={(): void => {
                        void runBackfillPages(cfg.data_dir);
                    }}
                >
                    {isBackfillingPages
                        ? "[scanning pages...]"
                        : `[scan missing pages (${missingPagesCount})]`}
                </button>
            </div>
            {#if backfillNotice}
                <p class="dir-path">{backfillNotice}</p>
            {/if}
        </section>

        <section>
            <h2>Primary Git Vault Remote</h2>
            <div class="inline-row">
                <TuiSelect
                    ariaLabel="Primary Git provider"
                    value={primaryProvider}
                    options={providerOptions}
                    disabled={$nixManagedConfig}
                    onChange={(next: string): void => {
                        primaryProvider = next as GitProvider;
                    }}
                />
                <input
                    class="tui-input grow-input"
                    placeholder="https://github.com/user/mwaune-vault.git"
                    disabled={$nixManagedConfig}
                    bind:value={primaryRemoteUrl}
                />
                <label class="inline-check">
                    <input
                        type="checkbox"
                        disabled={$nixManagedConfig}
                        bind:checked={primaryEncrypted}
                    />
                    AES-256 encrypted
                </label>
                <label class="inline-check">
                    <input
                        type="checkbox"
                        disabled={$nixManagedConfig}
                        bind:checked={primaryAutoPull}
                    />
                    Auto-pull
                </label>
                <button
                    type="button"
                    class="tui-btn accent"
                    disabled={$nixManagedConfig}
                    onclick={(): void => {
                        void savePrimaryRemote();
                    }}
                >
                    [save remote]
                </button>
            </div>

            {#if cfg.git_remote && cfg.git_remote.encrypted}
                {@const primaryRemote = cfg.git_remote}
                <div class="secret-panel">
                    {#if primaryRemote.password_file}
                        <p class="dir-path">
                            Password source: Nix secret file ({primaryRemote.password_file})
                        </p>
                    {:else}
                        <p class="dir-path">
                            Keyring status: {primarySync?.has_secret
                                ? "password stored"
                                : "not set"}
                        </p>
                        <div class="inline-row">
                            <input
                                class="tui-input grow-input"
                                type="password"
                                placeholder="Set primary vault password in OS keyring..."
                                bind:value={primaryPasswordDraft}
                            />
                            <button
                                type="button"
                                class="tui-btn accent"
                                onclick={(): void => {
                                    void saveKeyringSecret(
                                        primaryRemote.url,
                                        primaryPasswordDraft,
                                        (): void => {
                                            primaryPasswordDraft = "";
                                        },
                                    );
                                }}
                            >
                                [store password]
                            </button>
                            <button
                                type="button"
                                class="tui-btn danger"
                                onclick={(): void => {
                                    void removeKeyringSecret(primaryRemote.url);
                                }}
                            >
                                [clear]
                            </button>
                        </div>
                    {/if}
                </div>
            {/if}
        </section>

        <section>
            <h2>Secondary Libraries ({cfg.libraries.length})</h2>
            {#if cfg.libraries.length > 0}
                <div class="lib-list">
                    {#each cfg.libraries as sec (sec.id)}
                        {@const secStatus = syncStatusFor(sec.id)}
                        <article class="lib-card">
                            <div class="lib-card-head">
                                <div>
                                    <strong>{sec.name}</strong>
                                    <span class="muted">[{sec.id}]</span>
                                </div>
                                <button
                                    type="button"
                                    class="tui-btn danger"
                                    disabled={$nixManagedConfig}
                                    onclick={(): void => {
                                        void removeSecondaryLibrary(sec.id);
                                    }}
                                >
                                    [remove]
                                </button>
                            </div>
                            <p class="dir-path">
                                {sec.local_path
                                    ?? secStatus?.local_path
                                    ?? "(auto-managed local path)"}
                            </p>
                            {#if sec.git_remote}
                                {@const secRemote = sec.git_remote}
                                <p class="dir-path">
                                    [{secRemote.provider}] {secRemote.url} ·
                                    {secRemote.encrypted
                                        ? "AES-256"
                                        : "unencrypted"}
                                    {#if secStatus?.auto_pull}
                                        · auto-pull
                                    {/if}
                                </p>
                                {#if secRemote.encrypted}
                                    {#if secRemote.password_file}
                                        <p class="dir-path">
                                            Password file: {secRemote.password_file}
                                        </p>
                                    {:else}
                                        <div class="inline-row">
                                            <span class="muted">
                                                keyring: {secStatus?.has_secret
                                                    ? "set"
                                                    : "missing"}
                                            </span>
                                            <input
                                                class="tui-input grow-input"
                                                type="password"
                                                placeholder="Set vault password..."
                                                value={secretDraftByRemote[
                                                    secRemote.url
                                                ] ?? ""}
                                                oninput={(e: Event): void => {
                                                    const val: string = (
                                                        e.currentTarget as HTMLInputElement
                                                    ).value;
                                                    secretDraftByRemote = {
                                                        ...secretDraftByRemote,
                                                        [secRemote.url]: val,
                                                    };
                                                }}
                                            />
                                            <button
                                                type="button"
                                                class="tui-btn accent"
                                                onclick={(): void => {
                                                    void saveKeyringSecret(
                                                        secRemote.url,
                                                        secretDraftByRemote[
                                                            secRemote.url
                                                        ] ?? "",
                                                        (): void => {
                                                            const next: Record<
                                                                string,
                                                                string
                                                            > = {
                                                                ...secretDraftByRemote,
                                                            };
                                                            delete next[
                                                                secRemote.url
                                                            ];
                                                            secretDraftByRemote =
                                                                next;
                                                        },
                                                    );
                                                }}
                                            >
                                                [store]
                                            </button>
                                            <button
                                                type="button"
                                                class="tui-btn danger"
                                                onclick={(): void => {
                                                    void removeKeyringSecret(
                                                        secRemote.url,
                                                    );
                                                }}
                                            >
                                                [clear]
                                            </button>
                                        </div>
                                    {/if}
                                {/if}
                            {:else}
                                <p class="muted">Local folder only</p>
                            {/if}
                        </article>
                    {/each}
                </div>
            {/if}

            {#if !$nixManagedConfig}
                <div class="add-lib-form">
                    <div class="inline-row">
                        <input
                            class="tui-input grow-input"
                            placeholder="Display name (e.g. Research Papers)"
                            value={newLibName}
                            oninput={(e: Event): void => {
                                const val: string = (
                                    e.currentTarget as HTMLInputElement
                                ).value;
                                newLibName = val;
                                if (!newLibIdTouched) {
                                    newLibId = slugifyLibraryId(val);
                                }
                            }}
                        />
                        <input
                            class="tui-input"
                            placeholder="id (slug)"
                            value={newLibId}
                            oninput={(e: Event): void => {
                                newLibIdTouched = true;
                                newLibId = (e.currentTarget as HTMLInputElement)
                                    .value;
                            }}
                        />
                    </div>

                    <div class="inline-row">
                        <input
                            class="tui-input grow-input"
                            placeholder={newLibHasRemote
                                ? "Local path (optional — auto-managed if blank)"
                                : "Local folder path (absolute or relative to primary)"}
                            bind:value={newLibPath}
                        />
                        <button
                            type="button"
                            class="tui-btn"
                            onclick={(): void => {
                                void pickSecondaryFolder();
                            }}
                        >
                            [browse]
                        </button>
                    </div>

                    <label class="inline-check">
                        <input
                            type="checkbox"
                            bind:checked={newLibHasRemote}
                        />
                        Attach a Git vault remote to this library
                    </label>

                    {#if newLibHasRemote}
                        <div class="inline-row">
                            <TuiSelect
                                ariaLabel="Secondary Git provider"
                                value={newLibProvider}
                                options={providerOptions}
                                onChange={(next: string): void => {
                                    newLibProvider = next as GitProvider;
                                }}
                            />
                            <input
                                class="tui-input grow-input"
                                placeholder="https://codeberg.org/user/papers-vault.git"
                                bind:value={newLibRemoteUrl}
                            />
                            <label class="inline-check">
                                <input
                                    type="checkbox"
                                    bind:checked={newLibEncrypted}
                                />
                                AES-256
                            </label>
                            <label class="inline-check">
                                <input
                                    type="checkbox"
                                    bind:checked={newLibAutoPull}
                                />
                                Auto-pull
                            </label>
                        </div>
                    {/if}

                    <div>
                        <button
                            type="button"
                            class="tui-btn accent"
                            onclick={(): void => {
                                void addSecondaryLibrary();
                            }}
                        >
                            [+ add secondary library]
                        </button>
                    </div>
                </div>
            {/if}
        </section>

        <section>
            <h2>Theme</h2>
            <div class="theme-grid">
                {#each ALL_THEMES as theme (theme)}
                    <button
                        type="button"
                        class="tui-btn"
                        disabled={$nixManagedConfig}
                        class:active={cfg.theme === theme}
                        onclick={(): void => {
                            void updateSetting({ theme: theme as Theme });
                        }}
                    >
                        [{theme}]
                    </button>
                {/each}
            </div>
        </section>

        <section>
            <h2>Defaults</h2>
            <label>
                <input
                    type="checkbox"
                    disabled={$nixManagedConfig}
                    checked={cfg.calm_mode_default}
                    onchange={(e: Event): void => {
                        const target: HTMLInputElement =
                            e.currentTarget as HTMLInputElement;
                        void updateSetting({
                            calm_mode_default: target.checked,
                        });
                    }}
                />
                Open books in Calm Mode by default
            </label>
            <label>
                <input
                    type="checkbox"
                    disabled={$nixManagedConfig}
                    checked={cfg.auto_extract_metadata}
                    onchange={(e: Event): void => {
                        const target: HTMLInputElement =
                            e.currentTarget as HTMLInputElement;
                        void updateSetting({
                            auto_extract_metadata: target.checked,
                        });
                    }}
                />
                Auto-extract metadata on upload (opt-in)
            </label>
        </section>

        <section>
            <h2>Custom Genres</h2>
            <div class="chip-wrap">
                {#each cfg.custom_genres as g (g)}
                    <span class="chip">
                        {g}
                        <button
                            type="button"
                            class="tui-btn danger"
                            disabled={$nixManagedConfig}
                            onclick={(): void => {
                                void removeCustomGenre(g);
                            }}
                        >
                            [x]
                        </button>
                    </span>
                {/each}
            </div>
            <div class="inline-row">
                <input
                    class="tui-input"
                    placeholder="New custom genre..."
                    disabled={$nixManagedConfig}
                    bind:value={genreDraft}
                    onkeydown={(e: KeyboardEvent): void => {
                        if (e.key === "Enter") {
                            e.preventDefault();
                            void addCustomGenre();
                        }
                    }}
                />
                <button
                    type="button"
                    class="tui-btn accent"
                    disabled={$nixManagedConfig}
                    onclick={(): void => {
                        void addCustomGenre();
                    }}
                >
                    [+ add]
                </button>
            </div>
        </section>

        <section>
            <h2>Custom Book Types</h2>
            <div class="chip-wrap">
                {#each cfg.custom_types as t (t)}
                    <span class="chip">
                        {t}
                        <button
                            type="button"
                            class="tui-btn danger"
                            disabled={$nixManagedConfig}
                            onclick={(): void => {
                                void removeCustomType(t);
                            }}
                        >
                            [x]
                        </button>
                    </span>
                {/each}
            </div>
            <div class="inline-row">
                <input
                    class="tui-input"
                    placeholder="New custom type (e.g. thesis, zine)..."
                    disabled={$nixManagedConfig}
                    bind:value={typeDraft}
                    onkeydown={(e: KeyboardEvent): void => {
                        if (e.key === "Enter") {
                            e.preventDefault();
                            void addCustomType();
                        }
                    }}
                />
                <button
                    type="button"
                    class="tui-btn accent"
                    disabled={$nixManagedConfig}
                    onclick={(): void => {
                        void addCustomType();
                    }}
                >
                    [+ add]
                </button>
            </div>
        </section>
    {/if}
</div>

<style>
    .settings-shell {
        min-height: 100vh;
        background: var(--bg);
        color: var(--fg);
        padding: 2rem;
        display: flex;
        flex-direction: column;
        gap: 1.5rem;
    }
    .settings-header {
        display: flex;
        align-items: center;
        gap: 1rem;
        border-bottom: 1px solid var(--border);
        padding-bottom: 0.75rem;
    }
    h1 {
        margin: 0;
        font-size: 1.3rem;
        color: var(--accent);
    }
    h2 {
        margin: 0 0 0.5rem 0;
        font-size: 1rem;
        color: var(--info);
    }
    .dir-path,
    .muted {
        color: var(--fg-muted);
        margin: 0 0 0.45rem 0;
        font-size: 0.85rem;
        word-break: break-all;
    }
    .nix-notice {
        border: 1px solid var(--accent);
        padding: 0.75rem;
        color: var(--accent);
        margin: 0;
    }
    .error-banner {
        background: color-mix(in srgb, var(--danger) 14%, var(--bg-alt));
        border: 1px solid color-mix(in srgb, var(--danger) 55%, var(--border));
        border-radius: 3px;
        color: var(--danger);
        padding: 0.45rem 0.75rem;
        display: flex;
        justify-content: space-between;
        align-items: center;
        font-size: 0.86rem;
    }
    .info-notice {
        border: 1px solid var(--accent-2);
        padding: 0.6rem 0.75rem;
        color: var(--accent-2);
        margin: 0;
        font-size: 0.86rem;
    }
    .theme-grid,
    .chip-wrap,
    .inline-row {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        align-items: center;
    }
    .grow-input {
        flex: 1;
        min-width: 14rem;
    }
    .inline-check {
        display: inline-flex;
        align-items: center;
        gap: 0.4rem;
        margin: 0;
        font-size: 0.86rem;
    }
    .secret-panel,
    .add-lib-form {
        margin-top: 0.65rem;
        padding: 0.75rem;
        border: 1px solid var(--border);
        border-radius: 3px;
        background: var(--bg-alt);
        display: flex;
        flex-direction: column;
        gap: 0.55rem;
    }
    .lib-list {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
    }
    .lib-card {
        border: 1px solid var(--border);
        border-radius: 3px;
        background: var(--bg-alt);
        padding: 0.75rem;
        display: flex;
        flex-direction: column;
        gap: 0.35rem;
    }
    .lib-card-head {
        display: flex;
        justify-content: space-between;
        align-items: center;
        gap: 0.5rem;
    }
    .chip-wrap {
        margin-bottom: 0.5rem;
    }
    .chip {
        display: inline-flex;
        align-items: center;
        gap: 0.25rem;
        padding: 0.15rem 0.45rem;
        background: var(--bg-elev);
        border: 1px solid var(--border);
    }
    .active {
        color: var(--accent);
        font-weight: bold;
    }
    label {
        display: block;
        margin: 0.5rem 0;
    }
</style>
