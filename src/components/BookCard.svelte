<script lang="ts">
    import * as E from "fp-ts/Either";
    import * as O from "fp-ts/Option";
    import { readBookCover } from "../lib/api";
    import { formatBookType } from "../lib/utils";
    import type { Book } from "../lib/types";

    interface Props {
        readonly book:         Book;
        readonly libraryBadge: string | null;
        readonly focused:      boolean;
        readonly onFocus:      () => void;
        readonly onOpen:       () => void;
        readonly onEdit:       () => void;
        readonly onCite:       () => void;
        readonly onToggleRead: () => void;
        readonly onDelete:     () => void;
    }

    let {
        book,
        libraryBadge,
        focused,
        onFocus,
        onOpen,
        onEdit,
        onCite,
        onToggleRead,
        onDelete,
    }: Props = $props();

    let coverUrl: string | null = $state<string | null>(null);

    $effect(() => {
        const hasCover: boolean = O.isSome(book.cover_file);
        const libraryId: string = book.library_id;
        const bookId: string = book.id;
        const coverKey: string = O.isSome(book.cover_file)
            ? book.cover_file.value
            : "";

        if (!hasCover || !coverKey) {
            coverUrl = null;
            return;
        }

        let cancelled: boolean = false;
        let createdUrl: string | null = null;

        void readBookCover(libraryId, bookId)().then(
            (res: E.Either<unknown, ArrayBuffer>): void => {
                if (cancelled || E.isLeft(res)) {
                    return;
                }
                const blob: Blob = new Blob([res.right]);
                createdUrl = URL.createObjectURL(blob);
                coverUrl = createdUrl;
            },
        );

        return (): void => {
            cancelled = true;
            if (createdUrl) {
                URL.revokeObjectURL(createdUrl);
            }
        };
    });
</script>

<li
    class="book-item"
    class:focused
    onmouseenter={onFocus}
>
    <button
        type="button"
        class="book-trigger"
        onclick={onOpen}
    >
        <div class="book-info">
            <span class="cursor">{focused ? ">" : " "}</span>

            {#if coverUrl}
                <img
                    class="cover-thumb"
                    src={coverUrl}
                    alt={`Cover of ${book.title}`}
                />
            {:else}
                <span
                    class="cover-placeholder"
                    aria-hidden="true"
                >
                    [{book.file_type}]
                </span>
            {/if}

            <div class="title-block">
                <div class="primary-line">
                    <span class="title">{book.title}</span>
                    <span class="author">
                        {book.authors.length > 0
                            ? `// ${book.authors.join(", ")}`
                            : "// Unknown"}
                    </span>
                </div>
                <div class="secondary-line">
                    {#if O.isSome(book.year)}
                        <span>{book.year.value}</span>
                    {/if}
                    {#if O.isSome(book.pages)}
                        <span>· {book.pages.value}p</span>
                    {/if}
                    {#if book.genres.length > 0}
                        <span>· {book.genres.join(", ")}</span>
                    {/if}
                </div>
            </div>
        </div>

        <div class="book-meta">
            {#if libraryBadge}
                <span class="badge lib-badge">
                    [{libraryBadge}]
                </span>
            {/if}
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
            title="Toggle read status (r)"
            onclick={onToggleRead}
        >
            {book.read ? "[unread]" : "[read]"}
        </button>
        <button
            type="button"
            class="tui-btn"
            title="Edit metadata (e)"
            onclick={onEdit}
        >
            [edit]
        </button>
        <button
            type="button"
            class="tui-btn"
            title="Generate citation (c)"
            onclick={onCite}
        >
            [cite]
        </button>
        <button
            type="button"
            class="tui-btn danger"
            title="Delete book"
            onclick={onDelete}
        >
            [del]
        </button>
    </div>
</li>

<style>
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
        min-width: 0;
    }
    .book-info,
    .book-meta,
    .row-actions {
        display: flex;
        align-items: center;
        gap: 0.65rem;
    }
    .book-info {
        min-width: 0;
    }
    .cover-thumb {
        width: 28px;
        height: 40px;
        object-fit: cover;
        border: 1px solid var(--border);
        flex-shrink: 0;
    }
    .cover-placeholder {
        width: 28px;
        height: 40px;
        border: 1px dashed var(--border);
        display: inline-flex;
        align-items: center;
        justify-content: center;
        font-size: 0.55rem;
        color: var(--fg-muted);
        flex-shrink: 0;
    }
    .title-block {
        display: flex;
        flex-direction: column;
        gap: 0.15rem;
        min-width: 0;
    }
    .primary-line {
        display: flex;
        flex-wrap: wrap;
        gap: 0.45rem;
        align-items: baseline;
    }
    .secondary-line {
        display: flex;
        gap: 0.35rem;
        font-size: 0.78rem;
        color: var(--fg-muted);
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
    .lib-badge {
        color: var(--info);
        font-size: 0.82rem;
    }
</style>
