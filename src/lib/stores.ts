import { writable, derived, type Readable, type Writable } from "svelte/store";
import { type Option, none, some } from "fp-ts/Option";
import type {
    AppError,
    Book,
    Config,
    FilterOptions,
    LibraryMeta,
    LibraryStatus,
    LibrarySummary,
    LoadedLibrary,
    Route,
} from "./types";
import {
    extractLibraryMetas,
    filterBooks,
    flattenLoadedLibraries,
} from "./utils";

export const emptyFilters: FilterOptions = {
    library_id:  none,
    query:       none,
    author:      none,
    genre:       none,
    language:    none,
    book_type:   none,
    file_type:   none,
    read_status: none,
    year_range:  none,
    page_range:  none,
};

export const route: Writable<Route> = writable<Route>({ page: "main" });
export const books: Writable<readonly Book[]> = writable<readonly Book[]>([]);
export const libraryMetas: Writable<readonly LibraryMeta[]> = writable<
    readonly LibraryMeta[]
>([]);
export const config: Writable<Option<Config>> = writable<Option<Config>>(none);
export const nixManagedConfig: Writable<boolean> = writable<boolean>(false);
export const dirtyLibraries: Writable<ReadonlySet<string>> = writable<
    ReadonlySet<string>
>(new Set<string>());
export const isLoading: Writable<boolean> = writable<boolean>(false);
export const error: Writable<Option<AppError>> =
    writable<Option<AppError>>(none);
export const filters: Writable<FilterOptions> =
    writable<FilterOptions>(emptyFilters);

export const librarySummaries: Readable<readonly LibrarySummary[]> = derived(
    [libraryMetas, books],
    ([$metas, $books]: [
        readonly LibraryMeta[],
        readonly Book[],
    ]): readonly LibrarySummary[] =>
        $metas.map((meta: LibraryMeta): LibrarySummary => ({
            ...meta,
            book_count: $books.filter(
                (b: Book): boolean => b.library_id === meta.id,
            ).length,
        })),
);

export const filteredBooks: Readable<readonly Book[]> = derived(
    [books, filters],
    ([$books, $filters]: [readonly Book[], FilterOptions]): readonly Book[] =>
        filterBooks($books, $filters),
);

export const applyLibraryStatus: (status: LibraryStatus) => void = (
    status: LibraryStatus,
): void => {
    config.set(some(status.config));
    nixManagedConfig.set(status.nix_managed_config);
    libraryMetas.set(extractLibraryMetas(status.libraries, status.config));
    books.set(flattenLoadedLibraries(status.libraries));
};

export const applyLoadedLibraries: (
    loaded: readonly LoadedLibrary[],
    cfg: Config,
) => void = (loaded: readonly LoadedLibrary[], cfg: Config): void => {
    libraryMetas.set(extractLibraryMetas(loaded, cfg));
    books.set(flattenLoadedLibraries(loaded));
};

export const markLibraryDirty: (libraryId: string) => void = (
    libraryId: string,
): void => {
    dirtyLibraries.update((prev: ReadonlySet<string>): ReadonlySet<string> => {
        const next: Set<string> = new Set<string>(prev);
        next.add(libraryId);
        return next;
    });
};

export const clearLibraryDirty: (libraryId: string) => void = (
    libraryId: string,
): void => {
    dirtyLibraries.update((prev: ReadonlySet<string>): ReadonlySet<string> => {
        const next: Set<string> = new Set<string>(prev);
        next.delete(libraryId);
        return next;
    });
};
