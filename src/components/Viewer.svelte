<script lang="ts">
    import { onDestroy, onMount, tick, untrack } from "svelte";
    import type { PDFDocumentProxy, PDFPageProxy } from "pdfjs-dist";
    import * as E from "fp-ts/Either";
    import * as O from "fp-ts/Option";
    import {
        addNote,
        deleteNote,
        getBookChapters,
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
    import { extractCalmPage } from "../lib/pdfCalm";
    import {
        loadPdfJs,
        openPdfDocument,
        type PdfJsModule,
        type PdfLoadingTask,
    } from "../lib/pdfjs";
    import { markLibraryDirty } from "../lib/stores";
    import NoteList from "./NoteList.svelte";
    import NotePopover, { type PopoverMode } from "./NotePopover.svelte";
    import type {
        AppError,
        Book,
        BookChapter,
        CalmPageContent,
        HighlightColor,
        HighlightRect,
        Note,
        PdfDarkMode,
        Progress,
    } from "../lib/types";

    type PdfRenderTask = ReturnType<PDFPageProxy["render"]>;

    const MIN_SCALE: number = 0.7;
    const MAX_SCALE: number = 2.6;
    const SCALE_STEP: number = 0.2;
    const DEFAULT_SCALE: number = 1.4;
    const PAGE_BUFFER: number = 2;

    interface PendingSelection {
        readonly page:  number;
        readonly quote: string;
        readonly rects: readonly HighlightRect[];
    }

    interface PageSize {
        readonly width:  number;
        readonly height: number;
    }

    interface Props {
        readonly book:              Book;
        readonly calmModeDefault:   boolean;
        readonly onBack:            () => void;
        readonly onProgressSaved:   (progress: Progress) => void;
        readonly onDarkModeChanged: (mode: PdfDarkMode) => void;
    }

    let {
        book,
        calmModeDefault,
        onBack,
        onProgressSaved,
        onDarkModeChanged,
    }: Props = $props();

    const isPdf: boolean = $derived(book.file_type === "pdf");

    let pdfjsLib: PdfJsModule | null = null;
    let loadingTask: PdfLoadingTask | null = null;
    let pdfDoc: PDFDocumentProxy | null = $state<PDFDocumentProxy | null>(null);
    let defaultPageSize: PageSize = $state<PageSize>({
        width:  820,
        height: 1060,
    });
    let scale: number = $state<number>(DEFAULT_SCALE);

    let chapters: readonly BookChapter[] = $state<readonly BookChapter[]>([]);
    let isLoadingBook: boolean = $state<boolean>(true);

    let totalPages: number = $state<number>(0);

    let currentPage: number = $state<number>(
        untrack((): number => Math.max(1, book.progress.page)),
    );
    let lastSavedPage: number = $state<number>(
        untrack((): number => book.progress.page),
    );
    let darkMode: PdfDarkMode = $state<PdfDarkMode>(
        untrack((): PdfDarkMode => book.pdf_dark_mode),
    );
    let calmMode: boolean = $state<boolean>(
        untrack((): boolean => calmModeDefault),
    );

    let calmCache: Readonly<Record<number, CalmPageContent>> = $state<
        Readonly<Record<number, CalmPageContent>>
    >({});
    let calmInFlight: Set<number> = new Set<number>();

    let notes: readonly Note[] = $state<readonly Note[]>([]);
    let viewerError: string | null = $state<string | null>(null);

    let highlightMode: boolean = $state<boolean>(false);
    let showNotesSidebar: boolean = $state<boolean>(false);
    let defaultColor: HighlightColor = $state<HighlightColor>("yellow");
    let popover: PopoverMode | null = $state<PopoverMode | null>(null);
    let pendingSelection: PendingSelection | null =
        $state<PendingSelection | null>(null);

    let viewportRef: HTMLDivElement | null = $state<HTMLDivElement | null>(
        null,
    );

    let canvasRefs: (HTMLCanvasElement | null)[] = [];
    let textLayerRefs: (HTMLDivElement | null)[] = [];
    let pageWrapRefs: (HTMLElement | null)[] = [];
    let renderedPages: Set<number> = new Set<number>();
    let renderingPages: Set<number> = new Set<number>();
    let activeRenderTasks: Map<number, PdfRenderTask> = new Map<
        number,
        PdfRenderTask
    >();
    let pageObserver: IntersectionObserver | null = null;
    let progressTimer: ReturnType<typeof setInterval> | null = null;
    let renderGeneration: number = 0;
    let needsInitialScroll: boolean = true;

    const activeNoteId: string | null = $derived(
        popover?.kind === "view" ? popover.note.id : null,
    );

    const activeChapter: BookChapter | undefined = $derived(
        !isPdf ? chapters[currentPage - 1] : undefined,
    );

    const isCancelledError: (err: unknown) => boolean = (
        err: unknown,
    ): boolean =>
        err instanceof Error
        && (err.name === "RenderingCancelledException"
            || err.message.includes("Rendering cancelled"));

    const cancelAllRenderTasks: () => void = (): void => {
        for (const task of activeRenderTasks.values()) {
            task.cancel();
        }
        activeRenderTasks.clear();
    };

    const persistProgressIfDirty: () => Promise<void> =
        async (): Promise<void> => {
            if (currentPage === lastSavedPage || totalPages === 0) {
                return;
            }
            const totalUnits: O.Option<number> =
                totalPages > 0 ? O.some(totalPages) : O.none;
            const res: E.Either<AppError, Progress> = await updateProgress(
                book.library_id,
                book.id,
                currentPage,
                totalUnits,
            )();
            if (E.isRight(res)) {
                lastSavedPage = currentPage;
                onProgressSaved(res.right);
            }
        };

    const handleBack: () => Promise<void> = async (): Promise<void> => {
        try {
            await persistProgressIfDirty();
        } finally {
            onBack();
        }
    };

    const changeDarkMode: (next: PdfDarkMode) => Promise<void> = async (
        next: PdfDarkMode,
    ): Promise<void> => {
        darkMode = next;
        const res: E.Either<AppError, void> = await setPdfDarkMode(
            book.library_id,
            book.id,
            next,
        )();
        if (E.isRight(res)) {
            onDarkModeChanged(next);
        }
    };

    const ensureCalmPageLoaded: (pageNum: number) => Promise<void> = async (
        pageNum: number,
    ): Promise<void> => {
        const doc: PDFDocumentProxy | null = pdfDoc;
        if (
            !doc
            || pageNum < 1
            || pageNum > doc.numPages
            || calmCache[pageNum]
            || calmInFlight.has(pageNum)
        ) {
            return;
        }
        calmInFlight.add(pageNum);
        try {
            const content: CalmPageContent = await extractCalmPage(
                doc,
                pageNum,
            );
            calmCache = { ...calmCache, [pageNum]: content };
        } finally {
            calmInFlight.delete(pageNum);
        }
    };

    const renderSinglePdfPage: (
        doc: PDFDocumentProxy,
        pageNum: number,
        gen: number,
    ) => Promise<void> = async (
        doc: PDFDocumentProxy,
        pageNum: number,
        gen: number,
    ): Promise<void> => {
        if (
            gen !== renderGeneration
            || pageNum < 1
            || pageNum > doc.numPages
            || renderedPages.has(pageNum)
            || renderingPages.has(pageNum)
        ) {
            return;
        }

        const canvas: HTMLCanvasElement | null | undefined =
            canvasRefs[pageNum - 1];
        const textLayerEl: HTMLDivElement | null | undefined =
            textLayerRefs[pageNum - 1];
        if (!canvas) {
            return;
        }

        const prevTask: PdfRenderTask | undefined =
            activeRenderTasks.get(pageNum);
        if (prevTask) {
            prevTask.cancel();
            activeRenderTasks.delete(pageNum);
        }

        renderingPages.add(pageNum);
        let currentTask: PdfRenderTask | null = null;

        try {
            const page: PDFPageProxy = await doc.getPage(pageNum);
            if (gen !== renderGeneration) {
                return;
            }

            const viewport: ReturnType<PDFPageProxy["getViewport"]> =
                page.getViewport({ scale });
            const outputScale: number = Math.min(
                window.devicePixelRatio || 1,
                2,
            );

            canvas.width = Math.floor(viewport.width * outputScale);
            canvas.height = Math.floor(viewport.height * outputScale);
            canvas.style.width = `${viewport.width}px`;
            canvas.style.height = `${viewport.height}px`;

            const ctx: CanvasRenderingContext2D | null =
                canvas.getContext("2d");
            if (ctx) {
                const renderTask: PdfRenderTask =
                    outputScale !== 1
                        ? page.render({
                              canvasContext: ctx,
                              viewport,
                              canvas,
                              transform:     [
                                  outputScale,
                                  0,
                                  0,
                                  outputScale,
                                  0,
                                  0,
                              ],
                          })
                        : page.render({
                              canvasContext: ctx,
                              viewport,
                              canvas,
                          });
                currentTask = renderTask;
                activeRenderTasks.set(pageNum, renderTask);
                await renderTask.promise;
            }

            if (gen !== renderGeneration) {
                return;
            }

            if (textLayerEl) {
                textLayerEl.replaceChildren();
                const textContent: Awaited<
                    ReturnType<PDFPageProxy["getTextContent"]>
                > = await page.getTextContent();
                if (gen !== renderGeneration) {
                    return;
                }
                const lib: PdfJsModule = pdfjsLib ?? (await loadPdfJs());
                pdfjsLib = lib;
                const textLayer: InstanceType<PdfJsModule["TextLayer"]> =
                    new lib.TextLayer({
                        textContentSource: textContent,
                        container:         textLayerEl,
                        viewport,
                    });
                await textLayer.render();
            }

            if (gen === renderGeneration) {
                renderedPages.add(pageNum);
            }
        } catch (err: unknown) {
            if (!isCancelledError(err) && gen === renderGeneration) {
                viewerError = err instanceof Error ? err.message : String(err);
            }
        } finally {
            if (
                currentTask !== null
                && activeRenderTasks.get(pageNum) === currentTask
            ) {
                activeRenderTasks.delete(pageNum);
            }
            renderingPages.delete(pageNum);
        }
    };

    const renderWindowAround: (centerPage: number) => void = (
        centerPage: number,
    ): void => {
        const doc: PDFDocumentProxy | null = pdfDoc;
        if (!doc) {
            return;
        }
        const gen: number = renderGeneration;
        const lo: number = Math.max(1, centerPage - PAGE_BUFFER);
        const hi: number = Math.min(doc.numPages, centerPage + PAGE_BUFFER);

        for (let p: number = lo; p <= hi; p += 1) {
            if (calmMode) {
                void ensureCalmPageLoaded(p);
            } else {
                void renderSinglePdfPage(doc, p, gen);
            }
        }
    };

    const setupPageObserver: (gen: number) => Promise<void> = async (
        gen: number,
    ): Promise<void> => {
        pageObserver?.disconnect();
        await tick();

        if (
            gen !== renderGeneration
            || !viewportRef
            || !isPdf
            || totalPages === 0
        ) {
            return;
        }

        const startPage: number = untrack((): number => currentPage);
        if (needsInitialScroll) {
            needsInitialScroll = false;
            if (startPage > 1) {
                const targetEl: HTMLElement | null | undefined =
                    pageWrapRefs[startPage - 1];
                targetEl?.scrollIntoView({
                    behavior: "instant",
                    block:    "start",
                });
            }
        }

        const observer: IntersectionObserver = new IntersectionObserver(
            (entries: IntersectionObserverEntry[]): void => {
                if (gen !== renderGeneration) {
                    return;
                }
                let bestPage: number | null = null;
                let bestRatio: number = 0;

                for (const entry of entries) {
                    const raw: string | undefined = (
                        entry.target as HTMLElement
                    ).dataset["page"];
                    const pageNum: number = raw
                        ? Number.parseInt(raw, 10)
                        : Number.NaN;
                    if (!Number.isFinite(pageNum)) {
                        continue;
                    }

                    if (entry.isIntersecting) {
                        renderWindowAround(pageNum);
                        if (entry.intersectionRatio > bestRatio) {
                            bestRatio = entry.intersectionRatio;
                            bestPage = pageNum;
                        }
                    }
                }

                if (bestPage !== null) {
                    currentPage = bestPage;
                }
            },
            {
                root:       viewportRef,
                rootMargin: "350px 0px",
                threshold:  [0.05, 0.25, 0.5, 0.75],
            },
        );

        for (let i: number = 0; i < totalPages; i += 1) {
            const el: HTMLElement | null | undefined = pageWrapRefs[i];
            if (el) {
                observer.observe(el);
            }
        }

        pageObserver = observer;
        renderWindowAround(startPage);
    };

    const scrollToPage: (pageNum: number, behavior?: ScrollBehavior) => void = (
        pageNum: number,
        behavior: ScrollBehavior = "smooth",
    ): void => {
        const clamped: number = Math.max(1, Math.min(totalPages, pageNum));
        currentPage = clamped;

        if (!isPdf) {
            viewportRef?.scrollTo({ top: 0, behavior });
            return;
        }

        const el: HTMLElement | null | undefined = pageWrapRefs[clamped - 1];
        el?.scrollIntoView({ behavior, block: "start" });
        renderWindowAround(clamped);
    };

    const adjustZoom: (delta: number) => void = (delta: number): void => {
        const next: number = Number(
            Math.max(MIN_SCALE, Math.min(MAX_SCALE, scale + delta)).toFixed(2),
        );
        if (next === scale) {
            return;
        }
        scale = next;
    };

    const resetZoom: () => void = (): void => {
        scale = DEFAULT_SCALE;
    };

    const capturePageSelection: (pageNum: number) => void = (
        pageNum: number,
    ): void => {
        const selection: Selection | null = window.getSelection();
        if (!selection || selection.isCollapsed || selection.rangeCount === 0) {
            pendingSelection = null;
            return;
        }

        const quote: string = selection.toString().replace(/\s+/g, " ").trim();
        if (!quote) {
            pendingSelection = null;
            return;
        }

        const pageEl: HTMLElement | null | undefined =
            pageWrapRefs[pageNum - 1];
        const rects: readonly HighlightRect[] =
            isPdf && !calmMode && pageEl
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

    const openSelectionPopover: () => void = (): void => {
        if (!pendingSelection) {
            return;
        }
        popover = {
            kind:  "create",
            page:  pendingSelection.page,
            quote: O.some(pendingSelection.quote),
            rects: pendingSelection.rects,
        };
        pendingSelection = null;
        window.getSelection()?.removeAllRanges();
    };

    const handlePageClick: (pageNum: number, e: MouseEvent) => void = (
        pageNum: number,
        e: MouseEvent,
    ): void => {
        const selection: Selection | null = window.getSelection();
        if (selection && !selection.isCollapsed) {
            return;
        }

        const pageEl: HTMLElement | null | undefined =
            pageWrapRefs[pageNum - 1];
        if (!pageEl) {
            return;
        }

        const rect: DOMRect = pageEl.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) {
            return;
        }

        const nx: number = (e.clientX - rect.left) / rect.width;
        const ny: number = (e.clientY - rect.top) / rect.height;
        const hit: O.Option<Note> = findNoteAtPoint(notes, pageNum, nx, ny);

        if (O.isSome(hit)) {
            popover = { kind: "view", note: hit.value };
        }
    };

    const handleSaveNote: (params: {
        readonly page:  number;
        readonly quote: O.Option<string>;
        readonly text:  string;
        readonly color: HighlightColor;
        readonly rects: readonly HighlightRect[];
    }) => Promise<void> = async (params: {
        readonly page:  number;
        readonly quote: O.Option<string>;
        readonly text:  string;
        readonly color: HighlightColor;
        readonly rects: readonly HighlightRect[];
    }): Promise<void> => {
        defaultColor = params.color;
        const res: E.Either<AppError, Note> = await addNote({
            libraryId: book.library_id,
            bookId:    book.id,
            page:      params.page,
            quote:     params.quote,
            text:      params.text,
            color:     params.color,
            rects:     params.rects,
        })();

        if (E.isRight(res)) {
            notes = [...notes, res.right];
            popover = null;
            pendingSelection = null;
            markLibraryDirty(book.library_id);
        } else {
            viewerError = res.left.message;
        }
    };

    const handleDeleteNote: (noteId: string) => Promise<void> = async (
        noteId: string,
    ): Promise<void> => {
        const res: E.Either<AppError, void> = await deleteNote(
            book.library_id,
            book.id,
            noteId,
        )();
        if (E.isRight(res)) {
            notes = notes.filter((n: Note): boolean => n.id !== noteId);
            if (popover?.kind === "view" && popover.note.id === noteId) {
                popover = null;
            }
            markLibraryDirty(book.library_id);
        } else {
            viewerError = res.left.message;
        }
    };

    const jumpToNote: (note: Note) => void = (note: Note): void => {
        popover = { kind: "view", note };
        scrollToPage(note.page, "smooth");
    };

    const handleKeydown: (e: KeyboardEvent) => void = (
        e: KeyboardEvent,
    ): void => {
        if (
            e.target instanceof HTMLInputElement
            || e.target instanceof HTMLTextAreaElement
            || e.ctrlKey
            || e.metaKey
            || e.altKey
        ) {
            return;
        }

        if (e.key === "Escape") {
            if (popover) {
                popover = null;
            } else {
                void handleBack();
            }
        } else if (e.key === "j" || e.key === "ArrowDown") {
            e.preventDefault();
            viewportRef?.scrollBy({ top: 120, behavior: "smooth" });
        } else if (e.key === "k" || e.key === "ArrowUp") {
            e.preventDefault();
            viewportRef?.scrollBy({ top: -120, behavior: "smooth" });
        } else if (e.key === "PageDown" || e.key === " ") {
            e.preventDefault();
            if (isPdf) {
                scrollToPage(currentPage + 1);
            } else {
                viewportRef?.scrollBy({
                    top:      viewportRef.clientHeight * 0.85,
                    behavior: "smooth",
                });
            }
        } else if (e.key === "PageUp") {
            e.preventDefault();
            if (isPdf) {
                scrollToPage(currentPage - 1);
            } else {
                viewportRef?.scrollBy({
                    top:      -viewportRef.clientHeight * 0.85,
                    behavior: "smooth",
                });
            }
        } else if (e.key === "g") {
            scrollToPage(1);
        } else if (e.key === "G") {
            scrollToPage(totalPages);
        } else if (e.key === "[" && !isPdf) {
            scrollToPage(currentPage - 1);
        } else if (e.key === "]" && !isPdf) {
            scrollToPage(currentPage + 1);
        } else if ((e.key === "+" || e.key === "=") && isPdf && !calmMode) {
            e.preventDefault();
            adjustZoom(SCALE_STEP);
        } else if (e.key === "-" && isPdf && !calmMode) {
            e.preventDefault();
            adjustZoom(-SCALE_STEP);
        } else if (e.key === "0" && isPdf && !calmMode) {
            e.preventDefault();
            resetZoom();
        } else if (e.key === "c" && isPdf) {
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
        } else if (e.key === "d" && isPdf) {
            const order: readonly PdfDarkMode[] = [
                "default",
                "standard-dark",
                "themed-dark",
            ];
            const next: PdfDarkMode | undefined =
                order[(order.indexOf(darkMode) + 1) % order.length];
            if (next) {
                void changeDarkMode(next);
            }
        }
    };

    // Single owner of PDF page observer & rendering across initial mount, zoom, and calm mode
    $effect(() => {
        const _calm: boolean = calmMode;
        const currentScale: number = scale;
        const doc: PDFDocumentProxy | null = pdfDoc;
        if (!doc || !isPdf) {
            return;
        }

        renderGeneration += 1;
        const gen: number = renderGeneration;
        cancelAllRenderTasks();
        pageObserver?.disconnect();
        renderedPages = new Set<number>();
        renderingPages = new Set<number>();
        void _calm;

        void doc
            .getPage(1)
            .then((p1: PDFPageProxy): void => {
                if (gen !== renderGeneration) {
                    return;
                }
                const vp: ReturnType<PDFPageProxy["getViewport"]> =
                    p1.getViewport({ scale: currentScale });
                defaultPageSize = { width: vp.width, height: vp.height };
                void setupPageObserver(gen);
            })
            .catch((err: unknown): void => {
                if (gen === renderGeneration && !isCancelledError(err)) {
                    viewerError =
                        err instanceof Error ? err.message : String(err);
                }
            });
    });

    onMount(async (): Promise<void> => {
        const notesResult: E.Either<AppError, readonly Note[]> = await getNotes(
            book.library_id,
            book.id,
        )();
        if (E.isRight(notesResult)) {
            notes = notesResult.right;
        }

        if (isPdf) {
            const bytesResult: E.Either<AppError, ArrayBuffer> =
                await readBookBytes(book.library_id, book.id)();
            if (E.isLeft(bytesResult)) {
                viewerError = bytesResult.left.message;
                isLoadingBook = false;
                return;
            }

            try {
                pdfjsLib = await loadPdfJs();
                loadingTask = await openPdfDocument(bytesResult.right);
                const doc: PDFDocumentProxy = await loadingTask.promise;

                totalPages = doc.numPages;
                currentPage = Math.max(
                    1,
                    Math.min(doc.numPages, book.progress.page || 1),
                );
                isLoadingBook = false;
                pdfDoc = doc;
            } catch (err: unknown) {
                viewerError = err instanceof Error ? err.message : String(err);
                isLoadingBook = false;
                return;
            }
        } else {
            const chaptersResult: E.Either<AppError, readonly BookChapter[]> =
                await getBookChapters(book.library_id, book.id)();
            if (E.isLeft(chaptersResult)) {
                viewerError = chaptersResult.left.message;
                isLoadingBook = false;
                return;
            }
            chapters = chaptersResult.right;
            totalPages = chaptersResult.right.length;
            currentPage = Math.max(
                1,
                Math.min(totalPages, book.progress.page || 1),
            );
            isLoadingBook = false;
        }

        progressTimer = setInterval((): void => {
            void persistProgressIfDirty();
        }, 20_000);
    });

    onDestroy((): void => {
        renderGeneration += 1;
        cancelAllRenderTasks();
        pageObserver?.disconnect();
        if (progressTimer) {
            clearInterval(progressTimer);
        }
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
            onclick={(): void => {
                void handleBack();
            }}
        >
            [← back (Esc)]
        </button>
        <span class="title">
            {book.title} — {isPdf ? "p." : "ch."}{currentPage}/{totalPages}
        </span>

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
                onclick={(): void => {
                    highlightMode = !highlightMode;
                }}
            >
                [highlight: {highlightMode ? "ON" : "OFF"}]
            </button>

            {#if isPdf}
                <button
                    type="button"
                    class="tui-btn"
                    class:active={calmMode}
                    onclick={(): void => {
                        calmMode = !calmMode;
                    }}
                >
                    [calm: {calmMode ? "ON" : "OFF"}]
                </button>

                {#if !calmMode}
                    <span
                        class="zoom-group"
                        role="group"
                        aria-label="Zoom"
                    >
                        <button
                            type="button"
                            class="tui-btn"
                            onclick={(): void => adjustZoom(-SCALE_STEP)}
                        >
                            [-]
                        </button>
                        <button
                            type="button"
                            class="tui-btn"
                            onclick={resetZoom}
                        >
                            [{Math.round((scale / DEFAULT_SCALE) * 100)}%]
                        </button>
                        <button
                            type="button"
                            class="tui-btn"
                            onclick={(): void => adjustZoom(SCALE_STEP)}
                        >
                            [+]
                        </button>
                    </span>

                    <span
                        class="dark-group"
                        role="group"
                        aria-label="PDF dark mode"
                    >
                        <button
                            type="button"
                            class="tui-btn"
                            class:active={darkMode === "default"}
                            onclick={(): void => {
                                void changeDarkMode("default");
                            }}
                        >
                            [default]
                        </button>
                        <button
                            type="button"
                            class="tui-btn"
                            class:active={darkMode === "standard-dark"}
                            onclick={(): void => {
                                void changeDarkMode("standard-dark");
                            }}
                        >
                            [dark]
                        </button>
                        <button
                            type="button"
                            class="tui-btn"
                            class:active={darkMode === "themed-dark"}
                            onclick={(): void => {
                                void changeDarkMode("themed-dark");
                            }}
                        >
                            [themed]
                        </button>
                    </span>
                {/if}
            {:else}
                <span class="chapter-nav">
                    <button
                        type="button"
                        class="tui-btn"
                        disabled={currentPage <= 1}
                        onclick={(): void => scrollToPage(currentPage - 1)}
                    >
                        [← prev (&#91;)]
                    </button>
                    <button
                        type="button"
                        class="tui-btn"
                        disabled={currentPage >= totalPages}
                        onclick={(): void => scrollToPage(currentPage + 1)}
                    >
                        [next (&#93;) →]
                    </button>
                </span>
            {/if}

            <button
                type="button"
                class="tui-btn"
                onclick={(): void => {
                    popover = {
                        kind: "create",
                        page: currentPage,
                        quote: O.none,
                        rects: [],
                    };
                }}
            >
                [+ note (n)]
            </button>

            <button
                type="button"
                class="tui-btn"
                class:active={showNotesSidebar}
                onclick={(): void => {
                    showNotesSidebar = !showNotesSidebar;
                }}
            >
                [notes ({notes.length}) (m)]
            </button>
        </div>
    </header>

    {#if viewerError}
        <div class="error-banner">[ERROR]: {viewerError}</div>
    {/if}

    <div class="viewer-body">
        <div
            bind:this={viewportRef}
            class="viewer-viewport"
        >
            {#if popover}
                <NotePopover
                    mode={popover}
                    {defaultColor}
                    onSave={handleSaveNote}
                    onDelete={handleDeleteNote}
                    onClose={(): void => {
                        popover = null;
                    }}
                />
            {/if}

            {#if isLoadingBook}
                <p class="loading-msg">Opening {book.title}...</p>
            {:else if !isPdf}
                {#if activeChapter}
                    {@const chNotes = notesForPage(notes, activeChapter.index)}
                    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
                    <article
                        class="calm-reader chapter-reader"
                        onmouseup={(): void =>
                            capturePageSelection(activeChapter.index)}
                    >
                        <div class="page-marker">
                            — {activeChapter.title} ({activeChapter.index}/{totalPages})
                            {#if chNotes.length > 0}
                                · {chNotes.length} note{chNotes.length === 1
                                    ? ""
                                    : "s"}
                            {/if} —
                        </div>
                        <div class="chapter-html">
                            {@html activeChapter.html}
                        </div>
                    </article>
                {/if}
            {:else if calmMode}
                <article class="calm-reader">
                    {#each Array(totalPages) as _, i (i)}
                        {@const pageNum = i + 1}
                        {@const pageNotes = notesForPage(notes, pageNum)}
                        {@const calmPage = calmCache[pageNum]}
                        <!-- svelte-ignore a11y_no_static_element_interactions -->
                        <section
                            bind:this={pageWrapRefs[i]}
                            data-page={pageNum}
                            class="calm-page"
                            onmouseup={(): void =>
                                capturePageSelection(pageNum)}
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

                            {#if calmPage}
                                {#each calmPage.images as imgSrc, imgIdx (imgIdx)}
                                    <img
                                        class="calm-img"
                                        src={imgSrc}
                                        alt={`Figure on page ${pageNum}`}
                                    />
                                {/each}
                                {#each calmPage.blocks as block, bIdx (bIdx)}
                                    {#if block.kind === "heading"}
                                        {#if block.level === 1}
                                            <h1 class="calm-h1">
                                                {block.text}
                                            </h1>
                                        {:else if block.level === 2}
                                            <h2 class="calm-h2">
                                                {block.text}
                                            </h2>
                                        {:else}
                                            <h3 class="calm-h3">
                                                {block.text}
                                            </h3>
                                        {/if}
                                    {:else}
                                        <p>{block.text}</p>
                                    {/if}
                                {/each}
                            {:else}
                                <p class="loading-msg">
                                    Loading page {pageNum}...
                                </p>
                            {/if}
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
                            data-page={pageNum}
                            class="pdf-page-wrap"
                            style="--scale-factor: {scale}; --total-scale-factor: {scale}; min-width: {defaultPageSize.width}px; min-height: {defaultPageSize.height}px;"
                            onmouseup={(): void =>
                                capturePageSelection(pageNum)}
                            onclick={(e: MouseEvent): void =>
                                handlePageClick(pageNum, e)}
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
                                            style:left="{r.x * 100}%"
                                            style:top="{r.y * 100}%"
                                            style:width="{r.width * 100}%"
                                            style:height="{r.height * 100}%"
                                            style:background={style.fill}
                                            style:border-bottom-color={style.border}
                                        ></span>
                                    {/each}
                                {/each}

                                {#if popover?.kind === "create" && popover.page === pageNum}
                                    {#each popover.rects as r, ri (ri)}
                                        <span
                                            class="hl-rect preview-hl"
                                            style:left="{r.x * 100}%"
                                            style:top="{r.y * 100}%"
                                            style:width="{r.width * 100}%"
                                            style:height="{r.height * 100}%"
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
                onClose={(): void => {
                    showNotesSidebar = false;
                }}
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
    .loading-msg {
        color: var(--fg-muted);
        font-style: italic;
        text-align: center;
        padding: 2rem;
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
        background: var(--bg-alt);
        box-shadow: 0 2px 10px rgba(0, 0, 0, 0.35);
    }
    .pdf-canvas {
        display: block;
        position: relative;
        z-index: 1;
    }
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
    .calm-page {
        min-height: 12rem;
    }
    .calm-img {
        display: block;
        max-width: 100%;
        height: auto;
        margin: 1rem auto;
        border: 1px solid var(--border);
    }
    .chapter-html :global(h1),
    .chapter-html :global(h2),
    .chapter-html :global(h3) {
        color: var(--accent);
        line-height: 1.3;
    }
    .chapter-html :global(a) {
        color: var(--info);
    }
    .chapter-html :global(img),
    .chapter-html :global(svg) {
        max-width: 100%;
        height: auto;
        display: block;
        margin: 1rem auto;
    }
    .chapter-html :global(blockquote) {
        border-left: 3px solid var(--accent);
        margin: 1rem 0;
        padding: 0.25rem 0.85rem;
        background: var(--bg-alt);
        color: var(--fg-muted);
    }
    .page-marker {
        color: var(--fg-muted);
        font-size: 0.8rem;
        margin: 1.5rem 0 0.5rem;
    }

    .calm-h1 {
        color: var(--accent);
        font-size: 1.45rem;
        line-height: 1.3;
        margin: 1.5rem 0 0.65rem;
        padding-bottom: 0.25rem;
        border-bottom: 1px solid var(--border);
    }
    .calm-h2 {
        color: var(--info);
        font-size: 1.22rem;
        line-height: 1.35;
        margin: 1.25rem 0 0.5rem;
    }
    .calm-h3 {
        color: var(--accent-2);
        font-size: 1.08rem;
        line-height: 1.4;
        margin: 1rem 0 0.4rem;
    }
</style>
