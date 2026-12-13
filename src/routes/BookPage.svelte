<script lang="ts">
    import * as O from "fp-ts/Option";
    import { pipe } from "fp-ts/function";
    import Viewer from "../components/Viewer.svelte";

    import { books, config, markLibraryDirty, route } from "../lib/stores";
    import type { Book, Config, PdfDarkMode, Progress } from "../lib/types";

    interface Props {
        readonly libraryId: string;
        readonly bookId:    string;
    }

    let { libraryId, bookId }: Props = $props();

    const book: Book | undefined = $derived(
        $books.find(
            (b: Book): boolean => b.id === bookId && b.library_id === libraryId,
        ),
    );
    const calmModeDefault: boolean = $derived(
        pipe(
            $config,
            O.fold(
                (): boolean => false,
                (c: Config): boolean => c.calm_mode_default,
            ),
        ),
    );

    const goBack: () => void = (): void => {
        $route = { page: "main" };
    };

    const handleProgressSaved: (progress: Progress) => void = (
        progress: Progress,
    ): void => {
        $books = $books.map((b: Book): Book =>
            b.id === bookId && b.library_id === libraryId
                ? {
                      ...b,
                      progress,
                      read: b.read || progress.percentage >= 0.99,
                  }
                : b,
        );
        markLibraryDirty(libraryId);
    };

    const handleDarkModeChanged: (mode: PdfDarkMode) => void = (
        mode: PdfDarkMode,
    ): void => {
        $books = $books.map((b: Book): Book =>
            b.id === bookId && b.library_id === libraryId
                ? { ...b, pdf_dark_mode: mode }
                : b,
        );
        markLibraryDirty(libraryId);
    };
</script>

{#if book}
    <Viewer
        {book}
        {calmModeDefault}
        onBack={goBack}
        onProgressSaved={handleProgressSaved}
        onDarkModeChanged={handleDarkModeChanged}
    />
{:else}
    <div class="missing">
        <p>Book not found: {bookId}</p>
        <button
            type="button"
            class="tui-btn"
            onclick={goBack}
        >
            [← back]
        </button>
    </div>
{/if}
