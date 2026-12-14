(ns mwaune.cli
  "mwaune command-line entrypoint: handles read-only CLI commands and execs the Tauri GUI."
  (:require [babashka.fs :as fs]
            [babashka.process :as proc]
            [clojure.spec.alpha :as s]
            [clojure.string :as str]
            [mwaune.format :as fmt]
            [mwaune.library :as lib]))

;; ---------- Specs ----------

(s/def ::arg string?)
(s/def ::args (s/coll-of ::arg :kind vector?))
(s/def ::version (s/and string? (complement str/blank?)))
(s/def ::gui-bin string?)
(s/def ::dir-override (s/nilable string?))
(s/def ::lib (s/nilable string?))
(s/def ::json? boolean?)
(s/def ::query (s/and string? (complement str/blank?)))
(s/def ::target (s/and string? (complement str/blank?)))
(s/def ::message string?)
(s/def ::kind #{:show-version
                :show-help
                :launch-gui
                :libraries
                :list
                :search
                :info
                :notes
                :stats
                :cli-error})

(defmulti action-spec :kind)
(defmethod action-spec :show-version [_] (s/keys :req-un [::kind]))
(defmethod action-spec :show-help [_] (s/keys :req-un [::kind]))
(defmethod action-spec :launch-gui [_] (s/keys :req-un [::kind ::args]))
(defmethod action-spec :libraries [_] (s/keys :req-un [::kind ::dir-override ::json?]))
(defmethod action-spec :list [_] (s/keys :req-un [::kind ::dir-override ::json?]))
(defmethod action-spec :search [_] (s/keys :req-un [::kind ::dir-override ::query ::lib ::json?]))
(defmethod action-spec :info [_] (s/keys :req-un [::kind ::dir-override ::target ::lib ::json?]))
(defmethod action-spec :notes [_] (s/keys :req-un [::kind ::dir-override ::target ::lib ::json?]))
(defmethod action-spec :stats [_] (s/keys :req-un [::kind ::dir-override ::lib ::json?]))
(defmethod action-spec :cli-error [_] (s/keys :req-un [::kind ::message]))
(s/def ::action (s/multi-spec action-spec :kind))

;; ---------- Pure argument parsing ----------

(def help-text
  (str "mwaune - local book and paper management platform\n\n"
       "Usage:\n"
       "  mwaune [GLOBAL OPTIONS]                   Launch the desktop GUI\n"
       "  mwaune [GLOBAL OPTIONS] <COMMAND> [ARGS]  Run a read-only CLI command\n\n"
       "Global Options:\n"
       "  --dir <PATH>          Open a specific library directory\n"
       "  -v, -V, --version     Print version and exit\n"
       "  -h, --help            Print this help message and exit\n\n"
       "Commands:\n"
       "  libraries, libs       List configured primary and secondary libraries\n"
       "  list, ls              List books (reading-first order)\n"
       "                          [--lib <id>] [--status read|unread|reading]\n"
       "                          [--genre <g>] [--type <t>] [--lang <l>] [--json]\n"
       "  search <query>        Fuzzy/token search across metadata [--lib <id>] [--json]\n"
       "  info <id-prefix>      Show full details for a book [--lib <id>] [--json]\n"
       "  notes <id-prefix>     Show saved highlights & notes [--lib <id>] [--json]\n"
       "  stats                 Show library summary statistics [--lib <id>] [--json]\n"))

(defn format-version
  "Pure: format the application version banner."
  [version]
  {:pre [(s/valid? ::version version)]
   :post [(string? %)]}
  (str "mwaune " version))

(defn resolve-env-value
  "Pure: return env-val if non-blank, otherwise fallback."
  [env-val fallback]
  {:pre [(or (nil? env-val) (string? env-val))
         (string? fallback)]
   :post [(string? %)]}
  (if (and (string? env-val) (not (str/blank? env-val)))
    env-val
    fallback))

(defn- extract-global-dir
  "Pure: pull --dir <path> / --dir=<path> out of args before any '--' separator."
  [args]
  (loop [remaining (seq args)
         dir-val nil
         cleaned []]
    (if-not remaining
      {:dir-override dir-val :rest-args cleaned}
      (let [[head & tail] remaining]
        (cond
          (= head "--")
          {:dir-override dir-val
           :rest-args (into cleaned remaining)}

          (and (= head "--dir") (seq tail))
          (recur (next tail) (first tail) cleaned)

          (str/starts-with? head "--dir=")
          (recur tail (subs head (count "--dir=")) cleaned)

          :else
          (recur tail dir-val (conj cleaned head)))))))

(defn- parse-status-value
  [raw]
  (case (lib/normalize-text raw)
    "read" :read
    "unread" :unread
    ("reading" "in-progress") :reading
    :invalid))

(defn- parse-subcommand-flags
  "Pure: parse common subcommand options and collect positional tokens."
  [tokens allowed-flags]
  (loop [remaining (seq tokens)
         parsed {:lib nil
                 :status nil
                 :genre nil
                 :book-type nil
                 :lang nil
                 :json? false
                 :help? false}
         positionals []]
    (if-not remaining
      {:ok true :opts parsed :positionals positionals}
      (let [[head & tail] remaining]
        (cond
          (contains? #{"-h" "--help"} head)
          {:ok true :opts (assoc parsed :help? true) :positionals positionals}

          (and (= head "--json") (contains? allowed-flags :json?))
          (recur tail (assoc parsed :json? true) positionals)

          (and (= head "--lib") (contains? allowed-flags :lib))
          (if (seq tail)
            (recur (next tail) (assoc parsed :lib (first tail)) positionals)
            {:ok false :error "Missing value for --lib"})

          (and (= head "--status") (contains? allowed-flags :status))
          (if (seq tail)
            (let [st (parse-status-value (first tail))]
              (if (= st :invalid)
                {:ok false
                 :error (str "Invalid --status value '" (first tail)
                             "' (expected: read, unread, reading)")}
                (recur (next tail) (assoc parsed :status st) positionals)))
            {:ok false :error "Missing value for --status"})

          (and (= head "--genre") (contains? allowed-flags :genre))
          (if (seq tail)
            (recur (next tail) (assoc parsed :genre (first tail)) positionals)
            {:ok false :error "Missing value for --genre"})

          (and (= head "--type") (contains? allowed-flags :book-type))
          (if (seq tail)
            (recur (next tail) (assoc parsed :book-type (first tail)) positionals)
            {:ok false :error "Missing value for --type"})

          (and (= head "--lang") (contains? allowed-flags :lang))
          (if (seq tail)
            (recur (next tail) (assoc parsed :lang (first tail)) positionals)
            {:ok false :error "Missing value for --lang"})

          (str/starts-with? head "-")
          {:ok false :error (str "Unknown option: " head)}

          :else
          (recur tail parsed (conj positionals head)))))))

(defn parse-args
  "Pure: parse raw CLI arguments into a spec-validated action map."
  [args]
  {:pre [(s/valid? ::args args)]
   :post [(s/valid? ::action %)]}
  (let [{:keys [dir-override rest-args]} (extract-global-dir args)
        [cmd & sub-args] rest-args]
    (cond
      (nil? cmd)
      {:kind :launch-gui :args args}

      (= cmd "--")
      {:kind :launch-gui :args args}

      (contains? #{"-v" "-V" "--version" "version"} cmd)
      {:kind :show-version}

      (contains? #{"-h" "--help" "help"} cmd)
      {:kind :show-help}

      (contains? #{"libraries" "libs"} cmd)
      (let [res (parse-subcommand-flags sub-args #{:json?})]
        (cond
          (not (:ok res)) {:kind :cli-error :message (:error res)}
          (get-in res [:opts :help?]) {:kind :show-help}
          :else {:kind :libraries
                 :dir-override dir-override
                 :json? (get-in res [:opts :json?])}))

      (contains? #{"list" "ls"} cmd)
      (let [res (parse-subcommand-flags
                 sub-args #{:lib :status :genre :book-type :lang :json?})]
        (cond
          (not (:ok res)) {:kind :cli-error :message (:error res)}
          (get-in res [:opts :help?]) {:kind :show-help}
          :else {:kind :list
                 :dir-override dir-override
                 :lib (get-in res [:opts :lib])
                 :status (get-in res [:opts :status])
                 :genre (get-in res [:opts :genre])
                 :book-type (get-in res [:opts :book-type])
                 :lang (get-in res [:opts :lang])
                 :json? (get-in res [:opts :json?])}))

      (= cmd "search")
      (let [res (parse-subcommand-flags sub-args #{:lib :json?})
            q (str/trim (str/join " " (:positionals res)))]
        (cond
          (not (:ok res)) {:kind :cli-error :message (:error res)}
          (get-in res [:opts :help?]) {:kind :show-help}
          (str/blank? q) {:kind :cli-error
                          :message "Usage: mwaune search <query> [--lib <id>] [--json]"}
          :else {:kind :search
                 :dir-override dir-override
                 :query q
                 :lib (get-in res [:opts :lib])
                 :json? (get-in res [:opts :json?])}))

      (contains? #{"info" "notes"} cmd)
      (let [res (parse-subcommand-flags sub-args #{:lib :json?})
            target (first (:positionals res))]
        (cond
          (not (:ok res)) {:kind :cli-error :message (:error res)}
          (get-in res [:opts :help?]) {:kind :show-help}
          (or (nil? target) (str/blank? target))
          {:kind :cli-error
           :message (str "Usage: mwaune " cmd " <id-prefix> [--lib <id>] [--json]")}
          :else {:kind (keyword cmd)
                 :dir-override dir-override
                 :target target
                 :lib (get-in res [:opts :lib])
                 :json? (get-in res [:opts :json?])}))

      (= cmd "stats")
      (let [res (parse-subcommand-flags sub-args #{:lib :json?})]
        (cond
          (not (:ok res)) {:kind :cli-error :message (:error res)}
          (get-in res [:opts :help?]) {:kind :show-help}
          :else {:kind :stats
                 :dir-override dir-override
                 :lib (get-in res [:opts :lib])
                 :json? (get-in res [:opts :json?])}))

      :else
      {:kind :launch-gui :args args})))

;; ---------- Isolated impurity boundary ----------

(defn- read-env
  [var-name fallback]
  (resolve-env-value (System/getenv var-name) fallback))

(defn- read-env-opt
  [var-name]
  (let [raw (System/getenv var-name)]
    (when (and (string? raw) (not (str/blank? raw)))
      raw)))

(defn- fail!
  [msg]
  (binding [*out* *err*]
    (println (str "mwaune: " msg)))
  (System/exit 1))

(defn- load-context!
  [dir-override]
  (let [home-dir (read-env-opt "HOME")
        xdg-data (read-env-opt "XDG_DATA_HOME")
        env-dir (read-env-opt "MWAUNE_DATA_DIR")
        data-dir (lib/resolve-data-dir dir-override env-dir home-dir)]
    (lib/load-libraries! data-dir xdg-data home-dir)))

(defn- resolve-single-book!
  [books target lib-filter]
  (let [matches (lib/find-book-matches books target lib-filter)]
    (case (count matches)
      0 (fail! (str "no book matching '" target "'"))
      1 (first matches)
      (fail!
       (str "ambiguous book id '" target "' matches:\n"
            (str/join "\n"
                      (map #(str "  " (:library_id %) ":" (:id %) "  " (:title %))
                           matches)))))))

(defn- library-path-for
  [libraries lib-id]
  (some #(when (= (:id %) lib-id) (:local-path %)) libraries))

(defn execute-action!
  "Impure: perform the side effect described by action."
  [action version gui-bin]
  {:pre [(s/valid? ::action action)
         (s/valid? ::version version)
         (s/valid? ::gui-bin gui-bin)]}
  (case (:kind action)
    :show-version
    (println (format-version version))

    :show-help
    (do
      (print help-text)
      (flush))

    :cli-error
    (fail! (:message action))

    :libraries
    (let [{:keys [libraries]} (load-context! (:dir-override action))]
      (if (:json? action)
        (println
         (fmt/to-json
          (mapv (fn [entry]
                  {:id (:id entry)
                   :name (:lib-name entry)
                   :local_path (:local-path entry)
                   :is_primary (:is-primary entry)
                   :book_count (count (:books entry))
                   :auto_pull (:auto-pull entry)
                   :git_remote (:remote entry)})
                libraries)))
        (do
          (print (fmt/format-libraries-table libraries))
          (flush))))

    :list
    (let [{:keys [libraries books]} (load-context! (:dir-override action))
          filtered (lib/filter-books books (select-keys action [:lib :status :genre :book-type :lang]))
          show-lib? (and (> (count libraries) 1) (nil? (:lib action)))]
      (if (:json? action)
        (println (fmt/to-json filtered))
        (do
          (print (fmt/format-books-table filtered show-lib?))
          (flush))))

    :search
    (let [{:keys [libraries books]} (load-context! (:dir-override action))
          found (lib/search-books books (:query action) (:lib action))
          show-lib? (and (> (count libraries) 1) (nil? (:lib action)))]
      (if (:json? action)
        (println (fmt/to-json found))
        (do
          (print (fmt/format-books-table found show-lib?))
          (flush))))

    :info
    (let [{:keys [libraries books]} (load-context! (:dir-override action))
          book (resolve-single-book! books (:target action) (:lib action))
          lib-path (library-path-for libraries (:library_id book))
          book-notes (lib/load-book-notes! lib-path (:id book))]
      (if (:json? action)
        (println (fmt/to-json {:book book
                               :library_path lib-path
                               :notes_count (count book-notes)}))
        (do
          (print (fmt/format-book-detail book lib-path (count book-notes)))
          (flush))))

    :notes
    (let [{:keys [libraries books]} (load-context! (:dir-override action))
          book (resolve-single-book! books (:target action) (:lib action))
          lib-path (library-path-for libraries (:library_id book))
          book-notes (lib/load-book-notes! lib-path (:id book))]
      (if (:json? action)
        (println (fmt/to-json {:book_id (:id book)
                               :library_id (:library_id book)
                               :title (:title book)
                               :notes book-notes}))
        (do
          (print (fmt/format-notes-list book book-notes))
          (flush))))

    :stats
    (let [{:keys [libraries books]} (load-context! (:dir-override action))
          scoped-libs (if-let [lib-f (:lib action)]
                        (let [needle (lib/normalize-text lib-f)]
                          (filterv #(or (= (lib/normalize-text (:id %)) needle)
                                        (= (lib/normalize-text (:lib-name %)) needle))
                                   libraries))
                        libraries)
          scoped-books (lib/filter-books books {:lib (:lib action)})
          summary (lib/compute-stats scoped-libs scoped-books)]
      (if (:json? action)
        (println (fmt/to-json summary))
        (do
          (print (fmt/format-stats summary))
          (flush))))

    :launch-gui
    (if (and (not (str/blank? gui-bin)) (fs/exists? gui-bin))
      (proc/exec {:cmd (into [gui-bin] (:args action))})
      (fail! (str "GUI binary not found at "
                  (if (str/blank? gui-bin) "<unset>" gui-bin))))))

(defn dispatch!
  "Impure: parse args and execute the resulting CLI action."
  [args version gui-bin]
  (-> (vec args)
      parse-args
      (execute-action! version gui-bin)))

(defn -main
  [& raw-args]
  (let [version (read-env "MWAUNE_VERSION" "dev")
        gui-bin (read-env "MWAUNE_GUI_BIN" "")]
    (dispatch! (vec raw-args) version gui-bin)))
