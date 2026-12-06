<script lang="ts">
    import { suggestAuthors } from "../lib/utils";
    import type { Book } from "../lib/types";

    interface Props {
        authors:        readonly string[];
        selectedGenres: readonly string[];
        library:        readonly Book[];
        onChange:       (next: readonly string[]) => void;
    }

    let { authors, selectedGenres, library, onChange }: Props = $props();

    let draft = $state("");
    let editingIndex = $state<number | null>(null);
    let editDraft = $state("");

    const suggestions = $derived(
        suggestAuthors(draft, selectedGenres, library, authors),
    );

    const commitAuthor = (name: string): void => {
        const clean = name.trim();
        if (!clean) return;
        const exists = authors.some(
            (a) => a.toLowerCase() === clean.toLowerCase(),
        );
        if (!exists) {
            onChange([...authors, clean]);
        }
        draft = "";
    };

    const startEdit = (idx: number): void => {
        editingIndex = idx;
        editDraft = authors[idx] ?? "";
    };

    const commitEdit = (): void => {
        if (editingIndex === null) return;
        const clean = editDraft.trim();
        const target = editingIndex;
        const next = clean
            ? authors.map((a, i) => (i === target ? clean : a))
            : authors.filter((_, i) => i !== target);
        onChange(next);
        editingIndex = null;
    };

    const removeAuthor = (idx: number): void => {
        onChange(authors.filter((_, i) => i !== idx));
    };
</script>

<div class="author-list">
    {#each authors as author, idx (idx)}
        <div class="author-row">
            {#if editingIndex === idx}
                <input
                    class="tui-input"
                    bind:value={editDraft}
                    onkeydown={(e) => {
                        if (e.key === "Enter") {
                            e.preventDefault();
                            commitEdit();
                        }
                    }}
                    onblur={commitEdit}
                />
            {:else}
                <span class="author-name">{idx + 1}. {author}</span>
                <button
                    type="button"
                    class="tui-btn"
                    title="Edit author"
                    onclick={() => startEdit(idx)}
                >
                    [✎]
                </button>
                <button
                    type="button"
                    class="tui-btn danger"
                    title="Remove"
                    onclick={() => removeAuthor(idx)}
                >
                    [x]
                </button>
            {/if}
        </div>
    {/each}

    <div class="author-entry">
        <input
            class="tui-input"
            placeholder="Add author name..."
            bind:value={draft}
            onkeydown={(e) => {
                if (e.key === "Enter") {
                    e.preventDefault();
                    commitAuthor(draft);
                }
            }}
        />
        <button
            type="button"
            class="tui-btn accent"
            onclick={() => commitAuthor(draft)}
        >
            [+ add]
        </button>
    </div>

    {#if suggestions.length > 0}
        <div class="suggestions">
            <span class="hint">matches:</span>
            {#each suggestions as suggestion (suggestion)}
                <button
                    type="button"
                    class="chip"
                    onclick={() => commitAuthor(suggestion)}
                >
                    {suggestion}
                </button>
            {/each}
        </div>
    {/if}
</div>

<style>
    .author-list {
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
    }
    .author-row,
    .author-entry {
        display: flex;
        align-items: center;
        gap: 0.5rem;
    }
    .author-name {
        color: var(--fg);
    }
    .suggestions {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.4rem;
        font-size: 0.85rem;
    }
    .hint {
        color: var(--fg-muted);
    }
    .chip {
        background: var(--bg-elev);
        color: var(--accent);
        border: 1px solid var(--border);
        padding: 0.15rem 0.5rem;
        cursor: pointer;
        font-family: inherit;
    }
    .chip:hover {
        border-color: var(--accent);
    }
</style>
