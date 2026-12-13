<script lang="ts">
    import * as O from "fp-ts/Option";
    import { pipe } from "fp-ts/function";
    import { config, route } from "./lib/stores";
    import MainPage from "./routes/MainPage.svelte";
    import SettingsPage from "./routes/SettingsPage.svelte";
    import type { Config } from "./lib/types";

    $effect(() => {
        const theme: string = pipe(
            $config,
            O.fold(
                (): string => "gruvbox",
                (c: Config): string => c.theme,
            ),
        );
        document.documentElement.setAttribute("data-theme", theme);
    });
</script>

{#if $route.page === "main"}
    <MainPage />
{:else if $route.page === "settings"}
    <SettingsPage />
{:else}
    {#await import("./routes/BookPage.svelte") then mod}
        <mod.default
            libraryId={$route.libraryId}
            bookId={$route.bookId}
        />
    {/await}
{/if}
