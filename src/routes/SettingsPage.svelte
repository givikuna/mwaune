<script lang="ts">
    import { open } from "@tauri-apps/plugin-dialog";
    import * as E from "fp-ts/Either";
    import * as O from "fp-ts/Option";
    import { openLibrary, saveConfig } from "../lib/api";
    import {
        books,
        config,
        error,
        nixManagedConfig,
        route,
    } from "../lib/stores";
    import {
        ALL_THEMES,
        type AppError,
        type Config,
        type LibraryStatus,
        type Theme,
    } from "../lib/types";

    let genreDraft: string = $state("");
    let typeDraft: string = $state("");

    const updateSetting: (patch: Partial<Config>) => Promise<void> = async (
        patch: Partial<Config>,
    ): Promise<void> => {
        if (O.isNone($config)) {
            return;
        }
        const next: Config = { ...$config.value, ...patch };
        const res: E.Either<AppError, Config> = await saveConfig(next)();
        if (E.isRight(res)) {
            $config = O.some(res.right);
        } else {
            $error = O.some(res.left);
        }
    };

    const pickLibraryFolder: () => Promise<void> = async (): Promise<void> => {
        const selected: string | string[] | null = await open({
            directory: true,
            multiple:  false,
        });
        if (typeof selected !== "string") {
            return;
        }
        const res: E.Either<AppError, LibraryStatus> =
            await openLibrary(selected)();
        if (E.isRight(res)) {
            $books = res.right.books;
            $config = O.some(res.right.config);
            $nixManagedConfig = res.right.nix_managed_config;
        } else {
            $error = O.some(res.left);
        }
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
            config.json is a symlink (Nix-managed). Settings are read-only in
            the GUI.
        </p>
    {/if}

    {#if O.isSome($config)}
        {@const cfg = $config.value}
        <section>
            <h2>Library Directory</h2>
            <p class="dir-path">{cfg.data_dir}</p>
            <button
                type="button"
                class="tui-btn accent"
                onclick={pickLibraryFolder}
            >
                [open library folder]
            </button>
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
    .dir-path {
        color: var(--fg-muted);
        margin: 0 0 0.5rem 0;
    }
    .nix-notice {
        border: 1px solid var(--accent);
        padding: 0.75rem;
        color: var(--accent);
    }
    .theme-grid,
    .chip-wrap,
    .inline-row {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        align-items: center;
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
