import { writable, derived, type Readable, type Writable } from "svelte/store";
import { type Option, none } from "fp-ts/Option";
import type { AppError, Book, Config, FilterOptions, Route } from "./types";
import { filterBooks } from "./utils";

export const emptyFilters: FilterOptions = {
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
export const config: Writable<Option<Config>> = writable<Option<Config>>(none);
export const nixManagedConfig: Writable<boolean> = writable<boolean>(false);
export const isLoading: Writable<boolean> = writable<boolean>(false);
export const error: Writable<Option<AppError>> =
    writable<Option<AppError>>(none);
export const filters: Writable<FilterOptions> =
    writable<FilterOptions>(emptyFilters);

export const filteredBooks: Readable<readonly Book[]> = derived(
    [books, filters],
    ([$books, $filters]: [readonly Book[], FilterOptions]): readonly Book[] =>
        filterBooks($books, $filters),
);
