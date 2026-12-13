<script lang="ts">
    import { untrack } from "svelte";
    import { open } from "@tauri-apps/plugin-dialog";
    import type {
        PDFDocumentLoadingTask,
        PDFDocumentProxy,
        PDFPageProxy,
    } from "pdfjs-dist";
    import * as E from "fp-ts/Either";
    import * as O from "fp-ts/Option";
    import {
        addBook,
        detectFilePages,
        previewMetadata,
        readBookBytes,
        saveBookCover,
    } from "../lib/api";
    import { loadPdfJs, type PdfJsModule } from "../lib/pdfjs";
    import {
        buildAcademicMeta,
        collectGenres,
        parseOptionalInt,
    } from "../lib/utils";
    import AuthorListInput from "./AuthorListInput.svelte";
    import TuiSelect, { type SelectOption } from "./TuiSelect.svelte";
    import {
        ALL_PUBLICATION_KINDS,
        type AddBookPayload,
        type AppError,
        type Book,
        type BookType,
        type Config,
        type Contributor,
        type ContributorRole,
        type ExtractedMetadata,
        type LibrarySummary,
        type PublicationKind,
    } from "../lib/types";

    interface Props {
        readonly library:          readonly Book[];
        readonly libraries:        readonly LibrarySummary[];
        readonly defaultLibraryId: string;
        readonly config:           O.Option<Config>;
        readonly onAdded:          (book: Book) => void;
        readonly onClose:          () => void;
    }

    let {
        library,
        libraries,
        defaultLibraryId,
        config,
        onAdded,
        onClose,
    }: Props = $props();

    let targetLibraryId: string = $state<string>(
        untrack((): string => defaultLibraryId),
    );

    const libraryOptions: readonly SelectOption[] = $derived(
        libraries.map((lib: LibrarySummary): SelectOption => ({
            value: lib.id,
            label: lib.is_primary ? `${lib.name} (primary)` : lib.name,
        })),
    );

    const customGenres: readonly string[] = $derived(
        O.isSome(config) ? config.value.custom_genres : [],
    );
    const customTypes: readonly string[] = $derived(
        O.isSome(config) ? config.value.custom_types : [],
    );
    const availableGenres: readonly string[] = $derived(
        collectGenres(library, customGenres),
    );

    const bookTypeOptions: readonly SelectOption[] = $derived([
        { value: "book", label: "book" },
        { value: "paper", label: "paper" },
        { value: "academic-paper", label: "academic-paper" },
        ...customTypes.map((ct: string): SelectOption => ({
            value: ct,
            label: ct,
        })),
        { value: "__custom__", label: "+ custom type..." },
    ]);

    const publicationKindOptions: readonly SelectOption[] = [
        { value: "", label: "auto (from type / fields)" },
        ...ALL_PUBLICATION_KINDS.map((kind: PublicationKind): SelectOption => ({
            value: kind,
            label: kind,
        })),
    ];

    const contributorRoleOptions: readonly SelectOption[] = [
        { value: "editor", label: "editor" },
        { value: "illustrator", label: "illustrator" },
        { value: "translator", label: "translator" },
        { value: "contributor", label: "contributor" },
    ];

    let filePath: string = $state<string>("");
    let coverPath: O.Option<string> = $state<O.Option<string>>(O.none);
    let title: string = $state<string>("");
    let authors: readonly string[] = $state<readonly string[]>([]);
    let selectedGenres: readonly string[] = $state<readonly string[]>([]);
    let newGenreDraft: string = $state<string>("");
    let language: string = $state<string>("en");
    let yearStr: string = $state<string>("");
    let pagesStr: string = $state<string>("");
    let bookTypeChoice: string = $state<string>("book");
    let customTypeDraft: string = $state<string>("");

    let contributors: readonly Contributor[] = $state<readonly Contributor[]>(
        [],
    );
    let contribName: string = $state<string>("");
    let contribRole: ContributorRole = $state<ContributorRole>("editor");

    let pubKind: string = $state<string>("");
    let institution: string = $state<string>("");
    let department: string = $state<string>("");
    let degree: string = $state<string>("");
    let doi: string = $state<string>("");
    let arxivId: string = $state<string>("");
    let journal: string = $state<string>("");
    let conference: string = $state<string>("");
    let bookTitle: string = $state<string>("");
    let volume: string = $state<string>("");
    let issue: string = $state<string>("");
    let month: string = $state<string>("");
    let edition: string = $state<string>("");
    let publisher: string = $state<string>("");
    let location: string = $state<string>("");
    let isbn: string = $state<string>("");
    let issn: string = $state<string>("");
    let url: string = $state<string>("");
    let pagesRange: string = $state<string>("");
    let accessedDate: string = $state<string>("");

    let showAllCitationFields: boolean = $state<boolean>(false);
    let isExtracting: boolean = $state<boolean>(false);
    let isSubmitting: boolean = $state<boolean>(false);
    let formError: string | null = $state<string | null>(null);

    const showFullCitationFields: boolean = $derived(
        showAllCitationFields
            || bookTypeChoice !== "book"
            || (pubKind !== "" && pubKind !== "book"),
    );

    const resolveBookType: () => BookType = (): BookType => {
        if (
            bookTypeChoice === "book"
            || bookTypeChoice === "paper"
            || bookTypeChoice === "academic-paper"
        ) {
            return bookTypeChoice;
        }
        if (bookTypeChoice === "__custom__") {
            return { other: customTypeDraft.trim() || "other" };
        }
        return { other: bookTypeChoice };
    };

    const pickBookFile: () => Promise<void> = async (): Promise<void> => {
        formError = null;
        const selected: string | string[] | null = await open({
            multiple: false,
            filters:  [{ name: "Books", extensions: ["pdf", "epub", "mobi"] }],
        });
        if (typeof selected !== "string") {
            return;
        }

        filePath = selected;

        const stem: string =
            selected
                .split(/[/\\]/)
                .pop()
                ?.replace(/\.[^.]+$/, "") ?? "";
        if (!title.trim()) {
            title = stem;
        }

        isExtracting = true;
        const [pagesRes, previewRes]: readonly [
            E.Either<AppError, number>,
            E.Either<AppError, O.Option<ExtractedMetadata>>,
        ] = await Promise.all([
            detectFilePages(selected)(),
            previewMetadata(selected)(),
        ]);
        isExtracting = false;

        if (E.isRight(pagesRes)) {
            pagesStr = String(pagesRes.right);
        }

        if (E.isRight(previewRes) && O.isSome(previewRes.right)) {
            const meta: ExtractedMetadata = previewRes.right.value;
            if (O.isSome(meta.title)) {
                title = meta.title.value;
            }
            if (meta.authors.length > 0) {
                authors = meta.authors;
            }
            if (O.isSome(meta.year)) {
                yearStr = String(meta.year.value);
            }
            if (O.isSome(meta.pages)) {
                pagesStr = String(meta.pages.value);
            }
        }
    };

    const pickCoverFile: () => Promise<void> = async (): Promise<void> => {
        const selected: string | string[] | null = await open({
            multiple: false,
            filters:  [
                { name: "Images", extensions: ["jpg", "jpeg", "png", "webp"] },
            ],
        });
        if (typeof selected === "string") {
            coverPath = O.some(selected);
        }
    };

    const toggleGenre: (genre: string) => void = (genre: string): void => {
        selectedGenres = selectedGenres.includes(genre)
            ? selectedGenres.filter((g: string): boolean => g !== genre)
            : [...selectedGenres, genre];
    };

    const addCustomGenre: () => void = (): void => {
        const clean: string = newGenreDraft.trim();
        if (!clean) {
            return;
        }
        if (!selectedGenres.includes(clean)) {
            selectedGenres = [...selectedGenres, clean];
        }
        newGenreDraft = "";
    };

    const addContributor: () => void = (): void => {
        const clean: string = contribName.trim();
        if (!clean) {
            return;
        }
        contributors = [...contributors, { name: clean, role: contribRole }];
        contribName = "";
    };

    const removeContributor: (idx: number) => void = (idx: number): void => {
        contributors = contributors.filter(
            (_: Contributor, i: number): boolean => i !== idx,
        );
    };

    const generateFirstPageCover: (
        libraryId: string,
        bookId: string,
    ) => Promise<O.Option<string>> = async (
        libraryId: string,
        bookId: string,
    ): Promise<O.Option<string>> => {
        const bytesRes: E.Either<AppError, ArrayBuffer> = await readBookBytes(
            libraryId,
            bookId,
        )();

        if (E.isLeft(bytesRes)) {
            return O.none;
        }

        const pdfjsLib: PdfJsModule = await loadPdfJs();

        const loadingTask: PDFDocumentLoadingTask = pdfjsLib.getDocument({
            data: new Uint8Array(bytesRes.right),
        });

        try {
            const doc: PDFDocumentProxy = await loadingTask.promise;
            const page: PDFPageProxy = await doc.getPage(1);
            const viewport: ReturnType<PDFPageProxy["getViewport"]> =
                page.getViewport({ scale: 0.75 });
            const canvas: HTMLCanvasElement = document.createElement("canvas");
            canvas.width = viewport.width;
            canvas.height = viewport.height;
            const ctx: CanvasRenderingContext2D | null =
                canvas.getContext("2d");
            if (!ctx) {
                return O.none;
            }

            await page.render({ canvasContext: ctx, viewport, canvas }).promise;
            const blob: Blob | null = await new Promise<Blob | null>(
                (resolve: (value: Blob | null) => void): void => {
                    canvas.toBlob(resolve, "image/jpeg", 0.85);
                },
            );
            if (!blob) {
                return O.none;
            }

            const jpgBuffer: ArrayBuffer = await blob.arrayBuffer();
            const jpgBytes: Uint8Array<ArrayBuffer> = new Uint8Array(jpgBuffer);
            const saved: E.Either<AppError, string> = await saveBookCover(
                libraryId,
                bookId,
                jpgBytes,
            )();
            return E.isRight(saved) ? O.some(saved.right) : O.none;
        } finally {
            await loadingTask.destroy();
        }
    };

    const handleSubmit: (e: SubmitEvent) => Promise<void> = async (
        e: SubmitEvent,
    ): Promise<void> => {
        e.preventDefault();
        formError = null;

        if (!filePath) {
            formError = "Select a PDF, EPUB, or MOBI file first.";
            return;
        }
        if (!title.trim()) {
            formError = "Title is required.";
            return;
        }

        const payload: AddBookPayload = {
            file_path:         filePath,
            cover_source_path: coverPath,
            title:             title.trim(),
            authors,
            contributors,
            genres:            selectedGenres,
            language:          language.trim() || "en",
            year:              parseOptionalInt(yearStr),
            pages:             parseOptionalInt(pagesStr),
            book_type:         resolveBookType(),
            academic_meta:     buildAcademicMeta({
                pub_kind:      pubKind,
                institution,
                department,
                degree,
                doi,
                arxiv_id:      arxivId,
                journal,
                conference,
                book_title:    bookTitle,
                volume,
                issue,
                month,
                edition,
                publisher,
                location,
                isbn,
                issn,
                url,
                pages_range:   pagesRange,
                accessed_date: accessedDate,
            }),
        };

        isSubmitting = true;
        const res: E.Either<AppError, Book> = await addBook(
            targetLibraryId,
            payload,
        )();

        if (E.isLeft(res)) {
            isSubmitting = false;
            formError = res.left.message;
            return;
        }

        let created: Book = res.right;
        if (O.isNone(coverPath) && created.file_type === "pdf") {
            const coverFile: O.Option<string> = await generateFirstPageCover(
                created.library_id,
                created.id,
            );
            if (O.isSome(coverFile)) {
                created = { ...created, cover_file: coverFile };
            }
        }

        isSubmitting = false;
        onAdded(created);
    };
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
    aria-label="Add book"
>
    <form
        class="modal-box"
        onsubmit={handleSubmit}
    >
        <header class="modal-header">
            <h2>Add Book / Paper</h2>
            <button
                type="button"
                class="tui-btn ghost"
                onclick={onClose}
            >
                <span>Close</span>
                <kbd class="kbd">Esc</kbd>
            </button>
        </header>

        {#if formError}
            <div class="error-banner">Error: {formError}</div>
        {/if}

        <div class="field-row">
            <button
                type="button"
                class="tui-btn accent"
                onclick={(): void => {
                    void pickBookFile();
                }}
            >
                Choose File
            </button>
            <span class="file-label">
                {filePath || "No file selected (.pdf, .epub, .mobi)"}
            </span>
            {#if isExtracting}
                <span class="muted">scanning file...</span>
            {/if}
        </div>

        {#if libraryOptions.length > 1}
            <div class="field">
                <span>Target Library</span>
                <TuiSelect
                    ariaLabel="Target library"
                    value={targetLibraryId}
                    options={libraryOptions}
                    onChange={(next: string): void => {
                        targetLibraryId = next;
                    }}
                />
            </div>
        {/if}

        <label class="field">
            <span>Title *</span>
            <input
                class="tui-input"
                required
                bind:value={title}
            />
        </label>

        <div class="field">
            <span>Authors (ordered — used for ID hash)</span>
            <AuthorListInput
                {authors}
                {selectedGenres}
                {library}
                onChange={(next: readonly string[]): void => {
                    authors = next;
                }}
            />
        </div>

        <div class="grid-3">
            <div class="field">
                <span>Type</span>
                <TuiSelect
                    ariaLabel="Book type"
                    value={bookTypeChoice}
                    options={bookTypeOptions}
                    onChange={(next: string): void => {
                        bookTypeChoice = next;
                    }}
                />
            </div>

            <label class="field">
                <span>Language</span>
                <input
                    class="tui-input"
                    placeholder="en"
                    bind:value={language}
                />
            </label>

            <label class="field">
                <span>Year</span>
                <input
                    class="tui-input"
                    type="text"
                    inputmode="numeric"
                    placeholder="2024"
                    bind:value={yearStr}
                />
            </label>
        </div>

        {#if bookTypeChoice === "__custom__"}
            <label class="field">
                <span>Custom Type Name</span>
                <input
                    class="tui-input"
                    placeholder="e.g. thesis, zine, manual"
                    bind:value={customTypeDraft}
                />
            </label>
        {/if}

        <div class="grid-2">
            <label class="field">
                <span>Pages</span>
                <input
                    class="tui-input"
                    type="text"
                    inputmode="numeric"
                    placeholder="auto-detected"
                    bind:value={pagesStr}
                />
            </label>

            <div class="field">
                <span>Cover Image</span>
                <div class="inline-row">
                    <button
                        type="button"
                        class="tui-btn"
                        onclick={(): void => {
                            void pickCoverFile();
                        }}
                    >
                        Pick Cover
                    </button>
                    {#if O.isSome(coverPath)}
                        <span class="file-label">{coverPath.value}</span>
                        <button
                            type="button"
                            class="tui-btn danger"
                            onclick={(): void => {
                                coverPath = O.none;
                            }}
                        >
                            Remove
                        </button>
                    {:else}
                        <span class="muted">auto (page 1 for PDFs)</span>
                    {/if}
                </div>
            </div>
        </div>

        <div class="field">
            <span>Genres</span>
            {#if availableGenres.length > 0}
                <div class="chip-wrap">
                    {#each availableGenres as g (g)}
                        <button
                            type="button"
                            class="chip"
                            class:selected={selectedGenres.includes(g)}
                            onclick={(): void => toggleGenre(g)}
                        >
                            {g}
                        </button>
                    {/each}
                </div>
            {/if}
            <div class="inline-row">
                <input
                    class="tui-input grow-input"
                    placeholder="Add genre..."
                    bind:value={newGenreDraft}
                    onkeydown={(e: KeyboardEvent): void => {
                        if (e.key === "Enter") {
                            e.preventDefault();
                            addCustomGenre();
                        }
                    }}
                />
                <button
                    type="button"
                    class="tui-btn"
                    onclick={addCustomGenre}
                >
                    Add Genre
                </button>
            </div>
        </div>

        <fieldset class="meta-fieldset">
            <legend>Citation / Publication Metadata (optional)</legend>

            <div class="fieldset-head">
                <div class="field kind-field">
                    <span>Publication Kind</span>
                    <TuiSelect
                        ariaLabel="Publication kind"
                        value={pubKind}
                        options={publicationKindOptions}
                        onChange={(next: string): void => {
                            pubKind = next;
                        }}
                    />
                </div>
                {#if !showFullCitationFields}
                    <button
                        type="button"
                        class="tui-btn ghost"
                        onclick={(): void => {
                            showAllCitationFields = true;
                        }}
                    >
                        + Paper / Academic Fields
                    </button>
                {:else if bookTypeChoice === "book" && (pubKind === "" || pubKind === "book")}
                    <button
                        type="button"
                        class="tui-btn ghost"
                        onclick={(): void => {
                            showAllCitationFields = false;
                        }}
                    >
                        Hide Extra Fields
                    </button>
                {/if}
            </div>

            <div class="grid-2">
                <input
                    class="tui-input"
                    placeholder="Publisher"
                    bind:value={publisher}
                />
                <input
                    class="tui-input"
                    placeholder="Location (City, Country)"
                    bind:value={location}
                />
                <input
                    class="tui-input"
                    placeholder="Edition (e.g. 2nd)"
                    bind:value={edition}
                />
                <input
                    class="tui-input"
                    placeholder="Month (e.g. Oct.)"
                    bind:value={month}
                />
                <input
                    class="tui-input"
                    placeholder="DOI (e.g. 10.1145/...)"
                    bind:value={doi}
                />
                <input
                    class="tui-input"
                    placeholder="ISBN"
                    bind:value={isbn}
                />

                {#if showFullCitationFields}
                    <input
                        class="tui-input"
                        placeholder="Journal / Periodical"
                        bind:value={journal}
                    />
                    <input
                        class="tui-input"
                        placeholder="Conference / Proceedings"
                        bind:value={conference}
                    />
                    <input
                        class="tui-input"
                        placeholder="Parent Book Title (for chapters)"
                        bind:value={bookTitle}
                    />
                    <input
                        class="tui-input"
                        placeholder="Institution / University"
                        bind:value={institution}
                    />
                    <input
                        class="tui-input"
                        placeholder="Department (for theses)"
                        bind:value={department}
                    />
                    <input
                        class="tui-input"
                        placeholder="Degree (e.g. Ph.D. dissertation)"
                        bind:value={degree}
                    />
                    <input
                        class="tui-input"
                        placeholder="Volume"
                        bind:value={volume}
                    />
                    <input
                        class="tui-input"
                        placeholder="Issue / Number"
                        bind:value={issue}
                    />
                    <input
                        class="tui-input"
                        placeholder="Pages range (e.g. 12-28)"
                        bind:value={pagesRange}
                    />
                    <input
                        class="tui-input"
                        placeholder="arXiv ID (e.g. 2301.00001)"
                        bind:value={arxivId}
                    />
                    <input
                        class="tui-input"
                        placeholder="ISSN"
                        bind:value={issn}
                    />
                {/if}

                <input
                    class="tui-input"
                    placeholder="Accessed date (e.g. Dec. 12, 2026)"
                    bind:value={accessedDate}
                />
            </div>

            <input
                class="tui-input"
                placeholder="URL"
                bind:value={url}
            />
        </fieldset>

        <fieldset class="meta-fieldset">
            <legend>Contributors (editors, illustrators, translators)</legend>
            {#each contributors as c, idx (idx)}
                <div class="inline-row">
                    <span>{c.name} ({c.role})</span>
                    <button
                        type="button"
                        class="tui-btn danger"
                        onclick={(): void => removeContributor(idx)}
                    >
                        Remove
                    </button>
                </div>
            {/each}
            <div class="inline-row">
                <input
                    class="tui-input grow-input"
                    placeholder="Contributor name..."
                    bind:value={contribName}
                    onkeydown={(e: KeyboardEvent): void => {
                        if (e.key === "Enter") {
                            e.preventDefault();
                            addContributor();
                        }
                    }}
                />
                <TuiSelect
                    ariaLabel="Contributor role"
                    value={contribRole}
                    options={contributorRoleOptions}
                    openUp={true}
                    onChange={(next: string): void => {
                        contribRole = next as ContributorRole;
                    }}
                />
                <button
                    type="button"
                    class="tui-btn"
                    onclick={addContributor}
                >
                    Add
                </button>
            </div>
        </fieldset>

        <footer class="modal-actions">
            <button
                type="button"
                class="tui-btn"
                onclick={onClose}
            >
                Cancel
            </button>
            <button
                type="submit"
                class="tui-btn accent"
                disabled={isSubmitting}
            >
                {isSubmitting ? "Saving..." : "Save Book"}
            </button>
        </footer>
    </form>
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
        width: min(720px, 100%);
        max-height: 90vh;
        overflow-y: auto;
        background: var(--bg);
        border: 1px solid var(--border-strong, var(--border));
        border-radius: 4px;
        padding: 1.25rem;
        display: flex;
        flex-direction: column;
        gap: 0.9rem;
        box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5);
    }
    .modal-header,
    .modal-actions {
        display: flex;
        justify-content: space-between;
        align-items: center;
    }
    .modal-header {
        padding-bottom: 0.65rem;
        border-bottom: 1px solid var(--border);
    }
    .modal-actions {
        padding-top: 0.65rem;
        border-top: 1px solid var(--border);
    }
    h2 {
        margin: 0;
        font-size: 1rem;
        font-weight: 600;
        color: var(--fg);
    }
    .field {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
        font-size: 0.84rem;
        color: var(--fg-muted);
    }
    .fieldset-head {
        display: flex;
        flex-wrap: wrap;
        justify-content: space-between;
        align-items: flex-end;
        gap: 0.5rem;
    }
    .kind-field {
        flex: 1;
        min-width: 14rem;
    }
    .field-row,
    .inline-row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
    }
    .grow-input {
        flex: 1;
        min-width: 10rem;
    }
    .grid-2 {
        display: grid;
        grid-template-columns: repeat(2, minmax(0, 1fr));
        gap: 0.65rem;
    }
    .grid-3 {
        display: grid;
        grid-template-columns: repeat(3, minmax(0, 1fr));
        gap: 0.65rem;
    }
    .file-label {
        color: var(--info);
        font-size: 0.84rem;
        word-break: break-all;
    }
    .muted {
        color: var(--fg-muted);
        font-size: 0.82rem;
    }
    .chip-wrap {
        display: flex;
        flex-wrap: wrap;
        gap: 0.35rem;
    }
    .chip {
        background: var(--bg-alt);
        color: var(--fg-muted);
        border: 1px solid var(--border);
        border-radius: 3px;
        padding: 0.2rem 0.55rem;
        font-family: inherit;
        font-size: 0.82rem;
        cursor: pointer;
    }
    .chip:hover {
        color: var(--fg);
        border-color: var(--border-strong, var(--border));
    }
    .chip.selected {
        border-color: var(--accent);
        color: var(--accent);
        background: color-mix(in srgb, var(--accent) 10%, var(--bg-alt));
    }
    .meta-fieldset {
        border: 1px solid var(--border);
        border-radius: 3px;
        padding: 0.75rem;
        display: flex;
        flex-direction: column;
        gap: 0.55rem;
    }
    legend {
        color: var(--fg-muted);
        padding: 0 0.35rem;
        font-size: 0.82rem;
    }
    .error-banner {
        background: color-mix(in srgb, var(--danger) 14%, var(--bg-alt));
        border: 1px solid color-mix(in srgb, var(--danger) 55%, var(--border));
        border-radius: 3px;
        color: var(--danger);
        padding: 0.45rem 0.75rem;
        font-size: 0.86rem;
    }
</style>
