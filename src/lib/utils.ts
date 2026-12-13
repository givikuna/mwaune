import Fuse, { type FuseResult } from "fuse.js";
import * as O from "fp-ts/Option";
import { pipe } from "fp-ts/function";
import type {
    AcademicMetadata,
    Book,
    BookType,
    Config,
    Contributor,
    FileType,
    FilterOptions,
    LibraryMeta,
    LoadedLibrary,
    PublicationKind,
    ReadStatus,
    SecondaryLibraryConfig,
    UpdateBookPayload,
} from "./types";

interface SearchableBook {
    readonly book:         Book;
    readonly title:        string;
    readonly authors:      readonly string[];
    readonly contributors: readonly string[];
    readonly genres:       readonly string[];
    readonly venue:        string;
    readonly identifiers:  string;
}

const isInProgress: (b: Book) => boolean = (b: Book): boolean =>
    !b.read && b.progress.page > 0;

const norm: (s: string) => string = (s: string): string =>
    s.trim().toLowerCase();

const optStr: (v: O.Option<string>) => string = (
    v: O.Option<string>,
): string => (O.isSome(v) ? v.value : "");

const toSearchable: (b: Book) => SearchableBook = (b: Book): SearchableBook => {
    const meta: AcademicMetadata | null = O.isSome(b.academic_meta)
        ? b.academic_meta.value
        : null;
    const venue: string = meta
        ? [
              optStr(meta.journal),
              optStr(meta.conference),
              optStr(meta.book_title),
              optStr(meta.institution),
              optStr(meta.publisher),
          ]
              .filter(Boolean)
              .join(" ")
        : "";
    const identifiers: string = meta
        ? [
              optStr(meta.doi),
              optStr(meta.arxiv_id),
              optStr(meta.isbn),
              optStr(meta.issn),
          ]
              .filter(Boolean)
              .join(" ")
        : "";

    return {
        book:         b,
        title:        b.title,
        authors:      b.authors,
        contributors: b.contributors.map((c: Contributor): string => c.name),
        genres:       b.genres,
        venue,
        identifiers,
    };
};

export const bookTypesEqual: (a: BookType, b: BookType) => boolean = (
    a: BookType,
    b: BookType,
): boolean =>
    typeof a === "string" && typeof b === "string"
        ? a === b
        : typeof a === "object" && typeof b === "object"
          ? norm(a.other) === norm(b.other)
          : false;

export const sortReadingFirst: (books: readonly Book[]) => readonly Book[] = (
    books: readonly Book[],
): readonly Book[] =>
    [...books].sort((a: Book, b: Book): number => {
        const aReading: number = isInProgress(a) ? 1 : 0;
        const bReading: number = isInProgress(b) ? 1 : 0;
        return aReading !== bReading
            ? bReading - aReading
            : b.progress.updated_at - a.progress.updated_at;
    });

export const filterBooks: (
    books: readonly Book[],
    f: FilterOptions,
) => readonly Book[] = (
    books: readonly Book[],
    f: FilterOptions,
): readonly Book[] => {
    const predicateFiltered: readonly Book[] = books.filter(
        (b: Book): boolean => {
            const matchLibrary: boolean = pipe(
                f.library_id,
                O.fold(
                    (): boolean => true,
                    (targetLibId: string): boolean =>
                        b.library_id === targetLibId,
                ),
            );
            const matchAuthor: boolean = pipe(
                f.author,
                O.fold(
                    (): boolean => true,
                    (target: string): boolean => {
                        const needle: string = norm(target);
                        return (
                            b.authors.some(
                                (a: string): boolean => norm(a) === needle,
                            )
                            || b.contributors.some(
                                (c: Contributor): boolean =>
                                    norm(c.name) === needle,
                            )
                        );
                    },
                ),
            );
            const matchGenre: boolean = pipe(
                f.genre,
                O.fold(
                    (): boolean => true,
                    (g: string): boolean => {
                        const needle: string = norm(g);
                        return b.genres.some(
                            (bg: string): boolean => norm(bg) === needle,
                        );
                    },
                ),
            );
            const matchLang: boolean = pipe(
                f.language,
                O.fold(
                    (): boolean => true,
                    (l: string): boolean => norm(b.language) === norm(l),
                ),
            );
            const matchType: boolean = pipe(
                f.book_type,
                O.fold(
                    (): boolean => true,
                    (t: BookType): boolean => bookTypesEqual(b.book_type, t),
                ),
            );
            const matchFileType: boolean = pipe(
                f.file_type,
                O.fold(
                    (): boolean => true,
                    (ft: FileType): boolean => b.file_type === ft,
                ),
            );
            const matchStatus: boolean = pipe(
                f.read_status,
                O.fold(
                    (): boolean => true,
                    (s: ReadStatus): boolean =>
                        s === "read"
                            ? b.read
                            : s === "unread"
                              ? !b.read && b.progress.page === 0
                              : isInProgress(b),
                ),
            );
            const matchYear: boolean = pipe(
                f.year_range,
                O.fold(
                    (): boolean => true,
                    ([min, max]: readonly [number, number]): boolean =>
                        pipe(
                            b.year,
                            O.fold(
                                (): boolean => false,
                                (y: number): boolean => y >= min && y <= max,
                            ),
                        ),
                ),
            );
            const matchPages: boolean = pipe(
                f.page_range,
                O.fold(
                    (): boolean => true,
                    ([min, max]: readonly [number, number]): boolean =>
                        pipe(
                            b.pages,
                            O.fold(
                                (): boolean => false,
                                (p: number): boolean => p >= min && p <= max,
                            ),
                        ),
                ),
            );

            return (
                matchLibrary
                && matchAuthor
                && matchGenre
                && matchLang
                && matchType
                && matchFileType
                && matchStatus
                && matchYear
                && matchPages
            );
        },
    );

    return pipe(
        f.query,
        O.filter((q: string): boolean => q.trim().length > 0),
        O.fold(
            (): readonly Book[] => sortReadingFirst(predicateFiltered),
            (query: string): readonly Book[] => {
                const searchable: readonly SearchableBook[] =
                    predicateFiltered.map(toSearchable);
                return new Fuse(searchable, {
                    keys: [
                        { name: "title", weight: 2 },
                        { name: "authors", weight: 1.5 },
                        { name: "contributors", weight: 1.1 },
                        { name: "genres", weight: 1 },
                        { name: "venue", weight: 0.9 },
                        { name: "identifiers", weight: 0.8 },
                    ],
                    threshold:          0.35,
                    ignoreLocation:     true,
                    minMatchCharLength: 2,
                })
                    .search(query.trim())
                    .map((r: FuseResult<SearchableBook>): Book => r.item.book);
            },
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
    if (!trimmed) {
        return [];
    }

    const genreSet: ReadonlySet<string> = new Set<string>(
        selectedGenres.map((g: string): string => g.toLowerCase()),
    );
    const excluded: ReadonlySet<string> = new Set<string>(
        alreadyAdded.map((a: string): string => a.toLowerCase()),
    );

    const authorStats: ReadonlyMap<string, number> = library.reduce<
        ReadonlyMap<string, number>
    >(
        (
            acc: ReadonlyMap<string, number>,
            book: Book,
        ): ReadonlyMap<string, number> => {
            const overlap: number = book.genres.filter((g: string): boolean =>
                genreSet.has(g.toLowerCase()),
            ).length;

            return book.authors.reduce<ReadonlyMap<string, number>>(
                (
                    inner: ReadonlyMap<string, number>,
                    author: string,
                ): ReadonlyMap<string, number> =>
                    excluded.has(author.toLowerCase())
                        ? inner
                        : new Map<string, number>(inner).set(
                              author,
                              (inner.get(author) ?? 0) + overlap,
                          ),
                acc,
            );
        },
        new Map<string, number>(),
    );

    const candidates: readonly {
        readonly name:       string;
        readonly genreBoost: number;
    }[] = Array.from(authorStats.entries()).map(
        ([name, genreBoost]: readonly [string, number]): {
            readonly name:       string;
            readonly genreBoost: number;
        } => ({
            name,
            genreBoost,
        }),
    );

    return new Fuse(candidates, {
        keys:           ["name"],
        includeScore:   true,
        threshold:      0.45,
        ignoreLocation: true,
    })
        .search(trimmed)
        .map(
            (
                res: FuseResult<{
                    readonly name:       string;
                    readonly genreBoost: number;
                }>,
            ): {
                readonly name:          string;
                readonly weightedScore: number;
            } => ({
                name:          res.item.name,
                weightedScore:
                    (res.score ?? 1)
                    - Math.min(res.item.genreBoost * 0.08, 0.25),
            }),
        )
        .sort(
            (
                a: { readonly name: string; readonly weightedScore: number },
                b: { readonly name: string; readonly weightedScore: number },
            ): number => a.weightedScore - b.weightedScore,
        )
        .slice(0, 3)
        .map(
            (x: {
                readonly name:          string;
                readonly weightedScore: number;
            }): string => x.name,
        );
};

export const formatBookType: (bt: BookType) => string = (
    bt: BookType,
): string => (typeof bt === "string" ? bt : bt.other);

export const uniqueSorted: (values: readonly string[]) => readonly string[] = (
    values: readonly string[],
): readonly string[] =>
    Array.from(
        new Set<string>(
            values
                .map((v: string): string => v.trim())
                .filter((v: string): boolean => v.length > 0),
        ),
    ).sort((a: string, b: string): number => a.localeCompare(b));

export const collectAuthors: (library: readonly Book[]) => readonly string[] = (
    library: readonly Book[],
): readonly string[] =>
    uniqueSorted(
        library.flatMap((b: Book): readonly string[] => [
            ...b.authors,
            ...b.contributors.map((c: Contributor): string => c.name),
        ]),
    );

export const collectGenres: (
    library: readonly Book[],
    customGenres: readonly string[],
) => readonly string[] = (
    library: readonly Book[],
    customGenres: readonly string[],
): readonly string[] =>
    uniqueSorted([
        ...customGenres,
        ...library.flatMap((b: Book): readonly string[] => b.genres),
    ]);

export const collectLanguages: (
    library: readonly Book[],
) => readonly string[] = (library: readonly Book[]): readonly string[] =>
    uniqueSorted(library.map((b: Book): string => b.language));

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
            .map((b: Book): string =>
                typeof b.book_type === "object" ? b.book_type.other : "",
            )
            .filter((s: string): boolean => s.length > 0),
    ]);
    return [
        ...builtins,
        ...customNames.map((other: string): BookType => ({ other })),
    ];
};

export const parseOptionalInt: (
    raw: string | number | null | undefined,
) => O.Option<number> = (
    raw: string | number | null | undefined,
): O.Option<number> => {
    if (raw === null || raw === undefined) {
        return O.none;
    }
    const trimmed: string = String(raw).trim();
    if (!trimmed) {
        return O.none;
    }
    const n: number = Number.parseInt(trimmed, 10);
    return Number.isFinite(n) ? O.some(n) : O.none;
};

export const toOptionalText: (raw: string) => O.Option<string> = (
    raw: string,
): O.Option<string> => {
    const trimmed: string = raw.trim();
    return trimmed.length > 0 ? O.some(trimmed) : O.none;
};

export interface AcademicMetaFields {
    readonly pub_kind:      string;
    readonly institution:   string;
    readonly department:    string;
    readonly degree:        string;
    readonly doi:           string;
    readonly arxiv_id:      string;
    readonly journal:       string;
    readonly conference:    string;
    readonly book_title:    string;
    readonly volume:        string;
    readonly issue:         string;
    readonly month:         string;
    readonly edition:       string;
    readonly publisher:     string;
    readonly location:      string;
    readonly isbn:          string;
    readonly issn:          string;
    readonly url:           string;
    readonly pages_range:   string;
    readonly accessed_date: string;
}

export const buildAcademicMeta: (
    fields: AcademicMetaFields,
) => O.Option<AcademicMetadata> = (
    fields: AcademicMetaFields,
): O.Option<AcademicMetadata> => {
    const kindTrimmed: string = fields.pub_kind.trim();
    const meta: AcademicMetadata = {
        pub_kind:      kindTrimmed
            ? O.some(kindTrimmed as PublicationKind)
            : O.none,
        institution:   toOptionalText(fields.institution),
        department:    toOptionalText(fields.department),
        degree:        toOptionalText(fields.degree),
        doi:           toOptionalText(fields.doi),
        arxiv_id:      toOptionalText(fields.arxiv_id),
        journal:       toOptionalText(fields.journal),
        conference:    toOptionalText(fields.conference),
        book_title:    toOptionalText(fields.book_title),
        volume:        toOptionalText(fields.volume),
        issue:         toOptionalText(fields.issue),
        month:         toOptionalText(fields.month),
        edition:       toOptionalText(fields.edition),
        publisher:     toOptionalText(fields.publisher),
        location:      toOptionalText(fields.location),
        isbn:          toOptionalText(fields.isbn),
        issn:          toOptionalText(fields.issn),
        url:           toOptionalText(fields.url),
        pages_range:   toOptionalText(fields.pages_range),
        accessed_date: toOptionalText(fields.accessed_date),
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

export const bookKey: (book: Book) => string = (book: Book): string =>
    `${book.library_id}:${book.id}`;

export const flattenLoadedLibraries: (
    loaded: readonly LoadedLibrary[],
) => readonly Book[] = (loaded: readonly LoadedLibrary[]): readonly Book[] =>
    loaded.flatMap((lib: LoadedLibrary): readonly Book[] => lib.books);

export const extractLibraryMetas: (
    loaded: readonly LoadedLibrary[],
    cfg: Config,
) => readonly LibraryMeta[] = (
    loaded: readonly LoadedLibrary[],
    cfg: Config,
): readonly LibraryMeta[] =>
    loaded.map((lib: LoadedLibrary): LibraryMeta => {
        const hasRemote: boolean = lib.is_primary
            ? cfg.git_remote !== null
            : cfg.libraries.some(
                  (sec: SecondaryLibraryConfig): boolean =>
                      sec.id === lib.id && sec.git_remote !== null,
              );
        return {
            id:         lib.id,
            name:       lib.name,
            local_path: lib.local_path,
            is_primary: lib.is_primary,
            has_remote: hasRemote,
        };
    });

export const slugifyLibraryId: (raw: string) => string = (
    raw: string,
): string =>
    raw
        .trim()
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, "-")
        .replace(/^-+|-+$/g, "");

export const formatBytes: (bytes: number) => string = (
    bytes: number,
): string => {
    if (bytes < 1024) {
        return `${bytes} B`;
    }
    const kib: number = bytes / 1024;
    if (kib < 1024) {
        return `${kib.toFixed(1)} KiB`;
    }
    const mib: number = kib / 1024;
    return `${mib.toFixed(2)} MiB`;
};
