<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import * as E from "fp-ts/Either";
    import * as O from "fp-ts/Option";
    import * as TE from "fp-ts/TaskEither";
    import { pipe } from "fp-ts/function";
    import {
        backfillMissingPages,
        deleteBook,
        getLibraryStatus,
        syncAutoPullLibraries,
        updateBook,
    } from "../lib/api";
    import {
        applyLibraryStatus,
        applyLoadedLibraries,
        books,
        config,
        dirtyLibraries,
        error,
        filteredBooks,
        filters,
        isLoading,
        librarySummaries,
        markLibraryDirty,
        route,
    } from "../lib/stores";
    import { bookKey, emptyUpdateBookPayload } from "../lib/utils";
    import AddBookModal from "../components/AddBookModal.svelte";
    import BookCard from "../components/BookCard.svelte";
    import CitationModal from "../components/CitationModal.svelte";
    import EditBookModal from "../components/EditBookModal.svelte";
    import FilterBar from "../components/FilterBar.svelte";
    import SyncModal from "../components/SyncModal.svelte";
    import type {
        AppError,
        AutoPullError,
        AutoPullSummary,
        Book,
        FilterOptions,
        LibraryStatus,
        LibrarySummary,
        LoadedLibrary,
    } from "../lib/types";

    let searchQuery: string = $state<string>("");
    let searchInput: HTMLInputElement | null = $state<HTMLInputElement | null>(
        null,
    );
    let showAddModal: boolean = $state<boolean>(false);
    let showSyncModal: boolean = $state<boolean>(false);
    let editingBook: Book | null = $state<Book | null>(null);
    let citingBook: Book | null = $state<Book | null>(null);
    let deletingBook: Book | null = $state<Book | null>(null);
    let isDeleting: boolean = $state<boolean>(false);
    let focusedIndex: number = $state<number>(0);
    let autoPullNotice: string | null = $state<string | null>(null);
    let isAutoPulling: boolean = false;
    let autoPullTimer: ReturnType<typeof setInterval> | null = null;

    const runAutoPullCheck: () => Promise<void> = async (): Promise<void> => {
        if (isAutoPulling) {
            return;
        }
        isAutoPulling = true;
        autoPullNotice = "checking external repos...";

        const res: E.Either<AppError, AutoPullSummary> =
            await syncAutoPullLibraries()();
        isAutoPulling = false;

        if (E.isLeft(res)) {
            autoPullNotice = null;
            $error = O.some(res.left);
            return;
        }

        const summary: AutoPullSummary = res.right;
        if (summary.updated.length > 0) {
            const refreshed: E.Either<AppError, LibraryStatus> =
                await getLibraryStatus()();
            if (E.isRight(refreshed)) {
                applyLibraryStatus(refreshed.right);
            }
            autoPullNotice = `pulled ${summary.updated.length} updated repo${summary.updated.length === 1 ? "" : "s"}`;
        } else if (summary.errors.length > 0) {
            const detail: string = summary.errors
                .map(
                    (err: AutoPullError): string =>
                        `${err.library_id}: ${err.message}`,
                )
                .join("; ");
            autoPullNotice = `sync error (${summary.errors.length} repo${summary.errors.length === 1 ? "" : "s"})`;
            $error = O.some<AppError>({
                kind:    "Network",
                message: `Git auto-pull failed — ${detail}`,
            });
        } else if (summary.skipped.length > 0) {
            autoPullNotice = `sync skipped (${summary.skipped.join(", ")}: password missing — press S)`;
        } else {
            autoPullNotice = null;
        }
    };

    const customGenres: readonly string[] = $derived(
        O.isSome($config) ? $config.value.custom_genres : [],
    );
    const customTypes: readonly string[] = $derived(
        O.isSome($config) ? $config.value.custom_types : [],
    );
    const activeLibraryScope: string | null = $derived(
        O.isSome($filters.library_id) ? $filters.library_id.value : null,
    );
    const hasAnyRemote: boolean = $derived(
        $librarySummaries.some(
            (lib: LibrarySummary): boolean => lib.has_remote,
        ),
    );
    const dirtyCount: number = $derived($dirtyLibraries.size);

    const libraryNameFor: (libId: string) => string = (libId: string): string =>
        $librarySummaries.find((s: LibrarySummary): boolean => s.id === libId)
            ?.name ?? libId;

    const setLibraryScope: (next: O.Option<string>) => void = (
        next: O.Option<string>,
    ): void => {
        filters.update((prev: FilterOptions): FilterOptions => ({
            ...prev,
            library_id: next,
        }));
    };

    const cycleLibraryScope: (delta: number) => void = (
        delta: number,
    ): void => {
        if ($librarySummaries.length <= 1) {
            return;
        }
        const scopes: readonly O.Option<string>[] = [
            O.none,
            ...$librarySummaries.map((lib: LibrarySummary): O.Option<string> =>
                O.some(lib.id),
            ),
        ];
        const currentIdx: number = scopes.findIndex(
            (scope: O.Option<string>): boolean =>
                O.isNone(scope)
                    ? O.isNone($filters.library_id)
                    : O.isSome($filters.library_id)
                      && scope.value === $filters.library_id.value,
        );
        const startIdx: number = currentIdx >= 0 ? currentIdx : 0;
        const nextIdx: number =
            (startIdx + delta + scopes.length) % scopes.length;
        const nextScope: O.Option<string> | undefined = scopes[nextIdx];
        if (nextScope) {
            setLibraryScope(nextScope);
        }
    };

    const runBackfillMissingPages: (
        targetDataDir: string,
    ) => Promise<void> = async (targetDataDir: string): Promise<void> => {
        const res: E.Either<AppError, readonly LoadedLibrary[]> =
            await backfillMissingPages()();
        if (
            E.isRight(res)
            && O.isSome($config)
            && $config.value.data_dir === targetDataDir
        ) {
            applyLoadedLibraries(res.right, $config.value);
        }
    };

    const loadLibrary: () => Promise<void> = pipe(
        getLibraryStatus(),
        TE.match(
            (err: AppError): void => {
                $error = O.some(err);
                $isLoading = false;
            },
            (status: LibraryStatus): void => {
                applyLibraryStatus(status);
                $isLoading = false;

                const hasMissingPages: boolean = status.libraries.some(
                    (lib: LoadedLibrary): boolean =>
                        lib.books.some((b: Book): boolean => O.isNone(b.pages)),
                );
                if (hasMissingPages) {
                    void runBackfillMissingPages(status.config.data_dir);
                }

                const hasAnyConfiguredRemote: boolean =
                    status.config.git_remote !== null
                    || status.config.libraries.some(
                        (sec: { readonly git_remote: unknown }): boolean =>
                            sec.git_remote !== null,
                    );
                if (hasAnyConfiguredRemote) {
                    void runAutoPullCheck();
                }
            },
        ),
    );

    const confirmDelete: (book: Book) => Promise<void> = async (
        book: Book,
    ): Promise<void> => {
        if (isDeleting) {
            return;
        }
        isDeleting = true;
        const res: E.Either<AppError, void> = await deleteBook(
            book.library_id,
            book.id,
        )();
        isDeleting = false;
        if (E.isRight(res)) {
            $books = $books.filter(
                (b: Book): boolean =>
                    !(b.id === book.id && b.library_id === book.library_id),
            );
            markLibraryDirty(book.library_id);
            deletingBook = null;
        } else {
            $error = O.some(res.left);
            deletingBook = null;
        }
    };

    const handleToggleRead: (book: Book) => Promise<void> = async (
        book: Book,
    ): Promise<void> => {
        const res: E.Either<AppError, Book> = await updateBook(
            book.library_id,
            book.id,
            {
                ...emptyUpdateBookPayload,
                read: O.some(!book.read),
            },
        )();
        if (E.isRight(res)) {
            const updated: Book = res.right;
            $books = $books.map((b: Book): Book =>
                b.id === updated.id && b.library_id === updated.library_id
                    ? updated
                    : b,
            );
            markLibraryDirty(updated.library_id);
        } else {
            $error = O.some(res.left);
        }
    };

    const handleKeydown: (e: KeyboardEvent) => void = (
        e: KeyboardEvent,
    ): void => {
        if (deletingBook) {
            if (e.key === "Escape" && !isDeleting) {
                e.preventDefault();
                deletingBook = null;
            } else if (e.key === "Enter" && !isDeleting) {
                e.preventDefault();
                void confirmDelete(deletingBook);
            }
            return;
        }
        if (showAddModal || showSyncModal || citingBook || editingBook) {
            return;
        }
        if (
            e.target instanceof HTMLInputElement
            || e.target instanceof HTMLTextAreaElement
            || e.target instanceof HTMLSelectElement
        ) {
            if (e.key === "Escape") {
                (e.target as HTMLElement).blur();
            }
            return;
        }

        if (e.key === "/") {
            e.preventDefault();
            searchInput?.focus();
        } else if (e.key === "u") {
            e.preventDefault();
            showAddModal = true;
        } else if (e.key === "s") {
            $route = { page: "settings" };
        } else if (e.key === "S") {
            e.preventDefault();
            showSyncModal = true;
        } else if (e.key === "[") {
            e.preventDefault();
            cycleLibraryScope(-1);
        } else if (e.key === "]") {
            e.preventDefault();
            cycleLibraryScope(1);
        } else if (e.key === "j" || e.key === "ArrowDown") {
            e.preventDefault();
            focusedIndex = Math.min(
                focusedIndex + 1,
                Math.max(0, $filteredBooks.length - 1),
            );
        } else if (e.key === "k" || e.key === "ArrowUp") {
            e.preventDefault();
            focusedIndex = Math.max(0, focusedIndex - 1);
        } else if (e.key === "Enter") {
            const target: Book | undefined = $filteredBooks[focusedIndex];
            if (target) {
                $route = {
                    page:      "book",
                    libraryId: target.library_id,
                    bookId:    target.id,
                };
            }
        } else if (e.key === "c") {
            const target: Book | undefined = $filteredBooks[focusedIndex];
            if (target) {
                citingBook = target;
            }
        } else if (e.key === "e") {
            const target: Book | undefined = $filteredBooks[focusedIndex];
            if (target) {
                editingBook = target;
            }
        } else if (e.key === "r") {
            const target: Book | undefined = $filteredBooks[focusedIndex];
            if (target) {
                void handleToggleRead(target);
            }
        }
    };

    $effect(() => {
        const nextQuery: O.Option<string> = searchQuery.trim()
            ? O.some(searchQuery)
            : O.none;
        filters.update((prev: FilterOptions): FilterOptions => ({
            ...prev,
            query: nextQuery,
        }));
    });

    $effect(() => {
        if (focusedIndex >= $filteredBooks.length) {
            focusedIndex = Math.max(0, $filteredBooks.length - 1);
        }
    });

    onMount((): void => {
        $isLoading = true;
        void loadLibrary();
        autoPullTimer = setInterval((): void => {
            if (hasAnyRemote) {
                void runAutoPullCheck();
            }
        }, 300_000);
    });

    onDestroy((): void => {
        if (autoPullTimer !== null) {
            clearInterval(autoPullTimer);
        }
    });
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="shell">
    <header class="topbar">
        <div class="search-wrap">
            <input
                bind:this={searchInput}
                class="tui-input search-input"
                type="search"
                aria-label="Search library"
                placeholder="Search..."
                bind:value={searchQuery}
            />
            <kbd class="kbd search-kbd">/</kbd>
        </div>

        <div class="topbar-actions">
            <button
                type="button"
                class="tui-btn"
                class:accent={dirtyCount > 0 && hasAnyRemote}
                onclick={(): void => {
                    showSyncModal = true;
                }}
            >
                <span>
                    {dirtyCount > 0 && hasAnyRemote
                        ? `Sync (${dirtyCount}*)`
                        : "Sync"}
                </span>
                <kbd class="kbd">S</kbd>
            </button>
            <button
                type="button"
                class="tui-btn accent"
                onclick={(): void => {
                    showAddModal = true;
                }}
            >
                <span>Upload</span>
                <kbd class="kbd">u</kbd>
            </button>
            <button
                type="button"
                class="tui-btn"
                onclick={(): void => {
                    $route = { page: "settings" };
                }}
            >
                <span>Settings</span>
                <kbd class="kbd">s</kbd>
            </button>
        </div>
    </header>

    {#if $librarySummaries.length > 1}
        <nav
            class="library-bar"
            aria-label="Libraries"
        >
            <button
                type="button"
                class="lib-tab"
                class:active={activeLibraryScope === null}
                onclick={(): void => setLibraryScope(O.none)}
            >
                All ({$books.length})
            </button>
            {#each $librarySummaries as lib (lib.id)}
                <button
                    type="button"
                    class="lib-tab"
                    class:active={activeLibraryScope === lib.id}
                    onclick={(): void => setLibraryScope(O.some(lib.id))}
                >
                    {lib.name} ({lib.book_count}){$dirtyLibraries.has(lib.id)
                        ? "*"
                        : ""}
                </button>
            {/each}
        </nav>
    {/if}

    <FilterBar
        library={$books}
        {customGenres}
        {customTypes}
        filters={$filters}
        onChange={(next: FilterOptions): void => {
            $filters = next;
        }}
    />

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

    <main class="main-area">
        {#if $isLoading}
            <p class="status">Loading library...</p>
        {:else if $filteredBooks.length === 0}
            <div class="empty-state">
                <p>No matching books.</p>
                <p class="empty-hint">
                    Press <kbd class="kbd">u</kbd> to upload a book or paper.
                </p>
            </div>
        {:else}
            <ul class="book-list">
                {#each $filteredBooks as book, i (bookKey(book))}
                    <BookCard
                        {book}
                        libraryBadge={$librarySummaries.length > 1
                        && activeLibraryScope === null
                            ? libraryNameFor(book.library_id)
                            : null}
                        focused={i === focusedIndex}
                        onFocus={(): void => {
                            focusedIndex = i;
                        }}
                        onOpen={(): void => {
                            $route = {
                                page: "book",
                                libraryId: book.library_id,
                                bookId: book.id,
                            };
                        }}
                        onEdit={(): void => {
                            editingBook = book;
                        }}
                        onCite={(): void => {
                            citingBook = book;
                        }}
                        onToggleRead={(): void => {
                            void handleToggleRead(book);
                        }}
                        onDelete={(): void => {
                            deletingBook = book;
                        }}
                    />
                {/each}
            </ul>
        {/if}
    </main>

    <footer
        class="statusbar"
        aria-label="Keyboard shortcuts"
    >
        <div class="status-hints">
            <span><kbd class="kbd">/</kbd> search</span>
            <span><kbd class="kbd">j</kbd>/<kbd class="kbd">k</kbd> move</span>
            <span><kbd class="kbd">Enter</kbd> open</span>
            <span><kbd class="kbd">e</kbd> edit</span>
            <span><kbd class="kbd">c</kbd> cite</span>
            <span><kbd class="kbd">r</kbd> read</span>
            {#if $librarySummaries.length > 1}
                <span>
                    <kbd class="kbd">&#91;</kbd>/<kbd class="kbd">&#93;</kbd> library
                </span>
            {/if}
            <span><kbd class="kbd">S</kbd> sync</span>
        </div>
        <span class="status-count">
            {#if autoPullNotice}
                {autoPullNotice} ·
            {/if}
            {$filteredBooks.length} / {$books.length} items
        </span>
    </footer>
</div>

{#if showSyncModal}
    <SyncModal
        onClose={(): void => {
            showSyncModal = false;
        }}
    />
{/if}

{#if showAddModal}
    <AddBookModal
        library={$books}
        libraries={$librarySummaries}
        defaultLibraryId={activeLibraryScope ?? "primary"}
        config={$config}
        onAdded={(created: Book): void => {
            $books = [
                created,
                ...$books.filter(
                    (b: Book): boolean =>
                        !(
                            b.id === created.id
                            && b.library_id === created.library_id
                        ),
                ),
            ];
            markLibraryDirty(created.library_id);
            showAddModal = false;
        }}
        onClose={(): void => {
            showAddModal = false;
        }}
    />
{/if}

{#if editingBook}
    <EditBookModal
        book={editingBook}
        library={$books}
        config={$config}
        onSaved={(updated: Book): void => {
            $books = $books.map((b: Book): Book =>
                b.id === updated.id && b.library_id === updated.library_id
                    ? updated
                    : b,
            );
            markLibraryDirty(updated.library_id);
            editingBook = null;
        }}
        onClose={(): void => {
            editingBook = null;
        }}
    />
{/if}

{#if citingBook}
    <CitationModal
        book={citingBook}
        onClose={(): void => {
            citingBook = null;
        }}
    />
{/if}

{#if deletingBook}
    {@const pendingBook: Book = deletingBook}
    <div
        class="confirm-backdrop"
        role="alertdialog"
        aria-modal="true"
        aria-label="Confirm book deletion"
    >
        <div class="confirm-box">
            <header class="confirm-header">
                <h2>Delete Book</h2>
                <button
                    type="button"
                    class="tui-btn ghost"
                    disabled={isDeleting}
                    onclick={(): void => {
                        deletingBook = null;
                    }}
                >
                    <span>Cancel</span>
                    <kbd class="kbd">Esc</kbd>
                </button>
            </header>

            <p class="confirm-message">
                Permanently delete <strong>{pendingBook.title}</strong>?
            </p>
            <p class="confirm-subtext">
                This removes the file, cover image, and all notes from disk.
            </p>

            <footer class="confirm-actions">
                <button
                    type="button"
                    class="tui-btn"
                    disabled={isDeleting}
                    onclick={(): void => {
                        deletingBook = null;
                    }}
                >
                    Cancel
                </button>
                <button
                    type="button"
                    class="tui-btn danger"
                    disabled={isDeleting}
                    onclick={(): void => {
                        void confirmDelete(pendingBook);
                    }}
                >
                    <span>{isDeleting ? "Deleting..." : "Delete"}</span>
                    <kbd class="kbd">Enter</kbd>
                </button>
            </footer>
        </div>
    </div>
{/if}

<style>
    .shell {
        background-color: var(--bg);
        color: var(--fg);
        min-height: 100vh;
        display: flex;
        flex-direction: column;
        padding: 1.25rem 1.75rem 0.75rem;
    }
    .topbar {
        display: flex;
        justify-content: space-between;
        align-items: center;
        gap: 1rem;
        padding-bottom: 0.9rem;
        border-bottom: 1px solid var(--border);
    }
    .search-wrap {
        position: relative;
        flex: 1;
        max-width: 28rem;
        display: flex;
        align-items: center;
    }
    .search-input {
        width: 100%;
        padding-right: 2.2rem;
    }
    .search-kbd {
        position: absolute;
        right: 0.45rem;
        pointer-events: none;
    }
    .topbar-actions {
        display: flex;
        gap: 0.5rem;
        align-items: center;
    }
    .library-bar {
        display: flex;
        flex-wrap: wrap;
        gap: 0.4rem;
        padding: 0.65rem 0;
        border-bottom: 1px solid var(--border);
    }
    .lib-tab {
        background: var(--bg-alt);
        color: var(--fg-muted);
        border: 1px solid var(--border);
        border-radius: 3px;
        padding: 0.24rem 0.6rem;
        font-family: inherit;
        font-size: 0.82rem;
        cursor: pointer;
    }
    .lib-tab:hover {
        color: var(--fg);
        border-color: var(--border-strong, var(--border));
    }
    .lib-tab.active {
        color: var(--accent);
        border-color: var(--accent);
        background: color-mix(in srgb, var(--accent) 10%, var(--bg-alt));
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
        margin-bottom: 0.9rem;
        font-size: 0.86rem;
    }
    .main-area {
        flex: 1;
        min-height: 0;
    }
    .status {
        color: var(--fg-muted);
        padding: 1.5rem 0;
    }
    .empty-state {
        display: flex;
        flex-direction: column;
        align-items: center;
        justify-content: center;
        gap: 0.35rem;
        padding: 4.5rem 1rem;
        color: var(--fg-muted);
        border: 1px dashed var(--border);
        border-radius: 3px;
    }
    .empty-state p {
        margin: 0;
    }
    .empty-hint {
        font-size: 0.84rem;
    }
    .book-list {
        list-style: none;
        padding: 0;
        margin: 0;
    }
    .statusbar {
        display: flex;
        justify-content: space-between;
        align-items: center;
        gap: 1rem;
        margin-top: 1.25rem;
        padding-top: 0.65rem;
        border-top: 1px solid var(--border);
        font-size: 0.78rem;
        color: var(--fg-muted);
    }
    .status-hints {
        display: flex;
        flex-wrap: wrap;
        gap: 0.9rem;
        align-items: center;
    }
    .status-count {
        color: var(--info);
    }
    .confirm-backdrop {
        position: fixed;
        inset: 0;
        background: rgba(0, 0, 0, 0.72);
        display: flex;
        align-items: center;
        justify-content: center;
        z-index: 60;
        padding: 1rem;
    }
    .confirm-box {
        width: min(440px, 100%);
        background: var(--bg);
        border: 1px solid color-mix(in srgb, var(--danger) 55%, var(--border));
        border-radius: 4px;
        padding: 1.15rem;
        display: flex;
        flex-direction: column;
        gap: 0.75rem;
        box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5);
    }
    .confirm-header,
    .confirm-actions {
        display: flex;
        justify-content: space-between;
        align-items: center;
    }
    .confirm-header {
        padding-bottom: 0.55rem;
        border-bottom: 1px solid var(--border);
    }
    .confirm-header h2 {
        margin: 0;
        font-size: 0.96rem;
        color: var(--danger);
    }
    .confirm-message {
        margin: 0;
        color: var(--fg);
        font-size: 0.9rem;
    }
    .confirm-subtext {
        margin: 0;
        color: var(--fg-muted);
        font-size: 0.82rem;
    }
    .confirm-actions {
        padding-top: 0.55rem;
        border-top: 1px solid var(--border);
    }
</style>
