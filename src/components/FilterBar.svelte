<script lang="ts">
    import * as O from "fp-ts/Option";
    import { pipe } from "fp-ts/function";
    import {
        bookTypesEqual,
        collectBookTypes,
        collectGenres,
        collectLanguages,
        formatBookType,
        parseOptionalInt,
    } from "../lib/utils";
    import { emptyFilters } from "../lib/stores";
    import type {
        Book,
        BookType,
        FilterOptions,
        ReadStatus,
    } from "../lib/types";

    interface Props {
        library:      readonly Book[];
        customGenres: readonly string[];
        customTypes:  readonly string[];
        filters:      FilterOptions;
        onChange:     (next: FilterOptions) => void;
    }

    let { library, customGenres, customTypes, filters, onChange }: Props =
        $props();

    const genres = $derived(collectGenres(library, customGenres));
    const languages = $derived(collectLanguages(library));
    const bookTypes = $derived(collectBookTypes(library, customTypes));

    let minYear = $state("");
    let maxYear = $state("");
    let minPages = $state("");
    let maxPages = $state("");

    const statuses: readonly { label: string; value: O.Option<ReadStatus> }[] =
        [
            { label: "all", value: O.none },
            { label: "reading", value: O.some("in-progress") },
            { label: "unread", value: O.some("unread") },
            { label: "read", value: O.some("read") },
        ];

    const isStatusActive = (target: O.Option<ReadStatus>): boolean =>
        O.isNone(target)
            ? O.isNone(filters.read_status)
            : O.isSome(filters.read_status)
              && filters.read_status.value === target.value;

    const toRange = (
        minRaw: string,
        maxRaw: string,
    ): O.Option<readonly [number, number]> => {
        const lo = parseOptionalInt(minRaw);
        const hi = parseOptionalInt(maxRaw);
        if (O.isNone(lo) && O.isNone(hi)) return O.none;
        const min = O.getOrElse(() => Number.MIN_SAFE_INTEGER)(lo);
        const max = O.getOrElse(() => Number.MAX_SAFE_INTEGER)(hi);
        return O.some([min, max] as const);
    };

    const updateYearRange = (): void => {
        onChange({ ...filters, year_range: toRange(minYear, maxYear) });
    };

    const updatePageRange = (): void => {
        onChange({ ...filters, page_range: toRange(minPages, maxPages) });
    };

    const selectedGenre = $derived(O.getOrElse(() => "")(filters.genre));
    const selectedLang = $derived(O.getOrElse(() => "")(filters.language));
    const selectedTypeKey = $derived(
        pipe(
            filters.book_type,
            O.fold(
                () => "",
                (t) => formatBookType(t),
            ),
        ),
    );

    const handleTypeSelect = (raw: string): void => {
        const match = bookTypes.find((t) => formatBookType(t) === raw);
        onChange({
            ...filters,
            book_type: match ? O.some<BookType>(match) : O.none,
        });
    };

    const resetAll = (): void => {
        minYear = "";
        maxYear = "";
        minPages = "";
        maxPages = "";
        onChange({ ...emptyFilters, query: filters.query });
    };

    const hasActiveFilters = $derived(
        O.isSome(filters.genre)
            || O.isSome(filters.language)
            || O.isSome(filters.book_type)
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
        class="status-group"
        role="group"
        aria-label="Read status"
    >
        {#each statuses as s (s.label)}
            <button
                type="button"
                class="tui-btn"
                class:active={isStatusActive(s.value)}
                onclick={() => onChange({ ...filters, read_status: s.value })}
            >
                [{s.label}]
            </button>
        {/each}
    </div>

    <div class="select-group">
        <select
            class="tui-input"
            aria-label="Filter by genre"
            value={selectedGenre}
            onchange={(e) =>
                onChange({
                    ...filters,
                    genre: e.currentTarget.value
                        ? O.some(e.currentTarget.value)
                        : O.none,
                })}
        >
            <option value="">genre: all</option>
            {#each genres as g (g)}
                <option value={g}>{g}</option>
            {/each}
        </select>

        <select
            class="tui-input"
            aria-label="Filter by language"
            value={selectedLang}
            onchange={(e) =>
                onChange({
                    ...filters,
                    language: e.currentTarget.value
                        ? O.some(e.currentTarget.value)
                        : O.none,
                })}
        >
            <option value="">lang: all</option>
            {#each languages as lang (lang)}
                <option value={lang}>{lang}</option>
            {/each}
        </select>

        <select
            class="tui-input"
            aria-label="Filter by type"
            value={selectedTypeKey}
            onchange={(e) => handleTypeSelect(e.currentTarget.value)}
        >
            <option value="">type: all</option>
            {#each bookTypes as bt (formatBookType(bt))}
                <option
                    value={formatBookType(bt)}
                    selected={O.isSome(filters.book_type)
                        && bookTypesEqual(filters.book_type.value, bt)}
                >
                    {formatBookType(bt)}
                </option>
            {/each}
        </select>
    </div>

    <div class="range-group">
        <span class="range-label">year:</span>
        <input
            class="tui-input range-num"
            type="number"
            placeholder="min"
            bind:value={minYear}
            oninput={updateYearRange}
        />
        <span>–</span>
        <input
            class="tui-input range-num"
            type="number"
            placeholder="max"
            bind:value={maxYear}
            oninput={updateYearRange}
        />

        <span class="range-label">pages:</span>
        <input
            class="tui-input range-num"
            type="number"
            placeholder="min"
            bind:value={minPages}
            oninput={updatePageRange}
        />
        <span>–</span>
        <input
            class="tui-input range-num"
            type="number"
            placeholder="max"
            bind:value={maxPages}
            oninput={updatePageRange}
        />

        {#if hasActiveFilters}
            <button
                type="button"
                class="tui-btn danger"
                onclick={resetAll}
            >
                [clear]
            </button>
        {/if}
    </div>
</section>

<style>
    .filter-bar {
        display: flex;
        flex-wrap: wrap;
        gap: 0.75rem 1.25rem;
        align-items: center;
        padding: 0.75rem 0;
        border-bottom: 1px solid var(--border);
        margin-bottom: 1rem;
        font-size: 0.9rem;
    }
    .status-group,
    .select-group,
    .range-group {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
    }
    .range-label {
        color: var(--fg-muted);
    }
    .range-num {
        width: 4.5rem;
    }
    .active {
        color: var(--accent);
        font-weight: bold;
    }
</style>
