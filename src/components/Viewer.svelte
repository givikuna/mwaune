<script lang="ts">
    import { onDestroy, onMount, tick } from "svelte";
    import * as pdfjsLib from "pdfjs-dist";
    import type { PDFDocumentLoadingTask, PDFDocumentProxy } from "pdfjs-dist";
    import * as E from "fp-ts/Either";
    import * as O from "fp-ts/Option";
    import {
        addNote,
        deleteNote,
        getNotes,
        readBookBytes,
        setPdfDarkMode,
        updateProgress,
    } from "../lib/api";
    import {
        HIGHLIGHT_STYLES,
        findNoteAtPoint,
        mergeLineRects,
        normalizeClientRects,
        notesForPage,
    } from "../lib/highlights";
    import NoteList from "./NoteList.svelte";
    import NotePopover, { type PopoverMode } from "./NotePopover.svelte";
    import type {
        Book,
        HighlightColor,
        HighlightRect,
        Note,
        PdfDarkMode,
    } from "../lib/types";

    pdfjsLib.GlobalWorkerOptions.workerSrc = new URL(
        "pdfjs-dist/build/pdf.worker.min.mjs",
        import.meta.url,
    ).toString();

    const SCALE = 1.4;

    interface PendingSelection {
        readonly page:  number;
        readonly quote: string;
        readonly rects: readonly HighlightRect[];
    }

    interface Props {
        book:            Book;
        calmModeDefault: boolean;
        onBack:          () => void;
    }

    let { book, calmModeDefault, onBack }: Props = $props();

    let loadingTask: PDFDocumentLoadingTask | null = null;
    let pdfDoc = $state<PDFDocumentProxy | null>(null);
    let totalPages = $state(0);
    let currentPage = $state(Math.max(1, book.progress.page));
    let lastSavedPage = $state(book.progress.page);
    let darkMode = $state<PdfDarkMode>(book.pdf_dark_mode);
    let calmMode = $state(calmModeDefault);
    let calmPages = $state<readonly string[]>([]);
    let notes = $state<readonly Note[]>([]);
    let viewerError = $state<string | null>(null);

    let highlightMode = $state(false);
    let showNotesSidebar = $state(false);
    let defaultColor = $state<HighlightColor>("yellow");
    let popover = $state<PopoverMode | null>(null);
    let pendingSelection = $state<PendingSelection | null>(null);

    let canvasRefs: (HTMLCanvasElement | null)[] = [];
    let textLayerRefs: (HTMLDivElement | null)[] = [];
    let pageWrapRefs: (HTMLElement | null)[] = [];
    let progressTimer: ReturnType<typeof setInterval> | null = null;
    let renderGeneration = 0;

    const activeNoteId = $derived(
        popover?.kind === "view" ? popover.note.id : null,
    );

    const persistProgressIfDirty = async (): Promise<void> => {
        if (currentPage === lastSavedPage) return;
        const res = await updateProgress(book.id, currentPage)();
        if (E.isRight(res)) {
            lastSavedPage = currentPage;
        }
    };

    const changeDarkMode = async (next: PdfDarkMode): Promise<void> => {
        darkMode = next;
        await setPdfDarkMode(book.id, next)();
    };

    const renderPdfPages = async (doc: PDFDocumentProxy): Promise<void> => {
        const gen = ++renderGeneration;
        await tick();

        for (let p = 1; p <= doc.numPages; p++) {
            if (gen !== renderGeneration) return;

            const canvas = canvasRefs[p - 1];
            const textLayerEl = textLayerRefs[p - 1];
            if (!canvas) continue;

            const page = await doc.getPage(p);
            if (gen !== renderGeneration) return;

            const viewport = page.getViewport({ scale: SCALE });
            canvas.width = viewport.width;
            canvas.height = viewport.height;

            const ctx = canvas.getContext("2d");
            if (ctx) {
                await page.render({ canvasContext: ctx, viewport, canvas })
                    .promise;
            }

            if (textLayerEl && gen === renderGeneration) {
                textLayerEl.replaceChildren();
                const textContent = await page.getTextContent();
                if (gen !== renderGeneration) return;

                const textLayer = new pdfjsLib.TextLayer({
                    textContentSource: textContent,
                    container:         textLayerEl,
                    viewport,
                });
                await textLayer.render();
            }
        }
    };

    const extractCalmText = async (
        doc: PDFDocumentProxy,
    ): Promise<readonly string[]> =>
        Promise.all(
            Array.from({ length: doc.numPages }, async (_, idx) => {
                const page = await doc.getPage(idx + 1);
                const textContent = await page.getTextContent();
                return textContent.items
                    .map((item) => ("str" in item ? item.str : ""))
                    .join(" ");
            }),
        );

    const capturePageSelection = (pageNum: number): void => {
        const selection = window.getSelection();
        if (!selection || selection.isCollapsed || selection.rangeCount === 0) {
            pendingSelection = null;
            return;
        }

        const quote = selection.toString().replace(/\s+/g, " ").trim();
        if (!quote) {
            pendingSelection = null;
            return;
        }

        const pageEl = pageWrapRefs[pageNum - 1];
        const rects: readonly HighlightRect[] =
            !calmMode && pageEl
                ? mergeLineRects(
                      normalizeClientRects(
                          Array.from(selection.getRangeAt(0).getClientRects()),
                          pageEl.getBoundingClientRect(),
                      ),
                  )
                : [];

        const captured: PendingSelection = { page: pageNum, quote, rects };
        currentPage = pageNum;

        if (highlightMode) {
            popover = {
                kind:  "create",
                page:  captured.page,
                quote: O.some(captured.quote),
                rects: captured.rects,
            };
            pendingSelection = null;
            selection.removeAllRanges();
        } else {
            pendingSelection = captured;
        }
    };

    const openSelectionPopover = (): void => {
        if (!pendingSelection) return;
        popover = {
            kind:  "create",
            page:  pendingSelection.page,
            quote: O.some(pendingSelection.quote),
            rects: pendingSelection.rects,
        };
        pendingSelection = null;
        window.getSelection()?.removeAllRanges();
    };

    const handlePageClick = (pageNum: number, e: MouseEvent): void => {
        const selection = window.getSelection();
        if (selection && !selection.isCollapsed) return;

        const pageEl = pageWrapRefs[pageNum - 1];
        if (!pageEl) return;

        const rect = pageEl.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) return;

        const nx = (e.clientX - rect.left) / rect.width;
        const ny = (e.clientY - rect.top) / rect.height;
        const hit = findNoteAtPoint(notes, pageNum, nx, ny);

        if (O.isSome(hit)) {
            popover = { kind: "view", note: hit.value };
        }
    };

    const handleSaveNote = async (params: {
        readonly page:  number;
        readonly quote: O.Option<string>;
        readonly text:  string;
        readonly color: HighlightColor;
        readonly rects: readonly HighlightRect[];
    }): Promise<void> => {
        defaultColor = params.color;
        const res = await addNote({
            bookId: book.id,
            page:   params.page,
            quote:  params.quote,
            text:   params.text,
            color:  params.color,
            rects:  params.rects,
        })();

        if (E.isRight(res)) {
            notes = [...notes, res.right];
            popover = null;
            pendingSelection = null;
        } else {
            viewerError = res.left.message;
        }
    };

    const handleDeleteNote = async (noteId: string): Promise<void> => {
        const res = await deleteNote(book.id, noteId)();
        if (E.isRight(res)) {
            notes = notes.filter((n) => n.id !== noteId);
            if (popover?.kind === "view" && popover.note.id === noteId) {
                popover = null;
            }
        } else {
            viewerError = res.left.message;
        }
    };

    const jumpToNote = (note: Note): void => {
        currentPage = note.page;
        popover = { kind: "view", note };
        const el = pageWrapRefs[note.page - 1];
        el?.scrollIntoView({ behavior: "smooth", block: "start" });
    };

    const handleKeydown = (e: KeyboardEvent): void => {
        if (
            e.target instanceof HTMLInputElement
            || e.target instanceof HTMLTextAreaElement
        ) {
            return;
        }

        if (e.key === "Escape") {
            if (popover) {
                popover = null;
            } else {
                onBack();
            }
        } else if (e.key === "c") {
            calmMode = !calmMode;
        } else if (e.key === "m") {
            showNotesSidebar = !showNotesSidebar;
        } else if (e.key === "h") {
            if (pendingSelection) {
                openSelectionPopover();
            } else {
                highlightMode = !highlightMode;
            }
        } else if (e.key === "n") {
            if (pendingSelection) {
                openSelectionPopover();
            } else {
                popover =
                    popover?.kind === "create"
                        ? null
                        : {
                              kind:  "create",
                              page:  currentPage,
                              quote: O.none,
                              rects: [],
                          };
            }
        } else if (e.key === "d") {
            const order: readonly PdfDarkMode[] = [
                "default",
                "standard-dark",
                "themed-dark",
            ];
            const next = order[(order.indexOf(darkMode) + 1) % order.length];
            if (next) void changeDarkMode(next);
        }
    };

    $effect(() => {
        if (!calmMode && pdfDoc) {
            void renderPdfPages(pdfDoc);
        }
    });

    onMount(async () => {
        const bytesResult = await readBookBytes(book.id)();
        if (E.isLeft(bytesResult)) {
            viewerError = bytesResult.left.message;
            return;
        }

        loadingTask = pdfjsLib.getDocument({
            data: new Uint8Array(bytesResult.right),
        });
        const doc = await loadingTask.promise;
        pdfDoc = doc;
        totalPages = doc.numPages;

        const notesResult = await getNotes(book.id)();
        if (E.isRight(notesResult)) {
            notes = notesResult.right;
        }

        calmPages = await extractCalmText(doc);
        if (!calmMode) {
            await renderPdfPages(doc);
        }

        progressTimer = setInterval(
            () => void persistProgressIfDirty(),
            20_000,
        );
    });

    onDestroy(() => {
        renderGeneration++;
        if (progressTimer) clearInterval(progressTimer);
        void persistProgressIfDirty();
        void loadingTask?.destroy();
    });
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="viewer-shell">
    <header class="viewer-bar">
        <button
            type="button"
            class="tui-btn"
            onclick={onBack}
        >
            [← back (Esc)]
        </button>
        <span class="title">{book.title} — p.{currentPage}/{totalPages}</span>

        <div class="controls">
            {#if pendingSelection}
                <button
                    type="button"
                    class="tui-btn accent"
                    onclick={openSelectionPopover}
                >
                    [+ highlight selection (h)]
                </button>
            {/if}

            <button
                type="button"
                class="tui-btn"
                class:active={highlightMode}
                onclick={() => (highlightMode = !highlightMode)}
            >
                [highlight: {highlightMode ? "ON" : "OFF"}]
            </button>

            <button
                type="button"
                class="tui-btn"
                class:active={calmMode}
                onclick={() => (calmMode = !calmMode)}
            >
                [calm: {calmMode ? "ON" : "OFF"}]
            </button>

            <span
                class="dark-group"
                role="group"
                aria-label="PDF dark mode"
            >
                <button
                    type="button"
                    class="tui-btn"
                    class:active={darkMode === "default"}
                    onclick={() => changeDarkMode("default")}
                >
                    [default]
                </button>
                <button
                    type="button"
                    class="tui-btn"
                    class:active={darkMode === "standard-dark"}
                    onclick={() => changeDarkMode("standard-dark")}
                >
                    [dark]
                </button>
                <button
                    type="button"
                    class="tui-btn"
                    class:active={darkMode === "themed-dark"}
                    onclick={() => changeDarkMode("themed-dark")}
                >
                    [themed]
                </button>
            </span>

            <button
                type="button"
                class="tui-btn"
                onclick={() =>
                    (popover = {
                        kind: "create",
                        page: currentPage,
                        quote: O.none,
                        rects: [],
                    })}
            >
                [+ note (n)]
            </button>

            <button
                type="button"
                class="tui-btn"
                class:active={showNotesSidebar}
                onclick={() => (showNotesSidebar = !showNotesSidebar)}
            >
                [notes ({notes.length}) (m)]
            </button>
        </div>
    </header>

    {#if viewerError}
        <div class="error-banner">[ERROR]: {viewerError}</div>
    {/if}

    <div class="viewer-body">
        <div class="viewer-viewport">
            {#if popover}
                <NotePopover
                    mode={popover}
                    {defaultColor}
                    onSave={handleSaveNote}
                    onDelete={handleDeleteNote}
                    onClose={() => (popover = null)}
                />
            {/if}

            {#if calmMode}
                <article class="calm-reader">
                    {#each calmPages as pageText, i (i)}
                        {@const pageNum = i + 1}
                        {@const pageNotes = notesForPage(notes, pageNum)}
                        <section
                            bind:this={pageWrapRefs[i]}
                            class="calm-page"
                            onmouseenter={() => (currentPage = pageNum)}
                            onmouseup={() => capturePageSelection(pageNum)}
                        >
                            <div class="page-marker">
                                — page {pageNum}
                                {#if pageNotes.length > 0}
                                    · {pageNotes.length} note{pageNotes.length
                                    === 1
                                        ? ""
                                        : "s"}
                                {/if} —
                            </div>
                            <p>{pageText}</p>
                        </section>
                    {/each}
                </article>
            {:else}
                <div
                    class="pdf-stack"
                    data-pdf-mode={darkMode}
                >
                    {#each Array(totalPages) as _, i (i)}
                        {@const pageNum = i + 1}
                        {@const pageNotes = notesForPage(notes, pageNum)}
                        <!-- svelte-ignore a11y_click_events_have_key_events -->
                        <!-- svelte-ignore a11y_no_static_element_interactions -->
                        <div
                            bind:this={pageWrapRefs[i]}
                            class="pdf-page-wrap"
                            style="--scale-factor: {SCALE}; --total-scale-factor: {SCALE};"
                            onmouseenter={() => (currentPage = pageNum)}
                            onmouseup={() => capturePageSelection(pageNum)}
                            onclick={(e) => handlePageClick(pageNum, e)}
                        >
                            <canvas
                                bind:this={canvasRefs[i]}
                                class="pdf-canvas"
                            ></canvas>

                            <div
                                class="highlight-layer"
                                aria-hidden="true"
                            >
                                {#each pageNotes as note (note.id)}
                                    {@const style =
                                        HIGHLIGHT_STYLES[note.color]}
                                    {#each note.rects as r, ri (ri)}
                                        <span
                                            class="hl-rect"
                                            class:active-hl={activeNoteId
                                                === note.id}
                                            style="left: {r.x * 100}%; top: {r.y
                                                * 100}%; width: {r.width
                                                * 100}%; height: {r.height
                                                * 100}%; background: {style.fill}; border-bottom-color: {style.border};"
                                        ></span>
                                    {/each}
                                {/each}

                                {#if popover?.kind === "create" && popover.page === pageNum}
                                    {#each popover.rects as r, ri (ri)}
                                        <span
                                            class="hl-rect preview-hl"
                                            style="left: {r.x * 100}%; top: {r.y
                                                * 100}%; width: {r.width
                                                * 100}%; height: {r.height
                                                * 100}%;"
                                        ></span>
                                    {/each}
                                {/if}
                            </div>

                            <div
                                bind:this={textLayerRefs[i]}
                                class="textLayer"
                            ></div>
                        </div>
                    {/each}
                </div>
            {/if}
        </div>

        {#if showNotesSidebar}
            <NoteList
                {notes}
                {activeNoteId}
                onSelect={jumpToNote}
                onDelete={handleDeleteNote}
                onClose={() => (showNotesSidebar = false)}
            />
        {/if}
    </div>
</div>

<style>
    .viewer-shell {
        display: flex;
        flex-direction: column;
        height: 100vh;
        background: var(--bg);
        color: var(--fg);
    }
    .viewer-bar {
        display: flex;
        flex-wrap: wrap;
        justify-content: space-between;
        align-items: center;
        gap: 0.5rem;
        padding: 0.6rem 1rem;
        border-bottom: 1px solid var(--border);
        background: var(--bg-alt);
    }
    .controls {
        display: flex;
        flex-wrap: wrap;
        gap: 0.65rem;
        align-items: center;
    }
    .active {
        color: var(--accent);
        font-weight: bold;
    }
    .error-banner {
        background: var(--danger);
        color: var(--bg);
        padding: 0.5rem 1rem;
    }
    .viewer-body {
        display: flex;
        flex: 1;
        min-height: 0;
    }
    .viewer-viewport {
        position: relative;
        flex: 1;
        overflow-y: auto;
        padding: 1.5rem;
    }
    .pdf-stack {
        display: flex;
        flex-direction: column;
        align-items: center;
        gap: 1.25rem;
    }
    .pdf-page-wrap {
        position: relative;
        width: fit-content;
        line-height: 0;
        box-shadow: 0 2px 10px rgba(0, 0, 0, 0.35);
    }
    .pdf-canvas {
        display: block;
        position: relative;
        z-index: 1;
    }
    /* Isolate dark-mode filter to the canvas so highlight colors remain accurate */
    .pdf-stack[data-pdf-mode="standard-dark"] .pdf-canvas {
        filter: invert(0.92) hue-rotate(180deg);
    }
    .pdf-stack[data-pdf-mode="themed-dark"] .pdf-canvas {
        filter: var(--pdf-themed-filter);
    }
    .highlight-layer {
        position: absolute;
        inset: 0;
        z-index: 2;
        pointer-events: none;
    }
    .hl-rect {
        position: absolute;
        border-bottom: 2px solid transparent;
        box-sizing: border-box;
    }
    .hl-rect.active-hl {
        outline: 1px solid var(--fg);
    }
    .hl-rect.preview-hl {
        background: rgba(215, 153, 33, 0.28);
        border-bottom: 2px dashed var(--accent);
    }

    /* Scoped PDF.js TextLayer styling (avoids pdf_viewer.css :root side effects) */
    .textLayer {
        position: absolute;
        inset: 0;
        z-index: 3;
        overflow: hidden;
        line-height: 1;
        text-size-adjust: none;
        transform-origin: 0 0;
        --min-font-size: 1;
        --text-scale-factor: calc(
            var(--total-scale-factor) * var(--min-font-size)
        );
    }
    .textLayer :global(span),
    .textLayer :global(br) {
        color: transparent;
        position: absolute;
        white-space: pre;
        cursor: text;
        transform-origin: 0% 0%;
    }
    .textLayer :global(::selection) {
        background: rgba(69, 133, 136, 0.35);
    }

    .calm-reader {
        max-width: 72ch;
        margin: 0 auto;
        line-height: 1.75;
        font-size: 1.05rem;
    }
    .page-marker {
        color: var(--fg-muted);
        font-size: 0.8rem;
        margin: 1.5rem 0 0.5rem;
    }
</style>
