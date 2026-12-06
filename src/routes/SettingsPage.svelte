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
    import { ALL_THEMES, type Config, type Theme } from "../lib/types";

    const updateSetting = async (patch: Partial<Config>): Promise<void> => {
        if (O.isNone($config)) return;
        const next: Config = { ...$config.value, ...patch };
        const res = await saveConfig(next)();
        if (E.isRight(res)) {
            $config = O.some(res.right);
        } else {
            $error = O.some(res.left);
        }
    };

    const pickLibraryFolder = async (): Promise<void> => {
        const selected = await open({ directory: true, multiple: false });
        if (typeof selected !== "string") return;
        const res = await openLibrary(selected)();
        if (E.isRight(res)) {
            $books = res.right.books;
            $config = O.some(res.right.config);
            $nixManagedConfig = res.right.nix_managed_config;
        } else {
            $error = O.some(res.left);
        }
    };
</script>

<div class="settings-shell">
    <header>
        <button onclick={() => ($route = { page: "main" })}>[← back]</button>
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
            <p>{cfg.data_dir}</p>
            <button onclick={pickLibraryFolder}>[open library folder]</button>
        </section>

        <section>
            <h2>Theme</h2>
            <div class="theme-grid">
                {#each ALL_THEMES as theme (theme)}
                    <button
                        disabled={$nixManagedConfig}
                        class:active={cfg.theme === theme}
                        onclick={() => updateSetting({ theme: theme as Theme })}
                    >
                        [{theme}]
                    </button>
                {/each}
            </div>
        </section>

        <section>
            <label>
                <input
                    type="checkbox"
                    disabled={$nixManagedConfig}
                    checked={cfg.calm_mode_default}
                    onchange={(e) =>
                        updateSetting({
                            calm_mode_default: e.currentTarget.checked,
                        })}
                />
                Open books in Calm Mode by default
            </label>
            <label>
                <input
                    type="checkbox"
                    disabled={$nixManagedConfig}
                    checked={cfg.auto_extract_metadata}
                    onchange={(e) =>
                        updateSetting({
                            auto_extract_metadata: e.currentTarget.checked,
                        })}
                />
                Auto-extract metadata on upload (opt-in)
            </label>
        </section>
    {/if}
</div>

<style>
    .settings-shell {
        min-height: 100vh;
        background: var(--bg);
        color: var(--fg);
        padding: 2rem;
        font-family: "JetBrains Mono", "Fira Code", monospace;
        display: flex;
        flex-direction: column;
        gap: 1.5rem;
    }
    .nix-notice {
        border: 1px solid var(--accent);
        padding: 0.75rem;
        color: var(--accent);
    }
    .theme-grid {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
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
