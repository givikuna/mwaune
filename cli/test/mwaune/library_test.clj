(ns mwaune.library-test
  (:require [clojure.string :as str]
            [clojure.test :refer [deftest is testing]]
            [mwaune.format :as fmt]
            [mwaune.library :as lib]))

(def sample-books
  [{:id "aabbcc1122334455"
    :library_id "primary"
    :library_name "Primary"
    :title "Designing Data-Intensive Applications"
    :authors ["Martin Kleppmann"]
    :contributors []
    :genres ["distributed-systems" "databases"]
    :language "en"
    :year 2017
    :pages 616
    :book_file "aabbcc1122334455.pdf"
    :file_type "pdf"
    :book_type "book"
    :read false
    :progress {:page 42 :percentage 0.068 :updated_at 200}}
   {:id "112233aabbccdde0"
    :library_id "open-books"
    :library_name "Open Books"
    :title "Raft Consensus Paper"
    :authors ["Diego Ongaro" "John Ousterhout"]
    :contributors []
    :genres ["distributed-systems"]
    :language "en"
    :year 2014
    :pages 18
    :book_file "112233aabbccdde0.pdf"
    :file_type "pdf"
    :book_type "academic-paper"
    :read true
    :progress {:page 18 :percentage 1.0 :updated_at 300}
    :academic_meta {:conference "USENIX ATC" :doi "10.5555/raft"}}
   {:id "deadbeef00001111"
    :library_id "primary"
    :library_name "Primary"
    :title "Structure and Interpretation of Computer Programs"
    :authors ["Harold Abelson" "Gerald Jay Sussman"]
    :contributors [{:name "Julie Sussman" :role "contributor"}]
    :genres ["programming" "lisp"]
    :language "en"
    :year 1996
    :pages 657
    :book_file "deadbeef00001111.epub"
    :file_type "epub"
    :book_type {:other "textbook"}
    :read false
    :progress {:page 0 :percentage 0.0 :updated_at 0}}])

(deftest path-resolution-test
  (is (= "/home/me/.mwaune"
         (lib/resolve-data-dir nil nil "/home/me")))
  (is (= "/mnt/gdrive/mwaune"
         (lib/resolve-data-dir nil "/mnt/gdrive/mwaune" "/home/me")))
  (is (= "/tmp/custom"
         (lib/resolve-data-dir "/tmp/custom" "/mnt/gdrive/mwaune" "/home/me")))
  (is (= "/home/me/.local/share/mwaune/libraries/open-books"
         (lib/default-secondary-path "open-books" nil "/home/me" "/home/me/.mwaune"))))

(deftest filter-and-sort-test
  (testing "reading-first ordering puts in-progress book at index 0"
    (let [ordered (lib/sort-reading-first sample-books)]
      (is (= "aabbcc1122334455" (:id (first ordered))))))

  (testing "filtering by status, library, genre, and custom book type"
    (is (= ["aabbcc1122334455"]
           (mapv :id (lib/filter-books sample-books {:status :reading}))))
    (is (= ["112233aabbccdde0"]
           (mapv :id (lib/filter-books sample-books {:lib "open-books" :status :read}))))
    (is (= ["deadbeef00001111"]
           (mapv :id (lib/filter-books sample-books {:book-type "textbook"}))))))

(deftest search-and-prefix-lookup-test
  (is (= ["112233aabbccdde0"]
         (mapv :id (lib/search-books sample-books "10.5555/raft" nil))))
  (is (= ["deadbeef00001111"]
         (mapv :id (lib/search-books sample-books "julie sussman" nil))))
  (is (= ["aabbcc1122334455"]
         (mapv :id (lib/find-book-matches sample-books "aabbcc" nil))))
  (is (= ["112233aabbccdde0"]
         (mapv :id (lib/find-book-matches sample-books "open-books:1122" nil)))))

(deftest stats-and-format-test
  (let [libs [{:id "primary" :lib-name "Primary" :local-path "/tmp/p"
               :is-primary true :remote nil :auto-pull false
               :books [(first sample-books) (nth sample-books 2)]}
              {:id "open-books" :lib-name "Open Books" :local-path "/tmp/o"
               :is-primary false :remote nil :auto-pull false
               :books [(second sample-books)]}]
        st (lib/compute-stats libs sample-books)]
    (is (= 2 (:library-count st)))
    (is (= 3 (:total-books st)))
    (is (= 1 (:read st)))
    (is (= 1 (:reading st)))
    (is (= 1 (:unread st)))
    (is (= 1291 (:total-pages st)))
    (is (str/includes? (fmt/format-stats st) "Total Pages: 1291"))))
