import Fuse, { type FuseResult } from "fuse.js";
import * as O from "fp-ts/Option";
import { pipe } from "fp-ts/function";
import type {
    AcademicMetadata,
    Book,
    BookType,
    FilterOptions,
    UpdateBookPayload,
    ReadStatus,
} from "./types";

const isInProgress = (b: Book): boolean => !b.read && b.progress.page > 0;

export const bookTypesEqual: (a: BookType, b: BookType) => boolean = (
    a: BookType,
    b: BookType,
): boolean =>
    typeof a === "string" && typeof b === "string"
        ? a === b
        : typeof a === "object" && typeof b === "object"
          ? a.other.toLowerCase() === b.other.toLowerCase()
          : false;

export const sortReadingFirst = (books: readonly Book[]): readonly Book[] =>
    [...books].sort((a, b) => {
        const aReading = isInProgress(a) ? 1 : 0;
        const bReading = isInProgress(b) ? 1 : 0;
        return aReading !== bReading
            ? bReading - aReading
            : b.progress.updated_at - a.progress.updated_at;
    });

export const filterBooks = (
    books: readonly Book[],
    f: FilterOptions,
): readonly Book[] => {
    const predicateFiltered = books.filter((b) => {
        const matchGenre = pipe(
            f.genre,
            O.fold(
                () => true,
                (g) => b.genres.includes(g),
            ),
        );
        const matchLang = pipe(
            f.language,
            O.fold(
                () => true,
                (l) => b.language === l,
            ),
        );
        const matchType = pipe(
            f.book_type,
            O.fold(
                () => true,
                (t) => bookTypesEqual(b.book_type, t),
            ),
        );
        const matchStatus = pipe(
            f.read_status,
            O.fold(
                () => true,
                (s: ReadStatus) =>
                    s === "read"
                        ? b.read
                        : s === "unread"
                          ? !b.read && b.progress.page === 0
                          : isInProgress(b),
            ),
        );
        const matchYear = pipe(
            f.year_range,
            O.fold(
                () => true,
                ([min, max]) =>
                    pipe(
                        b.year,
                        O.fold(
                            () => false,
                            (y) => y >= min && y <= max,
                        ),
                    ),
            ),
        );
        const matchPages = pipe(
            f.page_range,
            O.fold(
                () => true,
                ([min, max]) =>
                    pipe(
                        b.pages,
                        O.fold(
                            () => false,
                            (p) => p >= min && p <= max,
                        ),
                    ),
            ),
        );

        return (
            matchGenre
            && matchLang
            && matchType
            && matchStatus
            && matchYear
            && matchPages
        );
    });

    return pipe(
        f.query,
        O.filter((q) => q.trim().length > 0),
        O.fold(
            () => sortReadingFirst(predicateFiltered),
            (query) =>
                new Fuse(predicateFiltered, {
                    keys:      [
                        "title",
                        "authors",
                        "contributors.name",
                        "genres",
                    ],
                    threshold: 0.35,
                })
                    .search(query)
                    .map((r) => r.item),
        ),
    );
};

export const suggestAuthors: (
    input: string,
    selectedGenres: readonly string[],
    library: readonly Book[],
    alreadyAdded: readonly string[],
) => readonly string[] = (
    input: string,
    selectedGenres: readonly string[],
    library: readonly Book[],
    alreadyAdded: readonly string[],
): readonly string[] => {
    const trimmed: string = input.trim();
    if (!trimmed) return [];

    const genreSet: ReadonlySet<string> = new Set<string>(
        selectedGenres.map((g: string): string => g.toLowerCase()),
    );
    const excluded: ReadonlySet<string> = new Set<string>(
        alreadyAdded.map((a: string): string => a.toLowerCase()),
    );

    const authorStats = library.reduce<ReadonlyMap<string, number>>(
        (acc: ReadonlyMap<string, number>, book: Book) => {
            const overlap: number = book.genres.filter((g: string): boolean =>
                genreSet.has(g.toLowerCase()),
            ).length;

            return book.authors.reduce<ReadonlyMap<string, number>>(
                (inner: ReadonlyMap<string, number>, author: string) =>
                    excluded.has(author.toLowerCase())
                        ? inner
                        : new Map(inner).set(
                              author,
                              (inner.get(author) ?? 0) + overlap,
                          ),
                acc,
            );
        },
        new Map(),
    );

    const candidates: {
        name:       string;
        genreBoost: number;
    }[] = Array.from(authorStats.entries()).map(
        ([name, genreBoost]: [string, number]): {
            name:       string;
            genreBoost: number;
        } => ({
            name,
            genreBoost,
        }),
    );

    return new Fuse(candidates, {
        keys:         ["name"],
        includeScore: true,
        threshold:    0.45,
    })
        .search(trimmed)
        .map(
            (
                res: FuseResult<{
                    name:       string;
                    genreBoost: number;
                }>,
            ): {
                name:          string;
                weightedScore: number;
            } => ({
                name:          res.item.name,
                weightedScore:
                    (res.score ?? 1)
                    - Math.min(res.item.genreBoost * 0.08, 0.25),
            }),
        )
        .sort(
            (
                a: {
                    name:          string;
                    weightedScore: number;
                },
                b: {
                    name:          string;
                    weightedScore: number;
                },
            ): number => a.weightedScore - b.weightedScore,
        )
        .slice(0, 3)
        .map((x: { name: string; weightedScore: number }): string => x.name);
};

export const formatBookType = (bt: BookType): string =>
    typeof bt === "string" ? bt : bt.other;

export const uniqueSorted = (values: readonly string[]): readonly string[] =>
    Array.from(new Set(values.map((v) => v.trim()).filter(Boolean))).sort(
        (a, b) => a.localeCompare(b),
    );

export const collectGenres = (
    library: readonly Book[],
    customGenres: readonly string[],
): readonly string[] =>
    uniqueSorted([...customGenres, ...library.flatMap((b) => b.genres)]);

export const collectLanguages = (library: readonly Book[]): readonly string[] =>
    uniqueSorted(library.map((b) => b.language));

export const collectBookTypes: (
    library: readonly Book[],
    customTypes: readonly string[],
) => readonly BookType[] = (
    library: readonly Book[],
    customTypes: readonly string[],
): readonly BookType[] => {
    const builtins: readonly BookType[] = ["book", "paper", "academic-paper"];
    const customNames: readonly string[] = uniqueSorted([
        ...customTypes,
        ...library
            .map((b: Book) =>
                typeof b.book_type === "object" ? b.book_type.other : "",
            )
            .filter(Boolean),
    ]);
    return [...builtins, ...customNames.map((other): BookType => ({ other }))];
};

export const parseOptionalInt: (raw: string) => O.Option<number> = (
    raw: string,
): O.Option<number> => {
    const trimmed = raw.trim();
    if (!trimmed) return O.none;
    const n = Number.parseInt(trimmed, 10);
    return Number.isFinite(n) ? O.some(n) : O.none;
};

export const toOptionalText: (raw: string) => O.Option<string> = (
    raw: string,
): O.Option<string> => {
    return ((trimmed: string): O.Option<string> =>
        trimmed.length > 0 ? O.some(trimmed) : O.none)(raw.trim());
};

export const buildAcademicMeta = (fields: {
    readonly institution: string;
    readonly doi:         string;
    readonly journal:     string;
    readonly volume:      string;
    readonly issue:       string;
    readonly publisher:   string;
    readonly isbn:        string;
    readonly url:         string;
    readonly pages_range: string;
}): O.Option<AcademicMetadata> => {
    const meta: AcademicMetadata = {
        institution: toOptionalText(fields.institution),
        doi:         toOptionalText(fields.doi),
        journal:     toOptionalText(fields.journal),
        volume:      toOptionalText(fields.volume),
        issue:       toOptionalText(fields.issue),
        publisher:   toOptionalText(fields.publisher),
        isbn:        toOptionalText(fields.isbn),
        url:         toOptionalText(fields.url),
        pages_range: toOptionalText(fields.pages_range),
    };

    return Object.values(meta).some(O.isSome) ? O.some(meta) : O.none;
};

export const emptyUpdateBookPayload: UpdateBookPayload = {
    title:             O.none,
    authors:           O.none,
    contributors:      O.none,
    genres:            O.none,
    language:          O.none,
    year:              O.none,
    pages:             O.none,
    book_type:         O.none,
    academic_meta:     O.none,
    cover_source_path: O.none,
    read:              O.none,
    progress:          O.none,
};
