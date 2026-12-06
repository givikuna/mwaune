<script lang="ts">
    import * as O from "fp-ts/Option";
    import { pipe } from "fp-ts/function";
    import Viewer from "../components/Viewer.svelte";
    import { books, config, route } from "../lib/stores";

    interface Props {
        bookId: string;
    }

    let { bookId }: Props = $props();

    const book = $derived($books.find((b) => b.id === bookId));
    const calmModeDefault = $derived(
        pipe(
            $config,
            O.fold(
                () => false,
                (c) => c.calm_mode_default,
            ),
        ),
    );

    const goBack = (): void => {
        $route = { page: "main" };
    };
</script>

{#if book}
    <Viewer
        {book}
        {calmModeDefault}
        onBack={goBack}
    />
{:else}
    <div class="missing">
        <p>Book not found: {bookId}</p>
        <button onclick={goBack}>[← back]</button>
    </div>
{/if}
