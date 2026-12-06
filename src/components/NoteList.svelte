<script lang="ts">
    import * as O from "fp-ts/Option";
    import { HIGHLIGHT_STYLES, sortNotesByPage } from "../lib/highlights";
    import type { Note } from "../lib/types";

    interface Props {
        notes:        readonly Note[];
        activeNoteId: string | null;
        onSelect:     (note: Note) => void;
        onDelete:     (noteId: string) => void;
        onClose:      () => void;
    }

    let { notes, activeNoteId, onSelect, onDelete, onClose }: Props = $props();

    const ordered = $derived(sortNotesByPage(notes));
</script>

<aside
    class="notes-sidebar"
    aria-label="Notes and highlights"
>
    <header class="sidebar-head">
        <span>Notes ({ordered.length})</span>
        <button
            type="button"
            class="tui-btn"
            onclick={onClose}
        >
            [x]
        </button>
    </header>

    {#if ordered.length === 0}
        <p class="empty">No notes yet. Select text or press [n] to add one.</p>
    {:else}
        <ul class="note-items">
            {#each ordered as note (note.id)}
                {@const style = HIGHLIGHT_STYLES[note.color]}
                <li
                    class="note-item"
                    class:active={activeNoteId === note.id}
                >
                    <button
                        type="button"
                        class="note-open"
                        onclick={() => onSelect(note)}
                    >
                        <div class="note-meta">
                            <span
                                class="dot"
                                style="background: {style.border};"
                            ></span>
                            <span>p.{note.page}</span>
                        </div>
                        {#if O.isSome(note.quote)}
                            <p class="quote-snippet">"{note.quote.value}"</p>
                        {/if}
                        {#if note.text}
                            <p class="text-snippet">{note.text}</p>
                        {/if}
                    </button>
                    <button
                        type="button"
                        class="tui-btn danger del-btn"
                        title="Delete note"
                        onclick={() => onDelete(note.id)}
                    >
                        [del]
                    </button>
                </li>
            {/each}
        </ul>
    {/if}
</aside>

<style>
    .notes-sidebar {
        width: 300px;
        flex-shrink: 0;
        border-left: 1px solid var(--border);
        background: var(--bg-alt);
        display: flex;
        flex-direction: column;
        overflow: hidden;
    }
    .sidebar-head {
        display: flex;
        justify-content: space-between;
        align-items: center;
        padding: 0.65rem 0.85rem;
        border-bottom: 1px solid var(--border);
        color: var(--accent);
        font-size: 0.9rem;
    }
    .empty {
        padding: 1rem;
        color: var(--fg-muted);
        font-size: 0.85rem;
        font-style: italic;
    }
    .note-items {
        list-style: none;
        margin: 0;
        padding: 0;
        overflow-y: auto;
        flex: 1;
    }
    .note-item {
        display: flex;
        align-items: flex-start;
        justify-content: space-between;
        gap: 0.4rem;
        padding: 0.6rem 0.75rem;
        border-bottom: 1px dashed var(--border);
    }
    .note-item.active {
        background: var(--bg-elev);
    }
    .note-open {
        flex: 1;
        background: none;
        border: none;
        color: inherit;
        font-family: inherit;
        text-align: left;
        cursor: pointer;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
        min-width: 0;
    }
    .note-meta {
        display: flex;
        align-items: center;
        gap: 0.4rem;
        font-size: 0.8rem;
        color: var(--fg-muted);
    }
    .dot {
        width: 0.6rem;
        height: 0.6rem;
        display: inline-block;
    }
    .quote-snippet,
    .text-snippet {
        margin: 0;
        font-size: 0.84rem;
        overflow: hidden;
        display: -webkit-box;
        -webkit-line-clamp: 2;
        -webkit-box-orient: vertical;
        word-break: break-word;
    }
    .quote-snippet {
        color: var(--fg-muted);
        font-style: italic;
    }
    .del-btn {
        font-size: 0.8rem;
        flex-shrink: 0;
    }
</style>
