(ns mwaune.library
  "Read-only library resolution, querying, and statistics for mwaune."
  (:require [babashka.fs :as fs]
            [cheshire.core :as json]
            [clojure.spec.alpha :as s]
            [clojure.string :as str]))

(def primary-library-id "primary")

;; ---------- Specs ----------

(s/def ::non-blank-str (s/and string? (complement str/blank?)))
(s/def ::opt-str (s/nilable string?))
(s/def ::status (s/nilable #{:read :unread :reading}))
(s/def ::filter-opts
  (s/keys :opt-un [::lib ::status ::genre ::book-type ::lang]))
(s/def ::lib ::opt-str)
(s/def ::genre ::opt-str)
(s/def ::book-type ::opt-str)
(s/def ::lang ::opt-str)

;; ---------- Pure helpers ----------

(defn normalize-text
  "Pure: trim and lowercase a nullable string."
  [raw]
  {:pre [(s/valid? ::opt-str raw)]
   :post [(string? %)]}
  (str/lower-case (str/trim (or raw ""))))

(defn format-book-type
  "Pure: convert a book_type value (string or {:other ...}) into a label."
  [book-type]
  {:post [(string? %)]}
  (cond
    (string? book-type) book-type
    (map? book-type) (or (:other book-type) "other")
    :else "book"))

(defn book-in-progress?
  "Pure: true when a book is unread and has saved page progress > 0."
  [book]
  {:pre [(map? book)]
   :post [(boolean? %)]}
  (and (not (boolean (:read book)))
       (pos? (long (or (get-in book [:progress :page]) 0)))))

(defn book-status
  "Pure: classify a book as :read, :reading, or :unread."
  [book]
  {:pre [(map? book)]
   :post [(contains? #{:read :reading :unread} %)]}
  (cond
    (boolean (:read book)) :read
    (book-in-progress? book) :reading
    :else :unread))

(defn should-auto-pull?
  "Pure: mirrors Rust config::should_auto_pull."
  [remote is-primary?]
  {:pre [(map? remote)
         (boolean? is-primary?)]
   :post [(boolean? %)]}
  (if (some? (:auto_pull remote))
    (boolean (:auto_pull remote))
    (and (not is-primary?)
         (not (boolean (:encrypted remote))))))

(defn expand-library-path
  "Pure: expand ~/ or relative paths against base-dir and home-dir."
  [raw-path base-dir home-dir]
  {:pre [(string? raw-path)
         (string? base-dir)
         (s/valid? ::opt-str home-dir)]
   :post [(string? %)]}
  (let [trimmed (str/trim raw-path)]
    (cond
      (and (= trimmed "~") (some? home-dir))
      home-dir

      (and (str/starts-with? trimmed "~/") (some? home-dir))
      (str (fs/path home-dir (subs trimmed 2)))

      (fs/absolute? trimmed)
      trimmed

      :else
      (str (fs/path base-dir trimmed)))))

(defn default-secondary-path
  "Pure: mirrors Rust config::default_secondary_library_path."
  [lib-id data-local-dir home-dir fallback-dir]
  {:pre [(s/valid? ::non-blank-str lib-id)
         (s/valid? ::opt-str data-local-dir)
         (s/valid? ::opt-str home-dir)
         (string? fallback-dir)]
   :post [(string? %)]}
  (let [base (cond
               (and (string? data-local-dir) (not (str/blank? data-local-dir)))
               data-local-dir

               (and (string? home-dir) (not (str/blank? home-dir)))
               (str (fs/path home-dir ".local" "share"))

               :else
               fallback-dir)]
    (str (fs/path base "mwaune" "libraries" lib-id))))

(defn resolve-data-dir
  "Pure: resolve primary data_dir from --dir override, MWAUNE_DATA_DIR, or ~/.mwaune."
  [dir-override env-dir home-dir]
  {:pre [(s/valid? ::opt-str dir-override)
         (s/valid? ::opt-str env-dir)
         (s/valid? ::opt-str home-dir)]
   :post [(string? %)]}
  (cond
    (and (string? dir-override) (not (str/blank? dir-override)))
    (expand-library-path dir-override "." home-dir)

    (and (string? env-dir) (not (str/blank? env-dir)))
    (expand-library-path env-dir "." home-dir)

    (and (string? home-dir) (not (str/blank? home-dir)))
    (str (fs/path home-dir ".mwaune"))

    :else
    ".mwaune"))

(defn primary-library-name
  "Pure: derive display label for the primary library directory."
  [data-dir]
  {:pre [(string? data-dir)]
   :post [(s/valid? ::non-blank-str %)]}
  (let [base (fs/file-name data-dir)]
    (if (and (string? base)
             (not (str/blank? base))
             (not= base ".mwaune"))
      base
      "Primary")))

(defn build-library-descriptors
  "Pure: compute resolved descriptors for the primary and secondary libraries."
  [data-dir cfg-map data-local-dir home-dir]
  {:pre [(string? data-dir)
         (map? cfg-map)
         (s/valid? ::opt-str data-local-dir)
         (s/valid? ::opt-str home-dir)]
   :post [(vector? %)]}
  (let [primary-remote (:git_remote cfg-map)
        primary-desc {:id primary-library-id
                      :lib-name (primary-library-name data-dir)
                      :local-path data-dir
                      :is-primary true
                      :remote primary-remote
                      :auto-pull (if (map? primary-remote)
                                   (should-auto-pull? primary-remote true)
                                   false)}
        secondaries
        (mapv
         (fn [sec]
           (let [lib-id (:id sec)
                 raw-path (:local_path sec)
                 resolved (if (and (string? raw-path)
                                   (not (str/blank? raw-path)))
                            (expand-library-path raw-path data-dir home-dir)
                            (default-secondary-path
                             lib-id data-local-dir home-dir data-dir))
                 sec-remote (:git_remote sec)]
             {:id lib-id
              :lib-name (or (:name sec) lib-id)
              :local-path resolved
              :is-primary false
              :remote sec-remote
              :auto-pull (if (map? sec-remote)
                           (should-auto-pull? sec-remote false)
                           false)}))
         (or (:libraries cfg-map) []))]
    (into [primary-desc] secondaries)))

(defn tag-books
  "Pure: attach :library_id and :library_name to each book record."
  [lib-id lib-name raw-books]
  {:pre [(s/valid? ::non-blank-str lib-id)
         (s/valid? ::non-blank-str lib-name)
         (sequential? raw-books)]
   :post [(vector? %)]}
  (mapv (fn [book]
          (assoc book
                 :library_id lib-id
                 :library_name lib-name))
        raw-books))

(defn sort-reading-first
  "Pure: match GUI sorting (in-progress first, then most recently updated)."
  [books]
  {:pre [(sequential? books)]
   :post [(vector? %)]}
  (vec
   (sort-by
    (fn [book]
      [(if (book-in-progress? book) 0 1)
       (- (long (or (get-in book [:progress :updated_at]) 0)))
       (normalize-text (:title book))])
    books)))

(defn filter-books
  "Pure: filter books by library, status, genre, book-type, and language."
  [books opts]
  {:pre [(sequential? books)
         (s/valid? ::filter-opts opts)]
   :post [(vector? %)]}
  (let [{:keys [lib status genre book-type lang]} opts
        lib-needle (when lib (normalize-text lib))
        genre-needle (when genre (normalize-text genre))
        type-needle (when book-type (normalize-text book-type))
        lang-needle (when lang (normalize-text lang))
        matched
        (filterv
         (fn [book]
           (and
            (or (nil? lib-needle)
                (= (normalize-text (:library_id book)) lib-needle)
                (= (normalize-text (:library_name book)) lib-needle))
            (or (nil? status)
                (= (book-status book) status))
            (or (nil? genre-needle)
                (boolean (some #(= (normalize-text %) genre-needle)
                               (or (:genres book) []))))
            (or (nil? type-needle)
                (= (normalize-text (format-book-type (:book_type book)))
                   type-needle))
            (or (nil? lang-needle)
                (= (normalize-text (:language book)) lang-needle))))
         books)]
    (sort-reading-first matched)))

(defn- book-search-fields
  [book]
  (let [acad (or (:academic_meta book) {})
        contribs (map :name (or (:contributors book) []))
        venues [(:journal acad)
                (:conference acad)
                (:book_title acad)
                (:institution acad)
                (:publisher acad)]
        idents [(:doi acad)
                (:arxiv_id acad)
                (:isbn acad)
                (:issn acad)]]
    {:title (normalize-text (:title book))
     :authors (str/join " " (map normalize-text (or (:authors book) [])))
     :contributors (str/join " " (map normalize-text contribs))
     :genres (str/join " " (map normalize-text (or (:genres book) [])))
     :venues (str/join " " (map normalize-text (remove nil? venues)))
     :idents (str/join " " (map normalize-text (remove nil? idents)))}))

(defn subsequence-match?
  "Pure: true when every character of needle appears in order inside haystack."
  [needle haystack]
  {:pre [(string? needle) (string? haystack)]
   :post [(boolean? %)]}
  (let [n-len (count needle)
        h-len (count haystack)]
    (if (zero? n-len)
      true
      (loop [ni 0
             hi 0]
        (cond
          (= ni n-len) true
          (= hi h-len) false
          (= (.charAt ^String needle ni) (.charAt ^String haystack hi))
          (recur (inc ni) (inc hi))
          :else
          (recur ni (inc hi)))))))

(defn score-book
  "Pure: return a numeric relevance score (lower is better), or nil if unmatched."
  [query-str book]
  {:pre [(string? query-str) (map? book)]}
  (let [q (normalize-text query-str)]
    (if (str/blank? q)
      0
      (let [fields (book-search-fields book)
            combined (str/join " " (vals fields))
            tokens (remove str/blank? (str/split q #"\s+"))]
        (cond
          (= (:title fields) q) 0
          (str/includes? (:title fields) q) 1
          (str/includes? (:authors fields) q) 2
          (str/includes? (:idents fields) q) 3
          (str/includes? combined q) 4

          (and (seq tokens)
               (every? #(str/includes? combined %) tokens))
          (+ 5 (count (remove #(str/includes? (:title fields) %) tokens)))

          (subsequence-match? q (:title fields)) 20
          (subsequence-match? q (:authors fields)) 25
          :else nil)))))

(defn search-books
  "Pure: search books with relevance ranking and optional library scope."
  [books query-str lib-filter]
  {:pre [(sequential? books)
         (string? query-str)
         (s/valid? ::opt-str lib-filter)]
   :post [(vector? %)]}
  (let [scoped (filter-books books {:lib lib-filter})
        scored (keep (fn [book]
                       (when-let [sc (score-book query-str book)]
                         {:score sc :book book}))
                     scoped)]
    (mapv :book
          (sort-by (fn [{:keys [score book]}]
                     [score
                      (if (book-in-progress? book) 0 1)
                      (normalize-text (:title book))])
                   scored))))

(defn find-book-matches
  "Pure: locate book(s) by exact ID or ID prefix; supports <lib-id>:<id-prefix>."
  [books target-spec lib-filter]
  {:pre [(sequential? books)
         (s/valid? ::non-blank-str target-spec)
         (s/valid? ::opt-str lib-filter)]
   :post [(vector? %)]}
  (let [trimmed (str/trim target-spec)
        colon-idx (str/index-of trimmed ":")
        [explicit-lib id-query]
        (if (and (some? colon-idx) (pos? (long colon-idx)))
          [(subs trimmed 0 colon-idx) (subs trimmed (inc (long colon-idx)))]
          [lib-filter trimmed])
        needle (normalize-text id-query)
        scoped (filter-books books {:lib explicit-lib})
        exact (filterv #(= (normalize-text (:id %)) needle) scoped)]
    (if (seq exact)
      exact
      (filterv #(str/starts-with? (normalize-text (:id %)) needle) scoped))))

(defn sort-notes
  "Pure: sort notes by page ascending, then creation timestamp ascending."
  [notes]
  {:pre [(sequential? notes)]
   :post [(vector? %)]}
  (vec (sort-by (fn [note]
                  [(long (or (:page note) 0))
                   (long (or (:created_at note) 0))])
                notes)))

(defn compute-stats
  "Pure: aggregate read-only statistics across loaded libraries and books."
  [libraries books]
  {:pre [(sequential? libraries)
         (sequential? books)]
   :post [(map? %)]}
  (let [status-freqs (frequencies (map book-status books))
        format-freqs (frequencies (map :file_type books))
        type-freqs (frequencies (map #(format-book-type (:book_type %)) books))
        genre-freqs (frequencies (mapcat #(or (:genres %) []) books))
        top-genres (->> genre-freqs
                        (sort-by (fn [[g cnt]] [(- (long cnt)) g]))
                        (take 8)
                        (mapv (fn [[g cnt]] {:genre g :count cnt})))
        total-pages (reduce (fn [acc book]
                              (+ acc (long (or (:pages book) 0))))
                            0
                            books)
        by-library (mapv (fn [entry]
                           {:id (:id entry)
                            :name (:lib-name entry)
                            :books (count (:books entry))})
                         libraries)]
    {:library-count (count libraries)
     :total-books (count books)
     :read (long (get status-freqs :read 0))
     :reading (long (get status-freqs :reading 0))
     :unread (long (get status-freqs :unread 0))
     :total-pages total-pages
     :by-format format-freqs
     :by-type type-freqs
     :top-genres top-genres
     :by-library by-library}))

;; ---------- Isolated impurity boundary ----------

(defn- read-json-file!
  [file-path]
  (when (fs/exists? file-path)
    (json/parse-string (slurp (str file-path)) true)))

(defn load-libraries!
  "Impure: read config.json and every library's metadata.json from disk."
  [data-dir data-local-dir home-dir]
  (let [cfg-path (fs/path data-dir "config.json")
        cfg-map (or (read-json-file! cfg-path) {})
        descriptors (build-library-descriptors
                     data-dir cfg-map data-local-dir home-dir)
        loaded (mapv
                (fn [desc]
                  (let [meta-path (fs/path (:local-path desc) "metadata.json")
                        meta-map (or (read-json-file! meta-path) {})
                        tagged (tag-books (:id desc)
                                          (:lib-name desc)
                                          (or (:books meta-map) []))]
                    (assoc desc :books tagged)))
                descriptors)
        all-books (vec (mapcat :books loaded))]
    {:data-dir data-dir
     :config cfg-map
     :libraries loaded
     :books all-books}))

(defn load-book-notes!
  "Impure: read notes/<book-id>.json for a given library path."
  [library-path book-id]
  (let [notes-path (fs/path library-path "notes" (str book-id ".json"))
        parsed (read-json-file! notes-path)]
    (sort-notes (or (:notes parsed) []))))
