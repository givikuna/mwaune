<script lang="ts">
    import { open } from "@tauri-apps/plugin-dialog";
    import * as pdfjsLib from "pdfjs-dist";
    import * as E from "fp-ts/Either";
    import * as O from "fp-ts/Option";
    import {
        addBook,
        previewMetadata,
        readBookBytes,
        saveBookCover,
    } from "../lib/api";
    import {
        buildAcademicMeta,
        collectGenres,
        parseOptionalInt,
    } from "../lib/utils";
    import AuthorListInput from "./AuthorListInput.svelte";
    import type {
        AddBookPayload,
        Book,
        BookType,
        Config,
        Contributor,
        ContributorRole,
    } from "../lib/types";

    pdfjsLib.GlobalWorkerOptions.workerSrc = new URL(
        "pdfjs-dist/build/pdf.worker.min.mjs",
        import.meta.url,
    ).toString();

    interface Props {
        library: readonly Book[];
        config:  O.Option<Config>;
        onAdded: (book: Book) => void;
        onClose: () => void;
    }

    let { library, config, onAdded, onClose }: Props = $props();

    const customGenres = $derived(
        O.isSome(config) ? config.value.custom_genres : [],
    );
    const customTypes = $derived(
        O.isSome(config) ? config.value.custom_types : [],
    );
    const availableGenres = $derived(collectGenres(library, customGenres));

    let filePath = $state("");
    let coverPath = $state<O.Option<string>>(O.none);
    let title = $state("");
    let authors = $state<readonly string[]>([]);
    let selectedGenres = $state<readonly string[]>([]);
    let newGenreDraft = $state("");
    let language = $state("en");
    let yearStr = $state("");
    let pagesStr = $state("");
    let bookTypeChoice = $state("book");
    let customTypeDraft = $state("");

    let contributors = $state<readonly Contributor[]>([]);
    let contribName = $state("");
    let contribRole = $state<ContributorRole>("editor");

    let institution = $state("");
    let doi = $state("");
    let journal = $state("");
    let volume = $state("");
    let issue = $state("");
    let publisher = $state("");
    let isbn = $state("");
    let url = $state("");
    let pagesRange = $state("");

    let isExtracting = $state(false);
    let isSubmitting = $state(false);
    let formError = $state<string | null>(null);

    const resolveBookType = (): BookType => {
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

    const pickBookFile = async (): Promise<void> => {
        formError = null;
        const selected = await open({
            multiple: false,
            filters:  [{ name: "Books", extensions: ["pdf", "epub", "mobi"] }],
        });
        if (typeof selected !== "string") return;

        filePath = selected;

        const stem =
            selected
                .split(/[/\\]/)
                .pop()
                ?.replace(/\.[^.]+$/, "") ?? "";
        if (!title.trim()) title = stem;

        isExtracting = true;
        const previewRes = await previewMetadata(selected)();
        isExtracting = false;

        if (E.isRight(previewRes) && O.isSome(previewRes.right)) {
            const meta = previewRes.right.value;
            if (O.isSome(meta.title)) title = meta.title.value;
            if (meta.authors.length > 0) authors = meta.authors;
            if (O.isSome(meta.year)) yearStr = String(meta.year.value);
            if (O.isSome(meta.pages)) pagesStr = String(meta.pages.value);
        }
    };

    const pickCoverFile = async (): Promise<void> => {
        const selected = await open({
            multiple: false,
            filters:  [
                { name: "Images", extensions: ["jpg", "jpeg", "png", "webp"] },
            ],
        });
        if (typeof selected === "string") {
            coverPath = O.some(selected);
        }
    };

    const toggleGenre = (genre: string): void => {
        selectedGenres = selectedGenres.includes(genre)
            ? selectedGenres.filter((g) => g !== genre)
            : [...selectedGenres, genre];
    };

    const addCustomGenre = (): void => {
        const clean: string = newGenreDraft.trim();

        if (!clean) return;
        if (!selectedGenres.includes(clean)) {
            selectedGenres = [...selectedGenres, clean];
        }

        newGenreDraft = "";
    };

    const addContributor: () => void = (): void => {
        const clean: string = contribName.trim();

        if (!clean) return;

        contributors = [...contributors, { name: clean, role: contribRole }];
        contribName = "";
    };

    const removeContributor: (idx: number) => void = (idx: number): void => {
        contributors = contributors.filter(
            (_: Contributor, i: number): boolean => i !== idx,
        );
    };

    const generateFirstPageCover = async (
        bookId: string,
    ): Promise<O.Option<string>> => {
        const bytesRes = await readBookBytes(bookId)();
        if (E.isLeft(bytesRes)) return O.none;

        const loadingTask = pdfjsLib.getDocument({
            data: new Uint8Array(bytesRes.right),
        });

        try {
            const doc = await loadingTask.promise;
            const page = await doc.getPage(1);
            const viewport = page.getViewport({ scale: 0.75 });
            const canvas = document.createElement("canvas");
            canvas.width = viewport.width;
            canvas.height = viewport.height;
            const ctx = canvas.getContext("2d");
            if (!ctx) return O.none;

            await page.render({ canvasContext: ctx, viewport, canvas }).promise;
            const blob = await new Promise<Blob | null>((resolve) =>
                canvas.toBlob(resolve, "image/jpeg", 0.85),
            );
            if (!blob) return O.none;

            const jpgBytes = new Uint8Array(await blob.arrayBuffer());
            const saved = await saveBookCover(bookId, jpgBytes)();
            return E.isRight(saved) ? O.some(saved.right) : O.none;
        } finally {
            await loadingTask.destroy();
        }
    };

    const handleSubmit = async (e: SubmitEvent): Promise<void> => {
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
                institution,
                doi,
                journal,
                volume,
                issue,
                publisher,
                isbn,
                url,
                pages_range: pagesRange,
            }),
        };

        isSubmitting = true;
        const res = await addBook(payload)();

        if (E.isLeft(res)) {
            isSubmitting = false;
            formError = res.left.message;
            return;
        }

        let created = res.right;
        if (O.isNone(coverPath) && created.file_type === "pdf") {
            const coverFile = await generateFirstPageCover(created.id);
            if (O.isSome(coverFile)) {
                created = { ...created, cover_file: coverFile };
            }
        }

        isSubmitting = false;
        onAdded(created);
    };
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
    aria-label="Add book"
>
    <form
        class="modal-box"
        onsubmit={handleSubmit}
    >
        <header class="modal-header">
            <h2>+ Add Book / Paper</h2>
            <button
                type="button"
                class="tui-btn"
                onclick={onClose}
            >
                [Esc]
            </button>
        </header>

        {#if formError}
            <div class="error-banner">[ERROR]: {formError}</div>
        {/if}

        <div class="field-row">
            <button
                type="button"
                class="tui-btn accent"
                onclick={pickBookFile}
            >
                [choose file...]
            </button>
            <span class="file-label">
                {filePath || "No file selected (.pdf, .epub, .mobi)"}
            </span>
            {#if isExtracting}
                <span class="muted">extracting metadata...</span>
            {/if}
        </div>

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
                onChange={(next) => (authors = next)}
            />
        </div>

        <div class="grid-3">
            <label class="field">
                <span>Type</span>
                <select
                    class="tui-input"
                    bind:value={bookTypeChoice}
                >
                    <option value="book">book</option>
                    <option value="paper">paper</option>
                    <option value="academic-paper">academic-paper</option>
                    {#each customTypes as ct (ct)}
                        <option value={ct}>{ct}</option>
                    {/each}
                    <option value="__custom__">+ custom type...</option>
                </select>
            </label>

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
                    type="number"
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
                    type="number"
                    placeholder="optional"
                    bind:value={pagesStr}
                />
            </label>

            <div class="field">
                <span>Cover Image</span>
                <div class="inline-row">
                    <button
                        type="button"
                        class="tui-btn"
                        onclick={pickCoverFile}
                    >
                        [pick cover]
                    </button>
                    {#if O.isSome(coverPath)}
                        <span class="file-label">{coverPath.value}</span>
                        <button
                            type="button"
                            class="tui-btn danger"
                            onclick={() => (coverPath = O.none)}
                        >
                            [x]
                        </button>
                    {:else}
                        <span class="muted">auto (page 1 for PDFs)</span>
                    {/if}
                </div>
            </div>
        </div>

        <div class="field">
            <span>Genres</span>
            <div class="chip-wrap">
                {#each availableGenres as g (g)}
                    <button
                        type="button"
                        class="chip"
                        class:selected={selectedGenres.includes(g)}
                        onclick={() => toggleGenre(g)}
                    >
                        {selectedGenres.includes(g) ? `* ${g}` : g}
                    </button>
                {/each}
            </div>
            <div class="inline-row">
                <input
                    class="tui-input"
                    placeholder="Add genre..."
                    bind:value={newGenreDraft}
                    onkeydown={(e) => {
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
                    [+ genre]
                </button>
            </div>
        </div>

        {#if bookTypeChoice === "academic-paper" || bookTypeChoice === "paper"}
            <fieldset class="meta-fieldset">
                <legend>Academic / Citation Metadata (optional)</legend>
                <div class="grid-2">
                    <input
                        class="tui-input"
                        placeholder="Institution / University"
                        bind:value={institution}
                    />
                    <input
                        class="tui-input"
                        placeholder="Journal / Venue"
                        bind:value={journal}
                    />
                    <input
                        class="tui-input"
                        placeholder="DOI (e.g. 10.1145/...)"
                        bind:value={doi}
                    />
                    <input
                        class="tui-input"
                        placeholder="Publisher"
                        bind:value={publisher}
                    />
                    <input
                        class="tui-input"
                        placeholder="Volume"
                        bind:value={volume}
                    />
                    <input
                        class="tui-input"
                        placeholder="Issue"
                        bind:value={issue}
                    />
                    <input
                        class="tui-input"
                        placeholder="ISBN"
                        bind:value={isbn}
                    />
                    <input
                        class="tui-input"
                        placeholder="Pages range (e.g. 12-28)"
                        bind:value={pagesRange}
                    />
                </div>
                <input
                    class="tui-input"
                    placeholder="URL"
                    bind:value={url}
                />
            </fieldset>
        {/if}

        <fieldset class="meta-fieldset">
            <legend>Contributors (editors, illustrators, translators)</legend>
            {#each contributors as c, idx (idx)}
                <div class="inline-row">
                    <span>{c.name} ({c.role})</span>
                    <button
                        type="button"
                        class="tui-btn danger"
                        onclick={() => removeContributor(idx)}
                    >
                        [x]
                    </button>
                </div>
            {/each}
            <div class="inline-row">
                <input
                    class="tui-input"
                    placeholder="Contributor name..."
                    bind:value={contribName}
                    onkeydown={(e) => {
                        if (e.key === "Enter") {
                            e.preventDefault();
                            addContributor();
                        }
                    }}
                />
                <select
                    class="tui-input"
                    bind:value={contribRole}
                >
                    <option value="editor">editor</option>
                    <option value="illustrator">illustrator</option>
                    <option value="translator">translator</option>
                    <option value="contributor">contributor</option>
                </select>
                <button
                    type="button"
                    class="tui-btn"
                    onclick={addContributor}
                >
                    [+ add]
                </button>
            </div>
        </fieldset>

        <footer class="modal-actions">
            <button
                type="button"
                class="tui-btn"
                onclick={onClose}
            >
                [cancel]
            </button>
            <button
                type="submit"
                class="tui-btn accent"
                disabled={isSubmitting}
            >
                {isSubmitting ? "[saving...]" : "[save book]"}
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
        border: 1px solid var(--accent);
        padding: 1.25rem;
        display: flex;
        flex-direction: column;
        gap: 0.9rem;
    }
    .modal-header,
    .modal-actions {
        display: flex;
        justify-content: space-between;
        align-items: center;
    }
    h2 {
        margin: 0;
        font-size: 1.1rem;
        color: var(--accent);
    }
    .field {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
        font-size: 0.9rem;
    }
    .field-row,
    .inline-row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
    }
    .grid-2 {
        display: grid;
        grid-template-columns: repeat(2, minmax(0, 1fr));
        gap: 0.6rem;
    }
    .grid-3 {
        display: grid;
        grid-template-columns: repeat(3, minmax(0, 1fr));
        gap: 0.6rem;
    }
    .file-label {
        color: var(--info);
        font-size: 0.85rem;
        word-break: break-all;
    }
    .muted {
        color: var(--fg-muted);
        font-size: 0.85rem;
    }
    .chip-wrap {
        display: flex;
        flex-wrap: wrap;
        gap: 0.35rem;
    }
    .chip {
        background: var(--bg-elev);
        color: var(--fg);
        border: 1px solid var(--border);
        padding: 0.15rem 0.5rem;
        font-family: inherit;
        cursor: pointer;
    }
    .chip.selected {
        border-color: var(--accent);
        color: var(--accent);
    }
    .meta-fieldset {
        border: 1px solid var(--border);
        padding: 0.75rem;
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
    }
    legend {
        color: var(--fg-muted);
        padding: 0 0.35rem;
        font-size: 0.85rem;
    }
    .error-banner {
        background: var(--danger);
        color: var(--bg);
        padding: 0.45rem 0.75rem;
        font-weight: bold;
    }
</style>
