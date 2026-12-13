import type { Option } from "fp-ts/Option";

// ---------- themes & enums ----------

export const ALL_THEMES = [
    "gruvbox",
    "adwaita",
    "catppuccin-latte",
    "catppuccin-frappe",
    "catppuccin-macchiato",
    "catppuccin-mocha",
    "nordic",
    "tokyo-night",
] as const;

export type Theme = (typeof ALL_THEMES)[number];

export type FileType = "pdf" | "epub" | "mobi";

export type BookType =
    "book" | "paper" | "academic-paper" | { readonly other: string };

export type PdfDarkMode = "default" | "standard-dark" | "themed-dark";

export type ContributorRole =
    "editor" | "illustrator" | "translator" | "contributor";

export interface Contributor {
    readonly name: string;
    readonly role: ContributorRole;
}

export const ALL_HIGHLIGHT_COLORS = [
    "yellow",
    "green",
    "blue",
    "pink",
    "orange",
    "red",
] as const;

export type HighlightColor = (typeof ALL_HIGHLIGHT_COLORS)[number];

export type ReadStatus = "read" | "unread" | "in-progress";

export const ALL_PUBLICATION_KINDS = [
    "book",
    "journal-article",
    "conference-paper",
    "preprint",
    "thesis",
    "book-chapter",
    "report",
] as const;

export type PublicationKind = (typeof ALL_PUBLICATION_KINDS)[number];

export const ALL_CITATION_FORMATS = [
    "apa",
    "mla",
    "chicago",
    "ieee",
    "bibtex",
] as const;

export type CitationFormat = (typeof ALL_CITATION_FORMATS)[number];

export interface GeneratedCitation {
    readonly format:        CitationFormat;
    readonly resolved_kind: PublicationKind;
    readonly reference:     string;
    readonly in_text:       string;
    readonly warnings:      readonly string[];
}

// ---------- routing ----------

export type Route =
    | { readonly page: "main" }
    | { readonly page: "settings" }
    | {
          readonly page:      "book";
          readonly libraryId: string;
          readonly bookId:    string;
      };

// ---------- domain models ----------

export interface Progress {
    readonly page:       number;
    readonly percentage: number;
    readonly updated_at: number;
}

export interface HighlightRect {
    readonly x:      number;
    readonly y:      number;
    readonly width:  number;
    readonly height: number;
}

export interface Note {
    readonly id:         string;
    readonly page:       number;
    readonly quote:      Option<string>;
    readonly text:       string;
    readonly color:      HighlightColor;
    readonly rects:      readonly HighlightRect[];
    readonly created_at: number;
    readonly updated_at: number;
}

export interface AcademicMetadata {
    readonly pub_kind:      Option<PublicationKind>;
    readonly institution:   Option<string>;
    readonly department:    Option<string>;
    readonly degree:        Option<string>;
    readonly doi:           Option<string>;
    readonly arxiv_id:      Option<string>;
    readonly journal:       Option<string>;
    readonly conference:    Option<string>;
    readonly book_title:    Option<string>;
    readonly volume:        Option<string>;
    readonly issue:         Option<string>;
    readonly month:         Option<string>;
    readonly edition:       Option<string>;
    readonly publisher:     Option<string>;
    readonly location:      Option<string>;
    readonly isbn:          Option<string>;
    readonly issn:          Option<string>;
    readonly url:           Option<string>;
    readonly pages_range:   Option<string>;
    readonly accessed_date: Option<string>;
}

export interface Book {
    readonly library_id:    string;
    readonly id:            string;
    readonly title:         string;
    readonly authors:       readonly string[];
    readonly contributors:  readonly Contributor[];
    readonly genres:        readonly string[];
    readonly language:      string;
    readonly year:          Option<number>;
    readonly pages:         Option<number>;
    readonly cover_file:    Option<string>;
    readonly book_file:     string;
    readonly file_type:     FileType;
    readonly book_type:     BookType;
    readonly read:          boolean;
    readonly progress:      Progress;
    readonly pdf_dark_mode: PdfDarkMode;
    readonly academic_meta: Option<AcademicMetadata>;
}

export const ALL_GIT_PROVIDERS = ["github", "gitlab", "codeberg"] as const;

export type GitProvider = (typeof ALL_GIT_PROVIDERS)[number];

export interface GitRemoteConfig {
    readonly provider:      GitProvider;
    readonly url:           string;
    readonly encrypted:     boolean;
    readonly password_file: string | null;
    readonly auto_pull:     boolean | null;
}

export interface SecondaryLibraryConfig {
    readonly id:         string;
    readonly name:       string;
    readonly local_path: string | null;
    readonly git_remote: GitRemoteConfig | null;
}

export interface Config {
    readonly theme:                 Theme;
    readonly custom_genres:         readonly string[];
    readonly custom_types:          readonly string[];
    readonly calm_mode_default:     boolean;
    readonly auto_extract_metadata: boolean;
    readonly data_dir:              string;
    readonly git_remote:            GitRemoteConfig | null;
    readonly libraries:             readonly SecondaryLibraryConfig[];
}

export interface LoadedLibrary {
    readonly id:         string;
    readonly name:       string;
    readonly local_path: string;
    readonly is_primary: boolean;
    readonly books:      readonly Book[];
}

export interface LibraryMeta {
    readonly id:         string;
    readonly name:       string;
    readonly local_path: string;
    readonly is_primary: boolean;
    readonly has_remote: boolean;
}

export interface LibrarySummary extends LibraryMeta {
    readonly book_count: number;
}

export interface LibraryStatus {
    readonly config:             Config;
    readonly nix_managed_config: boolean;
    readonly libraries:          readonly LoadedLibrary[];
}

export interface SyncTargetStatus {
    readonly library_id:    string;
    readonly local_path:    string;
    readonly provider:      Option<GitProvider>;
    readonly remote_url:    Option<string>;
    readonly encrypted:     boolean;
    readonly auto_pull:     boolean;
    readonly has_secret:    boolean;
    readonly secret_source: string;
}

export interface AutoPullError {
    readonly library_id: string;
    readonly message:    string;
}

export interface AutoPullSummary {
    readonly updated:    readonly PullResult[];
    readonly up_to_date: readonly string[];
    readonly skipped:    readonly string[];
    readonly errors:     readonly AutoPullError[];
}

export interface PushResult {
    readonly library_id:     string;
    readonly branch:         string;
    readonly default_branch: string;
    readonly commit_sha:     string;
    readonly pr_url:         Option<string>;
    readonly total_bytes:    number;
    readonly chunk_count:    number;
    readonly encrypted:      boolean;
}

export interface PullResult {
    readonly library_id:  string;
    readonly local_path:  string;
    readonly commit_sha:  string;
    readonly total_bytes: number;
    readonly chunk_count: number;
    readonly encrypted:   boolean;
}

export interface ExtractedMetadata {
    readonly title:     Option<string>;
    readonly authors:   readonly string[];
    readonly year:      Option<number>;
    readonly pages:     Option<number>;
    readonly file_type: FileType;
}

export interface BookChapter {
    readonly index: number;
    readonly title: string;
    readonly html:  string;
}

export type CalmBlock =
    | {
          readonly kind:  "heading";
          readonly level: 1 | 2 | 3;
          readonly text:  string;
      }
    | {
          readonly kind: "paragraph";
          readonly text: string;
      };

export interface CalmPageContent {
    readonly page:   number;
    readonly blocks: readonly CalmBlock[];
    readonly images: readonly string[];
}

// ---------- filters ----------

export interface FilterOptions {
    readonly library_id:  Option<string>;
    readonly query:       Option<string>;
    readonly author:      Option<string>;
    readonly genre:       Option<string>;
    readonly language:    Option<string>;
    readonly book_type:   Option<BookType>;
    readonly file_type:   Option<FileType>;
    readonly read_status: Option<ReadStatus>;
    readonly year_range:  Option<readonly [number, number]>;
    readonly page_range:  Option<readonly [number, number]>;
}

// ---------- api payloads ----------

export interface AddBookPayload {
    readonly file_path:         string;
    readonly cover_source_path: Option<string>;
    readonly title:             string;
    readonly authors:           readonly string[];
    readonly contributors:      readonly Contributor[];
    readonly genres:            readonly string[];
    readonly language:          string;
    readonly year:              Option<number>;
    readonly pages:             Option<number>;
    readonly book_type:         BookType;
    readonly academic_meta:     Option<AcademicMetadata>;
}

export interface UpdateBookPayload {
    readonly title:             Option<string>;
    readonly authors:           Option<readonly string[]>;
    readonly contributors:      Option<readonly Contributor[]>;
    readonly genres:            Option<readonly string[]>;
    readonly language:          Option<string>;
    readonly year:              Option<Option<number>>;
    readonly pages:             Option<Option<number>>;
    readonly book_type:         Option<BookType>;
    readonly academic_meta:     Option<Option<AcademicMetadata>>;
    readonly cover_source_path: Option<Option<string>>;
    readonly read:              Option<boolean>;
    readonly progress:          Option<Progress>;
}

export interface AddNoteParams {
    readonly libraryId: string;
    readonly bookId:    string;
    readonly page:      number;
    readonly quote:     Option<string>;
    readonly text:      string;
    readonly color:     HighlightColor;
    readonly rects:     readonly HighlightRect[];
}

// ---------- errors ----------

export type AppError =
    | { readonly kind: "Network"; readonly message: string }
    | { readonly kind: "FileSystem"; readonly message: string }
    | { readonly kind: "Validation"; readonly message: string }
    | { readonly kind: "NotFound"; readonly message: string }
    | { readonly kind: "Unknown"; readonly message: string };
