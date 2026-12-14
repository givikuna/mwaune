(ns mwaune.format
  "Pure terminal and JSON output formatters for the mwaune CLI."
  (:require [babashka.fs :as fs]
            [cheshire.core :as json]
            [clojure.string :as str]
            [mwaune.library :as lib]))

(defn to-json
  "Pure: pretty-print any data structure as JSON."
  [data]
  (json/generate-string data {:pretty true}))

(defn- status-badge
  [book]
  (let [page (long (or (get-in book [:progress :page]) 0))]
    (cond
      (boolean (:read book)) "[x]"
      (pos? page) (str "[p." page "]")
      :else "[ ]")))

(defn- truncate-str
  [raw max-len]
  (let [s (or raw "")]
    (if (> (count s) max-len)
      (str (subs s 0 (max 0 (- max-len 1))) "…")
      s)))

(defn format-libraries-table
  "Pure: render configured libraries as a compact terminal table."
  [libraries]
  (if (empty? libraries)
    "No libraries configured.\n"
    (let [rows
          (mapv
           (fn [entry]
             (let [remote (:remote entry)
                   remote-info
                   (if (map? remote)
                     (str "[" (:provider remote) "] "
                          (if (:encrypted remote) "AES-256" "plain")
                          (when (:auto-pull entry) " · auto-pull"))
                     "local")]
               (format "%-16s %-18s %5d books  %-26s  %s"
                       (truncate-str (:id entry) 16)
                       (truncate-str (:lib-name entry) 18)
                       (count (:books entry))
                       remote-info
                       (:local-path entry))))
           libraries)]
      (str (str/join "\n" rows) "\n"))))

(defn format-books-table
  "Pure: render books as a scannable TUI-style list."
  [books show-lib?]
  (if (empty? books)
    "No matching books.\n"
    (let [rows
          (mapv
           (fn [book]
             (let [authors (if (seq (:authors book))
                             (str/join ", " (:authors book))
                             "Unknown")
                   short-id (truncate-str (:id book) 10)
                   yr (if-let [y (:year book)] (str y) "----")
                   pg (if-let [p (:pages book)] (str p "p") "-")
                   lib-col (if show-lib?
                             (format " [%s]" (:library_id book))
                             "")]
               (format "%-10s %-7s [%-4s] %-42s // %-24s (%s, %s)%s"
                       short-id
                       (status-badge book)
                       (or (:file_type book) "?")
                       (truncate-str (:title book) 42)
                       (truncate-str authors 24)
                       yr
                       pg
                       lib-col)))
           books)]
      (str (str/join "\n" rows)
           "\n\n"
           (count books) " item" (when (not= 1 (count books)) "s") "\n"))))

(defn- kv-line
  [label value]
  (when (and (some? value)
             (not (and (string? value) (str/blank? value))))
    (format "%-14s %s" (str label ":") value)))

(defn format-book-detail
  "Pure: render complete metadata for one book."
  [book library-path notes-count]
  (let [acad (or (:academic_meta book) {})
        authors (if (seq (:authors book))
                  (str/join ", " (:authors book))
                  "Unknown")
        contribs (when (seq (:contributors book))
                   (str/join ", "
                             (map #(str (:name %) " (" (:role %) ")")
                                  (:contributors book))))
        genres (when (seq (:genres book))
                 (str/join ", " (:genres book)))
        prog (:progress book)
        pct (Math/round (* 100.0 (double (or (:percentage prog) 0.0))))
        progress-str (str (status-badge book)
                          " page " (or (:page prog) 0)
                          " (" pct "%)")
        book-path (str (fs/path library-path "books" (:book_file book)))
        cover-path (when-let [cf (:cover_file book)]
                     (str (fs/path library-path "covers" cf)))
        base-lines
        (remove nil?
                [(kv-line "Title" (:title book))
                 (kv-line "ID" (:id book))
                 (kv-line "Library" (str (:library_name book)
                                         " [" (:library_id book) "]"))
                 (kv-line "Authors" authors)
                 (kv-line "Contributors" contribs)
                 (kv-line "Type" (lib/format-book-type (:book_type book)))
                 (kv-line "Format" (:file_type book))
                 (kv-line "Language" (:language book))
                 (kv-line "Year" (:year book))
                 (kv-line "Pages" (:pages book))
                 (kv-line "Genres" genres)
                 (kv-line "Progress" progress-str)
                 (kv-line "PDF Dark Mode" (:pdf_dark_mode book))
                 (kv-line "Notes" (str notes-count))
                 (kv-line "File" book-path)
                 (kv-line "Cover" cover-path)])
        acad-lines
        (remove nil?
                [(kv-line "Pub Kind" (:pub_kind acad))
                 (kv-line "Journal" (:journal acad))
                 (kv-line "Conference" (:conference acad))
                 (kv-line "Book Title" (:book_title acad))
                 (kv-line "Publisher" (:publisher acad))
                 (kv-line "Institution" (:institution acad))
                 (kv-line "Department" (:department acad))
                 (kv-line "Degree" (:degree acad))
                 (kv-line "Volume" (:volume acad))
                 (kv-line "Issue" (:issue acad))
                 (kv-line "Pages Range" (:pages_range acad))
                 (kv-line "Edition" (:edition acad))
                 (kv-line "Location" (:location acad))
                 (kv-line "DOI" (:doi acad))
                 (kv-line "arXiv" (:arxiv_id acad))
                 (kv-line "ISBN" (:isbn acad))
                 (kv-line "ISSN" (:issn acad))
                 (kv-line "URL" (:url acad))])]
    (str (str/join "\n" base-lines)
         (when (seq acad-lines)
           (str "\n\n-- Publication Metadata --\n"
                (str/join "\n" acad-lines)))
         "\n")))

(defn format-notes-list
  "Pure: render saved notes & highlights for a book."
  [book notes]
  (let [header (str (:title book)
                    " [" (:id book) "] — "
                    (count notes) " note" (when (not= 1 (count notes)) "s"))]
    (if (empty? notes)
      (str header "\n\nNo notes saved.\n")
      (let [entries
            (mapv
             (fn [note]
               (let [head (str "p." (:page note)
                               " [" (or (:color note) "yellow") "]")
                     quote-line (when-let [q (:quote note)]
                                  (when-not (str/blank? q)
                                    (str "  > \"" q "\"")))
                     body-line (when-let [t (:text note)]
                                 (when-not (str/blank? t)
                                   (str "  " t)))]
                 (str/join "\n" (remove nil? [head quote-line body-line]))))
             notes)]
        (str header "\n\n" (str/join "\n\n" entries) "\n")))))

(defn format-stats
  "Pure: render library statistics summary."
  [stats]
  (let [fmt-pairs (fn [m]
                    (if (empty? m)
                      "none"
                      (str/join ", "
                                (map (fn [[k v]] (str k ": " v))
                                     (sort-by (fn [[k v]] [(- (long v)) (str k)])
                                              m)))))
        genres-str (if (empty? (:top-genres stats))
                     "none"
                     (str/join ", "
                               (map #(str (:genre %) " (" (:count %) ")")
                                    (:top-genres stats))))
        lib-lines (mapv #(format "  %-16s %s (%d)"
                                 (str "[" (:id %) "]")
                                 (:name %)
                                 (:books %))
                        (:by-library stats))]
    (str (format "Libraries:   %d\n" (:library-count stats))
         (format "Total Items: %d (read: %d, reading: %d, unread: %d)\n"
                 (:total-books stats)
                 (:read stats)
                 (:reading stats)
                 (:unread stats))
         (format "Total Pages: %d\n" (:total-pages stats))
         (format "Formats:     %s\n" (fmt-pairs (:by-format stats)))
         (format "Types:       %s\n" (fmt-pairs (:by-type stats)))
         (format "Top Genres:  %s\n" genres-str)
         (when (> (count lib-lines) 1)
           (str "\nBy Library:\n" (str/join "\n" lib-lines) "\n")))))
