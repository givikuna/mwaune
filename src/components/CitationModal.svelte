<script lang="ts">
    import * as E from "fp-ts/Either";
    import { generateCitation } from "../lib/api";
    import type { Book, CitationFormat } from "../lib/types";

    interface Props {
        book:    Book;
        onClose: () => void;
    }

    let { book, onClose }: Props = $props();

    const formats: readonly CitationFormat[] = [
        "bibtex",
        "apa",
        "mla",
        "chicago",
    ];

    let selectedFormat = $state<CitationFormat>("bibtex");
    let output = $state("");
    let copied = $state(false);
    let citeError = $state<string | null>(null);

    const fetchCitation = async (fmt: CitationFormat): Promise<void> => {
        selectedFormat = fmt;
        copied = false;
        citeError = null;
        const res = await generateCitation(book.id, fmt)();
        if (E.isRight(res)) {
            output = res.right;
        } else {
            citeError = res.left.message;
        }
    };

    const copyToClipboard = async (): Promise<void> => {
        if (!output) return;
        await navigator.clipboard.writeText(output);
        copied = true;
    };

    $effect(() => {
        void fetchCitation(selectedFormat);
    });
</script>

<svelte:window
    onkeydown={(e) => {
        if (e.key === "Escape") onClose();
    }}
/>

<div
    class="modal-backdrop"
    role="dialog"
    aria-modal="true"
    aria-label="Generate citation"
>
    <div class="modal-box">
        <header class="modal-header">
            <h2>Cite: {book.title}</h2>
            <button
                type="button"
                class="tui-btn"
                onclick={onClose}
            >
                [Esc]
            </button>
        </header>

        <div
            class="format-tabs"
            role="tablist"
        >
            {#each formats as fmt (fmt)}
                <button
                    type="button"
                    role="tab"
                    aria-selected={selectedFormat === fmt}
                    class="tui-btn"
                    class:active={selectedFormat === fmt}
                    onclick={() => fetchCitation(fmt)}
                >
                    [{fmt}]
                </button>
            {/each}
        </div>

        {#if citeError}
            <p class="error">[ERROR]: {citeError}</p>
        {:else}
            <pre class="cite-output">{output}</pre>
        {/if}

        <footer class="modal-actions">
            <button
                type="button"
                class="tui-btn accent"
                onclick={copyToClipboard}
            >
                {copied ? "[copied!]" : "[copy to clipboard]"}
            </button>
        </footer>
    </div>
</div>

<style>
    .modal-backdrop {
        position: fixed;
        inset: 0;
        background: rgba(0, 0, 0, 0.72);
        display: flex;
        align-items: center;
        justify-content: center;
        z-index: 50;
        padding: 1rem;
    }
    .modal-box {
        width: min(600px, 100%);
        background: var(--bg);
        border: 1px solid var(--accent);
        padding: 1.25rem;
        display: flex;
        flex-direction: column;
        gap: 0.85rem;
    }
    .modal-header,
    .modal-actions {
        display: flex;
        justify-content: space-between;
        align-items: center;
    }
    h2 {
        margin: 0;
        font-size: 1rem;
        color: var(--accent);
    }
    .format-tabs {
        display: flex;
        gap: 0.75rem;
    }
    .active {
        color: var(--accent);
        font-weight: bold;
    }
    .cite-output {
        margin: 0;
        padding: 0.75rem;
        background: var(--bg-alt);
        border: 1px solid var(--border);
        white-space: pre-wrap;
        word-break: break-word;
        font-family: inherit;
        font-size: 0.9rem;
    }
    .error {
        color: var(--danger);
    }
</style>
