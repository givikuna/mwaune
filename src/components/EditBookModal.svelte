<script lang="ts">
    import { open } from "@tauri-apps/plugin-dialog";
    import * as E from "fp-ts/Either";
    import * as O from "fp-ts/Option";
    import { updateBook } from "../lib/api";
    import {
        buildAcademicMeta,
        collectGenres,
        formatBookType,
        parseOptionalInt,
    } from "../lib/utils";
    import AuthorListInput from "./AuthorListInput.svelte";
    import TuiSelect, { type SelectOption } from "./TuiSelect.svelte";
    import {
        ALL_PUBLICATION_KINDS,
        type AcademicMetadata,
        type AppError,
        type Book,
        type BookType,
        type Config,
        type Contributor,
        type ContributorRole,
        type PublicationKind,
        type UpdateBookPayload,
    } from "../lib/types";

    interface Props {
        readonly book:    Book;
        readonly library: readonly Book[];
        readonly config:  O.Option<Config>;
        readonly onSaved: (book: Book) => void;
        readonly onClose: () => void;
    }

    let { book, library, config, onSaved, onClose }: Props = $props();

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

    const optText: (v: O.Option<string>) => string = (
        v: O.Option<string>,
    ): string => (O.isSome(v) ? v.value : "");

    const optPubKind: (v: O.Option<PublicationKind>) => string = (
        v: O.Option<PublicationKind>,
    ): string => (O.isSome(v) ? v.value : "");

    const initialMeta: AcademicMetadata | null = $derived(
        O.isSome(book.academic_meta) ? book.academic_meta.value : null,
    );

    const initialTypeStr: string = $derived(formatBookType(book.book_type));
    const isBuiltInType: boolean = $derived(
        initialTypeStr === "book"
            || initialTypeStr === "paper"
            || initialTypeStr === "academic-paper",
    );

    let title: string = $derived(book.title);
    let authors: readonly string[] = $derived([...book.authors]);
    let contributors: readonly Contributor[] = $derived([...book.contributors]);
    let selectedGenres: readonly string[] = $derived([...book.genres]);
    let newGenreDraft: string = $state<string>("");
    let language: string = $derived(book.language);
    let yearStr: string = $derived(
        O.isSome(book.year) ? String(book.year.value) : "",
    );
    let pagesStr: string = $derived(
        O.isSome(book.pages) ? String(book.pages.value) : "",
    );
    let bookTypeChoice: string = $derived(
        isBuiltInType || customTypes.includes(initialTypeStr)
            ? initialTypeStr
            : "__custom__",
    );
    let customTypeDraft: string = $derived(
        isBuiltInType || customTypes.includes(initialTypeStr)
            ? ""
            : initialTypeStr,
    );
    let read: boolean = $derived(book.read);

    // O.none = keep existing cover; O.some(O.none) = remove cover; O.some(O.some(path)) = replace cover
    let coverPatch: O.Option<O.Option<string>> = $state<
        O.Option<O.Option<string>>
    >(O.none);

    let contribName: string = $state<string>("");
    let contribRole: ContributorRole = $state<ContributorRole>("editor");

    let pubKind: string = $derived(
        initialMeta ? optPubKind(initialMeta.pub_kind) : "",
    );
    let institution: string = $derived(
        initialMeta ? optText(initialMeta.institution) : "",
    );
    let department: string = $derived(
        initialMeta ? optText(initialMeta.department) : "",
    );
    let degree: string = $derived(
        initialMeta ? optText(initialMeta.degree) : "",
    );
    let doi: string = $derived(initialMeta ? optText(initialMeta.doi) : "");
    let arxivId: string = $derived(
        initialMeta ? optText(initialMeta.arxiv_id) : "",
    );
    let journal: string = $derived(
        initialMeta ? optText(initialMeta.journal) : "",
    );
    let conference: string = $derived(
        initialMeta ? optText(initialMeta.conference) : "",
    );
    let bookTitle: string = $derived(
        initialMeta ? optText(initialMeta.book_title) : "",
    );
    let volume: string = $derived(
        initialMeta ? optText(initialMeta.volume) : "",
    );
    let issue: string = $derived(initialMeta ? optText(initialMeta.issue) : "");
    let month: string = $derived(initialMeta ? optText(initialMeta.month) : "");
    let edition: string = $derived(
        initialMeta ? optText(initialMeta.edition) : "",
    );
    let publisher: string = $derived(
        initialMeta ? optText(initialMeta.publisher) : "",
    );
    let location: string = $derived(
        initialMeta ? optText(initialMeta.location) : "",
    );
    let isbn: string = $derived(initialMeta ? optText(initialMeta.isbn) : "");
    let issn: string = $derived(initialMeta ? optText(initialMeta.issn) : "");
    let url: string = $derived(initialMeta ? optText(initialMeta.url) : "");
    let pagesRange: string = $derived(
        initialMeta ? optText(initialMeta.pages_range) : "",
    );
    let accessedDate: string = $derived(
        initialMeta ? optText(initialMeta.accessed_date) : "",
    );

    let showAllCitationFields: boolean = $state<boolean>(false);
    let isSubmitting: boolean = $state<boolean>(false);
    let formError: string | null = $state<string | null>(null);

    const hasAcademicOnlyFields: boolean = $derived(
        Boolean(
            institution
            || department
            || degree
            || arxivId
            || journal
            || conference
            || bookTitle
            || volume
            || issue
            || issn
            || pagesRange,
        ),
    );

    const showFullCitationFields: boolean = $derived(
        showAllCitationFields
            || hasAcademicOnlyFields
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

    const pickCoverFile: () => Promise<void> = async (): Promise<void> => {
        const selected: string | string[] | null = await open({
            multiple: false,
            filters:  [
                { name: "Images", extensions: ["jpg", "jpeg", "png", "webp"] },
            ],
        });
        if (typeof selected === "string") {
            coverPatch = O.some(O.some(selected));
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

    const handleSubmit: (e: SubmitEvent) => Promise<void> = async (
        e: SubmitEvent,
    ): Promise<void> => {
        e.preventDefault();
        formError = null;

        if (!title.trim()) {
            formError = "Title is required.";
            return;
        }

        const payload: UpdateBookPayload = {
            title:         O.some(title.trim()),
            authors:       O.some(authors),
            contributors:  O.some(contributors),
            genres:        O.some(selectedGenres),
            language:      O.some(language.trim() || "en"),
            year:          O.some(parseOptionalInt(yearStr)),
            pages:         O.some(parseOptionalInt(pagesStr)),
            book_type:     O.some(resolveBookType()),
            academic_meta: O.some(
                buildAcademicMeta({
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
            ),
            cover_source_path: coverPatch,
            read:              O.some(read),
            progress:          O.none,
        };

        isSubmitting = true;
        const res: E.Either<AppError, Book> = await updateBook(
            book.id,
            payload,
        )();
        isSubmitting = false;

        if (E.isLeft(res)) {
            formError = res.left.message;
            return;
        }

        onSaved(res.right);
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
    aria-label="Edit book metadata"
>
    <form
        class="modal-box"
        onsubmit={handleSubmit}
    >
        <header class="modal-header">
            <h2>Edit: {book.title}</h2>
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

        <label class="field">
            <span>Title *</span>
            <input
                class="tui-input"
                required
                bind:value={title}
            />
        </label>

        <div class="field">
            <span>Authors</span>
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
                    bind:value={language}
                />
            </label>

            <label class="field">
                <span>Year</span>
                <input
                    class="tui-input"
                    type="text"
                    inputmode="numeric"
                    placeholder="optional"
                    bind:value={yearStr}
                />
            </label>
        </div>

        {#if bookTypeChoice === "__custom__"}
            <label class="field">
                <span>Custom Type Name</span>
                <input
                    class="tui-input"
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
                        onclick={(): void => {
                            void pickCoverFile();
                        }}
                    >
                        Replace Cover
                    </button>
                    <button
                        type="button"
                        class="tui-btn danger"
                        onclick={(): void => {
                            coverPatch = O.some(O.none);
                        }}
                    >
                        Remove
                    </button>
                    <span class="muted">
                        {#if O.isNone(coverPatch)}
                            {O.isSome(book.cover_file)
                                ? book.cover_file.value
                                : "none"}
                        {:else if O.isNone(coverPatch.value)}
                            will remove
                        {:else}
                            {coverPatch.value.value}
                        {/if}
                    </span>
                </div>
            </div>
        </div>

        <label class="inline-row checkbox-row">
            <input
                type="checkbox"
                bind:checked={read}
            />
            <span>Mark as read</span>
        </label>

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
                {:else if !hasAcademicOnlyFields && bookTypeChoice === "book" && (pubKind === "" || pubKind === "book")}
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
            <legend>Contributors</legend>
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
                {isSubmitting ? "Saving..." : "Save Changes"}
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
    .inline-row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
    }
    .checkbox-row {
        font-size: 0.86rem;
        color: var(--fg);
        cursor: pointer;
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
    .muted {
        color: var(--fg-muted);
        font-size: 0.82rem;
        word-break: break-all;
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
