<script lang="ts">
    import { onMount } from "svelte";
    import * as E from "fp-ts/Either";
    import * as O from "fp-ts/Option";
    import * as TE from "fp-ts/TaskEither";
    import { pipe } from "fp-ts/function";
    import { deleteBook, getLibraryStatus } from "../lib/api";
    import {
        books,
        config,
        error,
        filteredBooks,
        filters,
        isLoading,
        nixManagedConfig,
        route,
    } from "../lib/stores";
    import { formatBookType } from "../lib/utils";
    import AddBookModal from "../components/AddBookModal.svelte";
    import CitationModal from "../components/CitationModal.svelte";
    import FilterBar from "../components/FilterBar.svelte";
    import type { AppError, Book, LibraryStatus } from "../lib/types";

    let searchQuery = $state("");
    let searchInput = $state<HTMLInputElement | null>(null);
    let showAddModal = $state(false);
    let citingBook = $state<Book | null>(null);
    let focusedIndex = $state(0);

    const customGenres = $derived(
        O.isSome($config) ? $config.value.custom_genres : [],
    );
    const customTypes = $derived(
        O.isSome($config) ? $config.value.custom_types : [],
    );

    const loadLibrary = pipe(
        getLibraryStatus(),
        TE.match(
            (err: AppError): void => {
                $error = O.some(err);
                $isLoading = false;
            },
            (status: LibraryStatus): void => {
                $books = status.books;
                $config = O.some(status.config);
                $nixManagedConfig = status.nix_managed_config;
                $isLoading = false;
            },
        ),
    );

    const handleDelete = async (book: Book): Promise<void> => {
        const res = await deleteBook(book.id)();
        if (E.isRight(res)) {
            $books = $books.filter((b) => b.id !== book.id);
        } else {
            $error = O.some(res.left);
        }
    };

    const handleKeydown = (e: KeyboardEvent): void => {
        if (showAddModal || citingBook) return;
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
            const target = $filteredBooks[focusedIndex];
            if (target) $route = { page: "book", bookId: target.id };
        } else if (e.key === "c") {
            const target = $filteredBooks[focusedIndex];
            if (target) citingBook = target;
        }
    };

    $effect(() => {
        $filters = {
            ...$filters,
            query: searchQuery.trim() ? O.some(searchQuery) : O.none,
        };
    });

    $effect(() => {
        if (focusedIndex >= $filteredBooks.length) {
            focusedIndex = Math.max(0, $filteredBooks.length - 1);
        }
    });

    onMount((): void => {
        $isLoading = true;
        void loadLibrary();
    });
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="tui-container">
    <header class="tui-header">
        <h1>mwaune</h1>
        <div class="header-actions">
            <input
                bind:this={searchInput}
                class="tui-input search-input"
                type="search"
                placeholder="/ fuzzy search..."
                bind:value={searchQuery}
            />
            <button
                type="button"
                class="tui-btn accent"
                onclick={() => (showAddModal = true)}
            >
                [+ upload (u)]
            </button>
            <button
                type="button"
                class="tui-btn"
                onclick={() => ($route = { page: "settings" })}
            >
                [settings (s)]
            </button>
        </div>
    </header>

    <FilterBar
        library={$books}
        {customGenres}
        {customTypes}
        filters={$filters}
        onChange={(next) => ($filters = next)}
    />

    {#if O.isSome($error)}
        <div class="error-banner">
            <span>[ERROR]: {$error.value.message}</span>
            <button
                type="button"
                class="tui-btn"
                onclick={() => ($error = O.none)}
            >
                [x]
            </button>
        </div>
    {/if}

    <main class="tui-main">
        {#if $isLoading}
            <p class="status">Loading library...</p>
        {:else if $filteredBooks.length === 0}
            <p class="status">No matching books. Press [u] to upload one.</p>
        {:else}
            <ul class="book-list">
                {#each $filteredBooks as book, i (book.id)}
                    <li
                        class="book-item"
                        class:focused={i === focusedIndex}
                        onmouseenter={() => (focusedIndex = i)}
                    >
                        <button
                            type="button"
                            class="book-trigger"
                            onclick={() =>
                                ($route = { page: "book", bookId: book.id })}
                        >
                            <div class="book-info">
                                <span class="cursor">
                                    {i === focusedIndex ? ">" : " "}
                                </span>
                                <span class="title">{book.title}</span>
                                <span class="author">
                                    {book.authors.length > 0
                                        ? `// ${book.authors.join(", ")}`
                                        : "// Unknown"}
                                </span>
                            </div>
                            <div class="book-meta">
                                <span class="badge muted">
                                    [{formatBookType(book.book_type)}]
                                </span>
                                <span class="badge file-type">
                                    [{book.file_type}]
                                </span>
                                <span class="badge read-status">
                                    {book.read
                                        ? "[x]"
                                        : book.progress.page > 0
                                          ? `[p.${book.progress.page}]`
                                          : "[ ]"}
                                </span>
                            </div>
                        </button>

                        <div class="row-actions">
                            <button
                                type="button"
                                class="tui-btn"
                                title="Generate citation (c)"
                                onclick={() => (citingBook = book)}
                            >
                                [cite]
                            </button>
                            <button
                                type="button"
                                class="tui-btn danger"
                                title="Delete book"
                                onclick={() => handleDelete(book)}
                            >
                                [del]
                            </button>
                        </div>
                    </li>
                {/each}
            </ul>
        {/if}
    </main>
</div>

{#if showAddModal}
    <AddBookModal
        library={$books}
        config={$config}
        onAdded={(created) => {
            $books = [created, ...$books.filter((b) => b.id !== created.id)];
            showAddModal = false;
        }}
        onClose={() => (showAddModal = false)}
    />
{/if}

{#if citingBook}
    <CitationModal
        book={citingBook}
        onClose={() => (citingBook = null)}
    />
{/if}

<style>
    .tui-container {
        background-color: var(--bg);
        color: var(--fg);
        min-height: 100vh;
        padding: 1.5rem 2rem;
        box-sizing: border-box;
    }
    .tui-header {
        display: flex;
        justify-content: space-between;
        align-items: center;
        gap: 1rem;
        border-bottom: 1px solid var(--border);
        padding-bottom: 1rem;
    }
    .header-actions {
        display: flex;
        gap: 0.75rem;
        align-items: center;
    }
    .search-input {
        width: 18rem;
    }
    h1 {
        margin: 0;
        font-size: 1.35rem;
        color: var(--accent);
    }
    .error-banner {
        background-color: var(--danger);
        color: var(--bg);
        padding: 0.5rem 1rem;
        display: flex;
        justify-content: space-between;
        align-items: center;
        margin-bottom: 1rem;
        font-weight: bold;
    }
    .status {
        color: var(--fg-muted);
        font-style: italic;
    }
    .book-list {
        list-style: none;
        padding: 0;
        margin: 0;
    }
    .book-item {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 0.75rem;
        border-bottom: 1px dashed var(--border);
    }
    .book-item.focused {
        background-color: var(--bg-alt);
    }
    .book-trigger {
        flex: 1;
        display: flex;
        justify-content: space-between;
        align-items: center;
        padding: 0.55rem 0.4rem;
        background: none;
        border: none;
        color: inherit;
        font-family: inherit;
        cursor: pointer;
        text-align: left;
    }
    .book-info,
    .book-meta,
    .row-actions {
        display: flex;
        align-items: center;
        gap: 0.65rem;
    }
    .cursor {
        color: var(--accent);
        white-space: pre;
    }
    .title {
        font-weight: bold;
        color: var(--info);
    }
    .author,
    .muted {
        color: var(--fg-muted);
    }
    .file-type {
        color: var(--accent);
    }
    .read-status {
        color: var(--accent-2);
    }
</style>
