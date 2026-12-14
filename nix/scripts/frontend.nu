#!/usr/bin/env nu

def main []: nothing -> nothing {
    print --stderr "Usage: frontend.nu <build|install>"
    exit 1
}

def "main build" []: nothing -> nothing {
    ^npm run build
}

def "main install" []: nothing -> nothing {
    let out: string = $env.out
    mkdir $out
    ^cp -r dist ($out | path join "dist")
}
