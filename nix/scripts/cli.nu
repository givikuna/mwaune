#!/usr/bin/env nu

def main []: nothing -> nothing {
    print --stderr "Usage: cli.nu <check|build|install>"
    exit 1
}

def "main check" []: nothing -> nothing {
    with-env { HOME: $env.TMPDIR } {
        ^clj-kondo --cache false --lint src test
        ^bb test
    }
}

def "main build" []: nothing -> nothing {
    with-env { HOME: $env.TMPDIR } {
        ^bb uberscript mwaune-cli.clj -m mwaune.cli
    }
}

def "main install" []: nothing -> nothing {
    let target: string = ($env.out | path join "share" "mwaune" "mwaune-cli.clj")
    ^install -Dm644 mwaune-cli.clj $target
}
