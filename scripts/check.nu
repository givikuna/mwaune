#!/usr/bin/env nu

def build-steps [
    run_lint: bool,
    run_build: bool,
]: nothing -> list<record<label: string, cmd: string, args: list<string>>> {
    let base_steps: list<record<label: string, cmd: string, args: list<string>>> = [
        { label: "TypeScript typecheck", cmd: "npx",   args: ["tsc", "--noEmit"] }
        { label: "Vite frontend build",  cmd: "npm",   args: ["run", "build"] }
        { label: "Rust cargo check",     cmd: "cargo", args: ["check", "--manifest-path", "src-tauri/Cargo.toml"] }
    ]

    let lint_steps: list<record<label: string, cmd: string, args: list<string>>> = if $run_lint {
        [
            { label: "ESLint",        cmd: "npm",   args: ["run", "lint"] }
            { label: "Cargo clippy",  cmd: "cargo", args: ["clippy", "--manifest-path", "src-tauri/Cargo.toml"] }
        ]
    } else {
        []
    }

    let build_steps: list<record<label: string, cmd: string, args: list<string>>> = if $run_build {
        [
            { label: "Tauri release build", cmd: "npm", args: ["run", "tauri:build"] }
        ]
    } else {
        []
    }

    [...$base_steps, ...$lint_steps, ...$build_steps]
}

def ensure-node-modules []: nothing -> nothing {
    let exists: bool = ("node_modules" | path exists)
    if not $exists {
        print "[check] node_modules missing, running npm install..."
        ^npm install
    }
}

def run-step [
    step: record<label: string, cmd: string, args: list<string>>,
]: nothing -> nothing {
    print $"[check] ($step.label)..."
    let bin: string = $step.cmd
    let cmd_args: list<string> = $step.args
    ^$bin ...$cmd_args
}

def main [
    --lint (-l)
    --build (-b)
    --all (-a)
]: nothing -> nothing {
    let should_lint: bool = ($lint or $all)
    let should_build: bool = ($build or $all)

    ensure-node-modules

    let steps: list<record<label: string, cmd: string, args: list<string>>> = (
        build-steps $should_lint $should_build
    )

    $steps
    | each {
        let step: record<label: string, cmd: string, args: list<string>> = $in
        run-step $step
    }
    | ignore

    print "[check] all checks passed."
}
