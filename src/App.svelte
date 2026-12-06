<script lang="ts">
    import * as O from "fp-ts/Option";
    import { pipe } from "fp-ts/function";
    import { config, route } from "./lib/stores";
    import MainPage from "./routes/MainPage.svelte";
    import BookPage from "./routes/BookPage.svelte";
    import SettingsPage from "./routes/SettingsPage.svelte";

    $effect(() => {
        const theme = pipe(
            $config,
            O.fold(
                () => "gruvbox",
                (c) => c.theme,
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
    <BookPage bookId={$route.bookId} />
{/if}
