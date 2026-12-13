<script lang="ts">
    import * as E from "fp-ts/Either";
    import { generateCitation } from "../lib/api";
    import {
        ALL_CITATION_FORMATS,
        type AppError,
        type Book,
        type CitationFormat,
        type GeneratedCitation,
    } from "../lib/types";

    interface Props {
        readonly book:    Book;
        readonly onClose: () => void;
    }

    let { book, onClose }: Props = $props();

    let selectedFormat: CitationFormat = $state<CitationFormat>("apa");
    let citation: GeneratedCitation | null = $state<GeneratedCitation | null>(
        null,
    );
    let copiedTarget: "ref" | "intext" | null = $state<"ref" | "intext" | null>(
        null,
    );
    let citeError: string | null = $state<string | null>(null);

    const fetchCitation: (fmt: CitationFormat) => Promise<void> = async (
        fmt: CitationFormat,
    ): Promise<void> => {
        selectedFormat = fmt;
        copiedTarget = null;
        citeError = null;
        const res: E.Either<AppError, GeneratedCitation> =
            await generateCitation(book.library_id, book.id, fmt)();
        if (E.isRight(res)) {
            citation = res.right;
        } else {
            citation = null;
            citeError = res.left.message;
        }
    };

    const copyText: (
        text: string,
        which: "ref" | "intext",
    ) => Promise<void> = async (
        text: string,
        which: "ref" | "intext",
    ): Promise<void> => {
        if (!text) {
            return;
        }
        await navigator.clipboard.writeText(text);
        copiedTarget = which;
    };

    $effect(() => {
        void fetchCitation(selectedFormat);
    });
</script>

<svelte:window
    onkeydown={(e: KeyboardEvent): void => {
        if (e.key === "Escape") {
            onClose();
        }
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
            {#each ALL_CITATION_FORMATS as fmt (fmt)}
                <button
                    type="button"
                    role="tab"
                    aria-selected={selectedFormat === fmt}
                    class="tui-btn"
                    class:active={selectedFormat === fmt}
                    onclick={(): void => {
                        void fetchCitation(fmt);
                    }}
                >
                    [{fmt}]
                </button>
            {/each}
        </div>

        {#if citeError}
            <p class="error">[ERROR]: {citeError}</p>
        {:else if citation}
            <div class="meta-line">
                <span>mode: {citation.resolved_kind}</span>
            </div>

            <pre class="cite-output">{citation.reference}</pre>

            <div class="intext-row">
                <span class="intext-label">in-text:</span>
                <code class="intext-code">{citation.in_text}</code>
                <button
                    type="button"
                    class="tui-btn"
                    onclick={(): void => {
                        if (citation) {
                            void copyText(citation.in_text, "intext");
                        }
                    }}
                >
                    {copiedTarget === "intext" ? "[copied!]" : "[copy]"}
                </button>
            </div>

            {#if citation.warnings.length > 0}
                <ul class="warn-list">
                    {#each citation.warnings as w, idx (idx)}
                        <li>! {w}</li>
                    {/each}
                </ul>
            {/if}
        {/if}

        <footer class="modal-actions">
            <button
                type="button"
                class="tui-btn accent"
                disabled={!citation}
                onclick={(): void => {
                    if (citation) {
                        void copyText(citation.reference, "ref");
                    }
                }}
            >
                {copiedTarget === "ref" ? "[copied!]" : "[copy reference]"}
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
        width: min(640px, 100%);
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
        flex-wrap: wrap;
        gap: 0.5rem;
    }
    .active {
        color: var(--accent);
        font-weight: bold;
    }
    .meta-line {
        font-size: 0.78rem;
        color: var(--fg-muted);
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
    .intext-row {
        display: flex;
        align-items: center;
        gap: 0.55rem;
        font-size: 0.85rem;
    }
    .intext-label {
        color: var(--fg-muted);
    }
    .intext-code {
        flex: 1;
        padding: 0.3rem 0.55rem;
        background: var(--bg-alt);
        border: 1px solid var(--border);
        color: var(--info);
        font-family: inherit;
    }
    .warn-list {
        margin: 0;
        padding: 0.45rem 0.65rem;
        list-style: none;
        background: var(--bg-alt);
        border: 1px dashed var(--border);
        color: var(--fg-muted);
        font-size: 0.8rem;
        display: flex;
        flex-direction: column;
        gap: 0.2rem;
    }
    .error {
        color: var(--danger);
    }
</style>
