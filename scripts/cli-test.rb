#!/usr/bin/env ruby

require "pathname"

Options = Data.define(:unit_only, :check_fmt, :dir_override, :show_help)
Step = Data.define(:label, :cmd, :args)

HELP_TEXT = <<~TEXT
  mwaune-cli-test - run Clojure CLI lint, unit tests, and smoke checks

  Usage:
    mwaune-cli-test [OPTIONS]

  Options:
    -u, --unit-only       Run only clj-kondo lint and bb unit tests (skip smoke commands)
    -f, --fmt             Also check formatting with cljfmt
    -d, --dir <PATH>      Pass --dir <PATH> to the bb dev smoke commands
    -h, --help            Print this help message and exit
TEXT

def assert_type!(value, expected_class, name)
  return value if value.is_a?(expected_class)

  raise TypeError, "Expected #{name} to be #{expected_class}, got #{value.class}"
end

def parse_args(argv)
  assert_type!(argv, Array, "argv")

  unit_only = false
  check_fmt = false
  dir_override = nil
  show_help = false

  idx = 0
  while idx < argv.length
    token = assert_type!(argv[idx], String, "argv[#{idx}]")

    case token
    when "-h", "--help"
      show_help = true
      idx += 1
    when "-u", "--unit-only"
      unit_only = true
      idx += 1
    when "-f", "--fmt"
      check_fmt = true
      idx += 1
    when "-d", "--dir"
      next_val = argv[idx + 1]
      if next_val.nil? || next_val.strip.empty?
        return [:err, "Missing value for #{token}"].freeze
      end
      dir_override = next_val
      idx += 2
    when /\A--dir=(.+)\z/
      raw = Regexp.last_match(1).to_s.strip
      return [:err, "Missing value for --dir"].freeze if raw.empty?

      dir_override = raw
      idx += 1
    else
      return [:err, "Unknown option: #{token}"].freeze
    end
  end

  opts = Options.new(
    unit_only: unit_only,
    check_fmt: check_fmt,
    dir_override: dir_override,
    show_help: show_help
  )
  [:ok, opts].freeze
end

def build_dev_args(dir_override, subcommand_args)
  assert_type!(subcommand_args, Array, "subcommand_args")
  dir_prefix = dir_override.nil? ? [].freeze : ["--dir", dir_override].freeze
  (["dev"] + dir_prefix + subcommand_args).freeze
end

def build_steps(options)
  assert_type!(options, Options, "options")

  core_steps = [
    Step.new(label: "Clojure lint (clj-kondo)", cmd: "bb", args: ["lint"].freeze),
    Step.new(label: "Clojure unit tests", cmd: "bb", args: ["test"].freeze)
  ]

  fmt_steps = if options.check_fmt
                [Step.new(label: "Clojure format check (cljfmt)", cmd: "bb", args: ["fmt-check"].freeze)]
              else
                []
              end

  smoke_steps = if options.unit_only
                  []
                else
                  [
                    Step.new(
                      label: "CLI smoke: libraries",
                      cmd: "bb",
                      args: build_dev_args(options.dir_override, ["libraries"])
                    ),
                    Step.new(
                      label: "CLI smoke: list --status reading",
                      cmd: "bb",
                      args: build_dev_args(options.dir_override, ["list", "--status", "reading"])
                    ),
                    Step.new(
                      label: "CLI smoke: stats",
                      cmd: "bb",
                      args: build_dev_args(options.dir_override, ["stats"])
                    )
                  ]
                end

  (core_steps + fmt_steps + smoke_steps).freeze
end

def format_step_banner(step, index, total)
  assert_type!(step, Step, "step")
  assert_type!(index, Integer, "index")
  assert_type!(total, Integer, "total")
  "[cli-test #{index}/#{total}] #{step.label} (#{step.cmd} #{step.args.join(' ')})"
end

def find_cli_dir(start_dir)
  assert_type!(start_dir, String, "start_dir")

  Pathname.new(start_dir).expand_path.ascend do |dir|
    nested = dir.join("cli")
    return nested.to_s if nested.join("bb.edn").file?
    return dir.to_s if dir.join("bb.edn").file?
  end

  nil
end

def run_step!(step, cli_dir, index, total)
  assert_type!(step, Step, "step")
  assert_type!(cli_dir, String, "cli_dir")

  puts "\n==> #{format_step_banner(step, index, total)}"
  ok = system(step.cmd, *step.args, chdir: cli_dir)
  ok == true
end

def main!(argv)
  status, payload = parse_args(argv)

  if status == :err
    warn "[cli-test] error: #{payload}"
    exit 1
  end

  if payload.show_help
    print HELP_TEXT
    exit 0
  end

  cli_dir = find_cli_dir(Dir.pwd)
  if cli_dir.nil?
    warn "[cli-test] error: could not locate cli/bb.edn from #{Dir.pwd}"
    exit 1
  end

  steps = build_steps(payload)
  total = steps.length

  steps.each_with_index do |step, idx|
    next if run_step!(step, cli_dir, idx + 1, total)

    warn "\n[cli-test] FAILED at step #{idx + 1}/#{total}: #{step.label}"
    exit 1
  end

  puts "\n[cli-test] all #{total} steps passed."
end

main!(ARGV) if $PROGRAM_NAME == __FILE__
