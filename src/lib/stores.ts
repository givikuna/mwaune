import { writable, derived, type Readable } from "svelte/store";
import { type Option, none } from "fp-ts/Option";
import type { AppError, Book, Config, FilterOptions, Route } from "./types";
import { filterBooks } from "./utils";

export const emptyFilters: FilterOptions = {
    query:       none,
    genre:       none,
    language:    none,
    book_type:   none,
    read_status: none,
    year_range:  none,
    page_range:  none,
};

export const route = writable<Route>({ page: "main" });
export const books = writable<readonly Book[]>([]);
export const config = writable<Option<Config>>(none);
export const nixManagedConfig = writable<boolean>(false);
export const isLoading = writable<boolean>(false);
export const error = writable<Option<AppError>>(none);
export const filters = writable<FilterOptions>(emptyFilters);

export const filteredBooks: Readable<readonly Book[]> = derived(
    [books, filters],
    ([$books, $filters]) => filterBooks($books, $filters),
);
