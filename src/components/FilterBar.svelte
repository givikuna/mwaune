<script lang="ts">
    import * as O from "fp-ts/Option";
    import { pipe } from "fp-ts/function";
    import {
        collectAuthors,
        collectBookTypes,
        collectGenres,
        collectLanguages,
        formatBookType,
        parseOptionalInt,
    } from "../lib/utils";
    import { emptyFilters } from "../lib/stores";
    import TuiSelect, { type SelectOption } from "./TuiSelect.svelte";
    import type {
        Book,
        BookType,
        FileType,
        FilterOptions,
        ReadStatus,
    } from "../lib/types";

    interface Props {
        readonly library:      readonly Book[];
        readonly customGenres: readonly string[];
        readonly customTypes:  readonly string[];
        readonly filters:      FilterOptions;
        readonly onChange:     (next: FilterOptions) => void;
    }

    let { library, customGenres, customTypes, filters, onChange }: Props =
        $props();

    const authors: readonly string[] = $derived(collectAuthors(library));
    const genres: readonly string[] = $derived(
        collectGenres(library, customGenres),
    );
    const languages: readonly string[] = $derived(collectLanguages(library));
    const bookTypes: readonly BookType[] = $derived(
        collectBookTypes(library, customTypes),
    );

    const authorOptions: readonly SelectOption[] = $derived([
        { value: "", label: "Author: All" },
        ...authors.map((a: string): SelectOption => ({ value: a, label: a })),
    ]);

    const genreOptions: readonly SelectOption[] = $derived([
        { value: "", label: "Genre: All" },
        ...genres.map((g: string): SelectOption => ({ value: g, label: g })),
    ]);

    const langOptions: readonly SelectOption[] = $derived([
        { value: "", label: "Lang: All" },
        ...languages.map((l: string): SelectOption => ({ value: l, label: l })),
    ]);

    const typeOptions: readonly SelectOption[] = $derived([
        { value: "", label: "Type: All" },
        ...bookTypes.map((bt: BookType): SelectOption => {
            const label: string = formatBookType(bt);
            return { value: label, label };
        }),
    ]);

    const formatOptions: readonly SelectOption[] = [
        { value: "", label: "Fmt: All" },
        { value: "pdf", label: "pdf" },
        { value: "epub", label: "epub" },
        { value: "mobi", label: "mobi" },
    ];

    let minYear: string = $state<string>("");
    let maxYear: string = $state<string>("");
    let minPages: string = $state<string>("");
    let maxPages: string = $state<string>("");

    const statuses: readonly {
        readonly label: string;
        readonly value: O.Option<ReadStatus>;
    }[] = [
        { label: "All", value: O.none },
        { label: "Reading", value: O.some("in-progress") },
        { label: "Unread", value: O.some("unread") },
        { label: "Read", value: O.some("read") },
    ];

    const isStatusActive: (target: O.Option<ReadStatus>) => boolean = (
        target: O.Option<ReadStatus>,
    ): boolean =>
        O.isNone(target)
            ? O.isNone(filters.read_status)
            : O.isSome(filters.read_status)
              && filters.read_status.value === target.value;

    const toRange: (
        minRaw: string,
        maxRaw: string,
    ) => O.Option<readonly [number, number]> = (
        minRaw: string,
        maxRaw: string,
    ): O.Option<readonly [number, number]> => {
        const lo: O.Option<number> = parseOptionalInt(minRaw);
        const hi: O.Option<number> = parseOptionalInt(maxRaw);
        if (O.isNone(lo) && O.isNone(hi)) {
            return O.none;
        }
        const min: number = O.getOrElse((): number => Number.MIN_SAFE_INTEGER)(
            lo,
        );
        const max: number = O.getOrElse((): number => Number.MAX_SAFE_INTEGER)(
            hi,
        );
        return O.some([min, max] as const);
    };

    const updateYearRange: () => void = (): void => {
        onChange({ ...filters, year_range: toRange(minYear, maxYear) });
    };

    const updatePageRange: () => void = (): void => {
        onChange({ ...filters, page_range: toRange(minPages, maxPages) });
    };

    const selectedAuthor: string = $derived(
        O.getOrElse((): string => "")(filters.author),
    );
    const selectedGenre: string = $derived(
        O.getOrElse((): string => "")(filters.genre),
    );
    const selectedLang: string = $derived(
        O.getOrElse((): string => "")(filters.language),
    );
    const selectedFormat: string = $derived(
        O.getOrElse((): string => "")(filters.file_type),
    );
    const selectedTypeKey: string = $derived(
        pipe(
            filters.book_type,
            O.fold(
                (): string => "",
                (t: BookType): string => formatBookType(t),
            ),
        ),
    );

    const handleTypeSelect: (raw: string) => void = (raw: string): void => {
        const match: BookType | undefined = bookTypes.find(
            (t: BookType): boolean => formatBookType(t) === raw,
        );
        onChange({
            ...filters,
            book_type: match ? O.some<BookType>(match) : O.none,
        });
    };

    const resetAll: () => void = (): void => {
        minYear = "";
        maxYear = "";
        minPages = "";
        maxPages = "";
        onChange({ ...emptyFilters, query: filters.query });
    };

    const hasActiveFilters: boolean = $derived(
        O.isSome(filters.author)
            || O.isSome(filters.genre)
            || O.isSome(filters.language)
            || O.isSome(filters.book_type)
            || O.isSome(filters.file_type)
            || O.isSome(filters.read_status)
            || O.isSome(filters.year_range)
            || O.isSome(filters.page_range),
    );
</script>

<section
    class="filter-bar"
    aria-label="Library filters"
>
    <div
        class="segmented"
        role="group"
        aria-label="Read status"
    >
        {#each statuses as s (s.label)}
            <button
                type="button"
                class="seg-btn"
                class:active={isStatusActive(s.value)}
                onclick={(): void =>
                    onChange({ ...filters, read_status: s.value })}
            >
                {s.label}
            </button>
        {/each}
    </div>

    <div class="select-group">
        <TuiSelect
            ariaLabel="Filter by author"
            value={selectedAuthor}
            options={authorOptions}
            onChange={(val: string): void =>
                onChange({
                    ...filters,
                    author: val ? O.some(val) : O.none,
                })}
        />

        <TuiSelect
            ariaLabel="Filter by genre"
            value={selectedGenre}
            options={genreOptions}
            onChange={(val: string): void =>
                onChange({
                    ...filters,
                    genre: val ? O.some(val) : O.none,
                })}
        />

        <TuiSelect
            ariaLabel="Filter by language"
            value={selectedLang}
            options={langOptions}
            onChange={(val: string): void =>
                onChange({
                    ...filters,
                    language: val ? O.some(val) : O.none,
                })}
        />

        <TuiSelect
            ariaLabel="Filter by type"
            value={selectedTypeKey}
            options={typeOptions}
            onChange={handleTypeSelect}
        />

        <TuiSelect
            ariaLabel="Filter by format"
            value={selectedFormat}
            options={formatOptions}
            onChange={(val: string): void =>
                onChange({
                    ...filters,
                    file_type: val ? O.some(val as FileType) : O.none,
                })}
        />
    </div>

    <div class="range-group">
        <div class="range-pair">
            <span class="range-label">Year</span>
            <input
                class="tui-input range-num"
                type="text"
                inputmode="numeric"
                aria-label="Minimum year"
                placeholder="min"
                bind:value={minYear}
                oninput={updateYearRange}
            />
            <span class="dash">–</span>
            <input
                class="tui-input range-num"
                type="text"
                inputmode="numeric"
                aria-label="Maximum year"
                placeholder="max"
                bind:value={maxYear}
                oninput={updateYearRange}
            />
        </div>

        <div class="range-pair">
            <span class="range-label">Pages</span>
            <input
                class="tui-input range-num"
                type="text"
                inputmode="numeric"
                aria-label="Minimum pages"
                placeholder="min"
                bind:value={minPages}
                oninput={updatePageRange}
            />
            <span class="dash">–</span>
            <input
                class="tui-input range-num"
                type="text"
                inputmode="numeric"
                aria-label="Maximum pages"
                placeholder="max"
                bind:value={maxPages}
                oninput={updatePageRange}
            />
        </div>

        {#if hasActiveFilters}
            <button
                type="button"
                class="tui-btn danger"
                onclick={resetAll}
            >
                Clear
            </button>
        {/if}
    </div>
</section>

<style>
    .filter-bar {
        display: flex;
        flex-wrap: wrap;
        gap: 0.65rem 1rem;
        align-items: center;
        padding: 0.75rem 0;
        border-bottom: 1px solid var(--border);
        margin-bottom: 1rem;
    }
    .segmented {
        display: inline-flex;
        background: var(--bg-alt);
        border: 1px solid var(--border);
        border-radius: 3px;
        padding: 2px;
        gap: 2px;
    }
    .seg-btn {
        background: transparent;
        border: 1px solid transparent;
        border-radius: 2px;
        color: var(--fg-muted);
        font-family: inherit;
        font-size: 0.84rem;
        padding: 0.24rem 0.6rem;
        cursor: pointer;
        transition:
            color 120ms ease,
            background-color 120ms ease;
    }
    .seg-btn:hover {
        color: var(--fg);
    }
    .seg-btn.active {
        background: var(--bg-elev);
        color: var(--accent);
        border-color: var(--border);
    }
    .select-group,
    .range-group,
    .range-pair {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.45rem;
    }
    .range-pair {
        gap: 0.35rem;
    }
    .range-label {
        color: var(--fg-muted);
        font-size: 0.82rem;
    }
    .dash {
        color: var(--fg-muted);
    }
    .range-num {
        width: 4.1rem;
        text-align: center;
        padding-left: 0.35rem;
        padding-right: 0.35rem;
    }
</style>
