<script lang="ts">
    import * as O from "fp-ts/Option";
    import { HIGHLIGHT_STYLES } from "../lib/highlights";
    import {
        ALL_HIGHLIGHT_COLORS,
        type HighlightColor,
        type HighlightRect,
        type Note,
    } from "../lib/types";

    export type PopoverMode =
        | {
              readonly kind:  "create";
              readonly page:  number;
              readonly quote: O.Option<string>;
              readonly rects: readonly HighlightRect[];
          }
        | {
              readonly kind: "view";
              readonly note: Note;
          };

    interface Props {
        mode:         PopoverMode;
        defaultColor: HighlightColor;
        onSave:       (params: {
            readonly page:  number;
            readonly quote: O.Option<string>;
            readonly text:  string;
            readonly color: HighlightColor;
            readonly rects: readonly HighlightRect[];
        }) => void;
        onDelete: (noteId: string) => void;
        onClose:  () => void;
    }

    let { mode, defaultColor, onSave, onDelete, onClose }: Props = $props();

    let draft: string = $state("");
    let color: HighlightColor = $derived(defaultColor);

    $effect(() => {
        if (mode.kind === "create") {
            draft = "";
            color = defaultColor;
        }
    });

    const submit = (): void => {
        if (mode.kind !== "create") return;
        const clean = draft.trim();
        if (!clean && O.isNone(mode.quote)) return;
        onSave({
            page:  mode.page,
            quote: mode.quote,
            text:  clean,
            color,
            rects: mode.rects,
        });
    };
</script>

<div
    class="note-popover"
    role="dialog"
    aria-label={mode.kind === "create" ? "Add highlight or note" : "View note"}
>
    {#if mode.kind === "create"}
        <div class="popover-head">
            <span class="heading">
                {O.isSome(mode.quote) ? "Highlight" : "Note"} — p.{mode.page}
            </span>
            <div
                class="swatches"
                role="radiogroup"
                aria-label="Highlight color"
            >
                {#each ALL_HIGHLIGHT_COLORS as c (c)}
                    <button
                        type="button"
                        class="swatch"
                        class:selected={color === c}
                        style="background: {HIGHLIGHT_STYLES[c].border};"
                        title={c}
                        aria-label={c}
                        aria-checked={color === c}
                        role="radio"
                        onclick={() => (color = c)}
                    ></button>
                {/each}
            </div>
        </div>

        {#if O.isSome(mode.quote)}
            <blockquote
                class="quote"
                style="border-left-color: {HIGHLIGHT_STYLES[color].border};"
            >
                "{mode.quote.value}"
            </blockquote>
        {/if}

        <textarea
            class="tui-input note-textarea"
            rows="3"
            placeholder={O.isSome(mode.quote)
                ? "Optional note on this highlight... (Ctrl+Enter to save)"
                : "Write note... (Ctrl+Enter to save)"}
            bind:value={draft}
            onkeydown={(e) => {
                if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
                    e.preventDefault();
                    submit();
                } else if (e.key === "Escape") {
                    e.preventDefault();
                    onClose();
                }
            }}></textarea>

        <div class="popover-actions">
            <button
                type="button"
                class="tui-btn accent"
                onclick={submit}
            >
                [save]
            </button>
            <button
                type="button"
                class="tui-btn"
                onclick={onClose}
            >
                [cancel (Esc)]
            </button>
        </div>
    {:else}
        {@const style = HIGHLIGHT_STYLES[mode.note.color]}
        <div class="popover-head">
            <span class="heading">
                <span
                    class="dot"
                    style="background: {style.border};"
                ></span>
                p.{mode.note.page} · {mode.note.color}
            </span>
            <button
                type="button"
                class="tui-btn"
                onclick={onClose}
            >
                [x]
            </button>
        </div>

        {#if O.isSome(mode.note.quote)}
            <blockquote
                class="quote"
                style="border-left-color: {style.border};"
            >
                "{mode.note.quote.value}"
            </blockquote>
        {/if}

        {#if mode.note.text}
            <p class="note-body">{mode.note.text}</p>
        {/if}

        <div class="popover-actions">
            <button
                type="button"
                class="tui-btn danger"
                onclick={() => onDelete(mode.note.id)}
            >
                [delete note]
            </button>
            <button
                type="button"
                class="tui-btn"
                onclick={onClose}
            >
                [close (Esc)]
            </button>
        </div>
    {/if}
</div>

<style>
    .note-popover {
        position: sticky;
        top: 0.5rem;
        margin: 0 auto 1rem auto;
        z-index: 30;
        width: min(540px, 92%);
        background: var(--bg-elev);
        border: 1px solid var(--accent);
        padding: 0.75rem 0.9rem;
        display: flex;
        flex-direction: column;
        gap: 0.55rem;
        box-shadow: 0 6px 20px rgba(0, 0, 0, 0.45);
    }
    .popover-head,
    .popover-actions {
        display: flex;
        justify-content: space-between;
        align-items: center;
        gap: 0.5rem;
    }
    .heading {
        display: flex;
        align-items: center;
        gap: 0.45rem;
        font-size: 0.9rem;
        color: var(--accent);
    }
    .swatches {
        display: flex;
        gap: 0.4rem;
        align-items: center;
    }
    .swatch {
        width: 1rem;
        height: 1rem;
        border: 2px solid transparent;
        cursor: pointer;
        padding: 0;
    }
    .swatch.selected {
        border-color: var(--fg);
        transform: scale(1.15);
    }
    .dot {
        display: inline-block;
        width: 0.65rem;
        height: 0.65rem;
    }
    .quote {
        margin: 0;
        padding: 0.35rem 0.6rem;
        border-left: 3px solid var(--accent);
        background: var(--bg-alt);
        color: var(--fg-muted);
        font-size: 0.85rem;
        max-height: 5.5rem;
        overflow-y: auto;
    }
    .note-textarea {
        width: 100%;
        resize: vertical;
    }
    .note-body {
        margin: 0;
        white-space: pre-wrap;
        font-size: 0.92rem;
    }
</style>
