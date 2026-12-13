import * as O from "fp-ts/Option";
import type {
    AcademicMetadata,
    AddBookPayload,
    Book,
    BookType,
    Config,
    Contributor,
    ExtractedMetadata,
    FileType,
    GitProvider,
    HighlightColor,
    HighlightRect,
    LibraryStatus,
    LoadedLibrary,
    Note,
    PdfDarkMode,
    Progress,
    PublicationKind,
    PushResult,
    SyncTargetStatus,
    UpdateBookPayload,
} from "./types";

export interface RawAcademicMetadata {
    readonly pub_kind:      PublicationKind | null;
    readonly institution:   string | null;
    readonly department:    string | null;
    readonly degree:        string | null;
    readonly doi:           string | null;
    readonly arxiv_id:      string | null;
    readonly journal:       string | null;
    readonly conference:    string | null;
    readonly book_title:    string | null;
    readonly volume:        string | null;
    readonly issue:         string | null;
    readonly month:         string | null;
    readonly edition:       string | null;
    readonly publisher:     string | null;
    readonly location:      string | null;
    readonly isbn:          string | null;
    readonly issn:          string | null;
    readonly url:           string | null;
    readonly pages_range:   string | null;
    readonly accessed_date: string | null;
}

export interface RawBook {
    readonly id:            string;
    readonly title:         string;
    readonly authors:       readonly string[];
    readonly contributors:  readonly Contributor[];
    readonly genres:        readonly string[];
    readonly language:      string;
    readonly year:          number | null;
    readonly pages:         number | null;
    readonly cover_file:    string | null;
    readonly book_file:     string;
    readonly file_type:     FileType;
    readonly book_type:     BookType;
    readonly read:          boolean;
    readonly progress:      Progress;
    readonly pdf_dark_mode: PdfDarkMode;
    readonly academic_meta: RawAcademicMetadata | null;
}

export interface RawNote {
    readonly id:         string;
    readonly page:       number;
    readonly quote:      string | null;
    readonly text:       string;
    readonly color:      HighlightColor;
    readonly rects:      readonly HighlightRect[];
    readonly created_at: number;
    readonly updated_at: number;
}

export interface RawLoadedLibrary {
    readonly id:         string;
    readonly name:       string;
    readonly local_path: string;
    readonly is_primary: boolean;
    readonly books:      readonly RawBook[];
}

export interface RawLibraryStatus {
    readonly config:             Config;
    readonly nix_managed_config: boolean;
    readonly libraries:          readonly RawLoadedLibrary[];
}

export interface RawExtractedMetadata {
    readonly title:     string | null;
    readonly authors:   readonly string[];
    readonly year:      number | null;
    readonly pages:     number | null;
    readonly file_type: FileType;
}

export interface RawSyncTargetStatus {
    readonly library_id:    string;
    readonly local_path:    string;
    readonly provider:      GitProvider | null;
    readonly remote_url:    string | null;
    readonly encrypted:     boolean;
    readonly auto_pull:     boolean;
    readonly has_secret:    boolean;
    readonly secret_source: string;
}

export interface RawPushResult {
    readonly library_id:     string;
    readonly branch:         string;
    readonly default_branch: string;
    readonly commit_sha:     string;
    readonly pr_url:         string | null;
    readonly total_bytes:    number;
    readonly chunk_count:    number;
    readonly encrypted:      boolean;
}

const decodeAcademic: (raw: RawAcademicMetadata) => AcademicMetadata = (
    raw: RawAcademicMetadata,
): AcademicMetadata => ({
    pub_kind:      O.fromNullable(raw.pub_kind),
    institution:   O.fromNullable(raw.institution),
    department:    O.fromNullable(raw.department),
    degree:        O.fromNullable(raw.degree),
    doi:           O.fromNullable(raw.doi),
    arxiv_id:      O.fromNullable(raw.arxiv_id),
    journal:       O.fromNullable(raw.journal),
    conference:    O.fromNullable(raw.conference),
    book_title:    O.fromNullable(raw.book_title),
    volume:        O.fromNullable(raw.volume),
    issue:         O.fromNullable(raw.issue),
    month:         O.fromNullable(raw.month),
    edition:       O.fromNullable(raw.edition),
    publisher:     O.fromNullable(raw.publisher),
    location:      O.fromNullable(raw.location),
    isbn:          O.fromNullable(raw.isbn),
    issn:          O.fromNullable(raw.issn),
    url:           O.fromNullable(raw.url),
    pages_range:   O.fromNullable(raw.pages_range),
    accessed_date: O.fromNullable(raw.accessed_date),
});

const encodeAcademic: (meta: AcademicMetadata) => RawAcademicMetadata = (
    meta: AcademicMetadata,
): RawAcademicMetadata => ({
    pub_kind:      O.toNullable(meta.pub_kind),
    institution:   O.toNullable(meta.institution),
    department:    O.toNullable(meta.department),
    degree:        O.toNullable(meta.degree),
    doi:           O.toNullable(meta.doi),
    arxiv_id:      O.toNullable(meta.arxiv_id),
    journal:       O.toNullable(meta.journal),
    conference:    O.toNullable(meta.conference),
    book_title:    O.toNullable(meta.book_title),
    volume:        O.toNullable(meta.volume),
    issue:         O.toNullable(meta.issue),
    month:         O.toNullable(meta.month),
    edition:       O.toNullable(meta.edition),
    publisher:     O.toNullable(meta.publisher),
    location:      O.toNullable(meta.location),
    isbn:          O.toNullable(meta.isbn),
    issn:          O.toNullable(meta.issn),
    url:           O.toNullable(meta.url),
    pages_range:   O.toNullable(meta.pages_range),
    accessed_date: O.toNullable(meta.accessed_date),
});

export const decodeBook: (raw: RawBook, libraryId: string) => Book = (
    raw: RawBook,
    libraryId: string,
): Book => ({
    library_id:    libraryId,
    id:            raw.id,
    title:         raw.title,
    authors:       raw.authors,
    contributors:  raw.contributors ?? [],
    genres:        raw.genres,
    language:      raw.language,
    year:          O.fromNullable(raw.year),
    pages:         O.fromNullable(raw.pages),
    cover_file:    O.fromNullable(raw.cover_file),
    book_file:     raw.book_file,
    file_type:     raw.file_type,
    book_type:     raw.book_type,
    read:          raw.read,
    progress:      raw.progress,
    pdf_dark_mode: raw.pdf_dark_mode ?? "default",
    academic_meta: raw.academic_meta
        ? O.some(decodeAcademic(raw.academic_meta))
        : O.none,
});

export const decodeNote: (raw: RawNote) => Note = (raw: RawNote): Note => ({
    id:         raw.id,
    page:       raw.page,
    quote:      O.fromNullable(raw.quote),
    text:       raw.text,
    color:      raw.color,
    rects:      raw.rects ?? [],
    created_at: raw.created_at,
    updated_at: raw.updated_at,
});

export const decodeLoadedLibrary: (raw: RawLoadedLibrary) => LoadedLibrary = (
    raw: RawLoadedLibrary,
): LoadedLibrary => ({
    id:         raw.id,
    name:       raw.name,
    local_path: raw.local_path,
    is_primary: raw.is_primary,
    books:      raw.books.map((b: RawBook): Book => decodeBook(b, raw.id)),
});

export const decodeLibraryStatus: (raw: RawLibraryStatus) => LibraryStatus = (
    raw: RawLibraryStatus,
): LibraryStatus => ({
    config:             raw.config,
    nix_managed_config: raw.nix_managed_config,
    libraries:          raw.libraries.map(decodeLoadedLibrary),
});

export const decodeExtractedMetadata = (
    raw: RawExtractedMetadata,
): ExtractedMetadata => ({
    title:     O.fromNullable(raw.title),
    authors:   raw.authors,
    year:      O.fromNullable(raw.year),
    pages:     O.fromNullable(raw.pages),
    file_type: raw.file_type,
});

export const encodeAddBookPayload = (payload: AddBookPayload) => ({
    file_path:         payload.file_path,
    cover_source_path: O.toNullable(payload.cover_source_path),
    title:             payload.title,
    authors:           payload.authors,
    contributors:      payload.contributors,
    genres:            payload.genres,
    language:          payload.language,
    year:              O.toNullable(payload.year),
    pages:             O.toNullable(payload.pages),
    book_type:         payload.book_type,
    academic_meta:     O.toNullable(
        O.map(encodeAcademic)(payload.academic_meta),
    ),
});

const encodePatchEntry = <T, R>(
    key: string,
    patch: O.Option<O.Option<T>>,
    mapper: (v: T) => R,
): Record<string, R | null> =>
    O.isNone(patch)
        ? {}
        : {
              [key]: O.isSome(patch.value) ? mapper(patch.value.value) : null,
          };

export const encodeUpdateBookPayload: (
    payload: UpdateBookPayload,
) => Record<string, unknown> = (
    payload: UpdateBookPayload,
): Record<string, unknown> => ({
    title:        O.toNullable(payload.title),
    authors:      O.toNullable(payload.authors),
    contributors: O.toNullable(payload.contributors),
    genres:       O.toNullable(payload.genres),
    language:     O.toNullable(payload.language),
    book_type:    O.toNullable(payload.book_type),
    read:         O.toNullable(payload.read),
    progress:     O.toNullable(payload.progress),
    ...encodePatchEntry("year", payload.year, (n: number): number => n),
    ...encodePatchEntry("pages", payload.pages, (n: number): number => n),
    ...encodePatchEntry("academic_meta", payload.academic_meta, encodeAcademic),
    ...encodePatchEntry(
        "cover_source_path",
        payload.cover_source_path,
        (p: string): string => p,
    ),
});

export const decodeSyncTargetStatus: (
    raw: RawSyncTargetStatus,
) => SyncTargetStatus = (raw: RawSyncTargetStatus): SyncTargetStatus => ({
    library_id:    raw.library_id,
    local_path:    raw.local_path,
    provider:      O.fromNullable(raw.provider),
    remote_url:    O.fromNullable(raw.remote_url),
    encrypted:     raw.encrypted,
    auto_pull:     raw.auto_pull,
    has_secret:    raw.has_secret,
    secret_source: raw.secret_source,
});

export const decodePushResult: (raw: RawPushResult) => PushResult = (
    raw: RawPushResult,
): PushResult => ({
    library_id:     raw.library_id,
    branch:         raw.branch,
    default_branch: raw.default_branch,
    commit_sha:     raw.commit_sha,
    pr_url:         O.fromNullable(raw.pr_url),
    total_bytes:    raw.total_bytes,
    chunk_count:    raw.chunk_count,
    encrypted:      raw.encrypted,
});
