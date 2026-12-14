(ns mwaune.cli-test
  (:require [clojure.test :refer [deftest is testing]]
            [mwaune.cli :as cli]))

(deftest parse-args-test
  (testing "no args or --dir alone launches GUI"
    (is (= {:kind :launch-gui :args []}
           (cli/parse-args [])))
    (is (= {:kind :launch-gui :args ["--dir" "/tmp/books"]}
           (cli/parse-args ["--dir" "/tmp/books"]))))

  (testing "version and help flags"
    (doseq [flag ["-v" "-V" "--version" "version"]]
      (is (= {:kind :show-version}
             (cli/parse-args [flag]))))
    (doseq [flag ["-h" "--help" "help"]]
      (is (= {:kind :show-help}
             (cli/parse-args [flag])))))

  (testing "--dir value is not mistaken for a subcommand"
    (is (= {:kind :launch-gui :args ["--dir" "version"]}
           (cli/parse-args ["--dir" "version"]))))

  (testing "subcommands with global --dir and filters"
    (is (= {:kind :list
            :dir-override "/mnt/gdrive/mwaune"
            :lib "open-books"
            :status :reading
            :genre "systems"
            :book-type "paper"
            :lang "en"
            :json? true}
           (cli/parse-args ["--dir" "/mnt/gdrive/mwaune"
                            "list"
                            "--lib" "open-books"
                            "--status" "reading"
                            "--genre" "systems"
                            "--type" "paper"
                            "--lang" "en"
                            "--json"])))

    (is (= {:kind :search
            :dir-override "/tmp/lib"
            :query "distributed systems"
            :lib nil
            :json? false}
           (cli/parse-args ["search" "distributed" "systems" "--dir=/tmp/lib"])))

    (is (= {:kind :info
            :dir-override nil
            :target "abc123"
            :lib "primary"
            :json? false}
           (cli/parse-args ["info" "abc123" "--lib" "primary"])))

    (is (= {:kind :notes
            :dir-override nil
            :target "open:abc"
            :lib nil
            :json? true}
           (cli/parse-args ["notes" "open:abc" "--json"])))

    (is (= {:kind :libraries :dir-override nil :json? false}
           (cli/parse-args ["libs"])))

    (is (= {:kind :stats :dir-override nil :lib nil :json? true}
           (cli/parse-args ["stats" "--json"]))))

  (testing "validation errors return :cli-error"
    (is (= :cli-error (:kind (cli/parse-args ["search"]))))
    (is (= :cli-error (:kind (cli/parse-args ["info"]))))
    (is (= :cli-error (:kind (cli/parse-args ["list" "--status" "bogus"]))))
    (is (= :cli-error (:kind (cli/parse-args ["stats" "--nope"]))))))

(deftest format-version-test
  (is (= "mwaune 0.0.0.2"
         (cli/format-version "0.0.0.2"))))

(deftest resolve-env-value-test
  (is (= "fallback" (cli/resolve-env-value nil "fallback")))
  (is (= "fallback" (cli/resolve-env-value "   " "fallback")))
  (is (= "1.2.3" (cli/resolve-env-value "1.2.3" "fallback"))))
