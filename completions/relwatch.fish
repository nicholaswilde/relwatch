# Print an optspec for argparse to handle cmd's options that are independent of any subcommand.
function __fish_relwatch_global_optspecs
    string join \n C/config= o/output= token= concurrency= timeout= outdated-only fail-on-outdated fail-on-error include-prereleases cache-ttl= no-cache h/help V/version
end

function __fish_relwatch_needs_command
    # Figure out if the current invocation already has a command.
    set -l cmd (commandline -opc)
    set -e cmd[1]
    argparse -s (__fish_relwatch_global_optspecs) -- $cmd 2>/dev/null
    or return
    if set -q argv[1]
        # Also print the command, so this can be used to figure out what it is.
        echo $argv[1]
        return 1
    end
    return 0
end

function __fish_relwatch_using_subcommand
    set -l cmd (__fish_relwatch_needs_command)
    test -z "$cmd"
    and return 1
    contains -- $cmd[1] $argv
end

complete -c relwatch -n "__fish_relwatch_needs_command" -s C -l config -d 'Path to explicit configuration file (overrides project-local and user global configs)' -r -F
complete -c relwatch -n "__fish_relwatch_needs_command" -s o -l output -d 'Output format' -r -f -a "table\t''
json\t''
markdown\t''
plain\t''"
complete -c relwatch -n "__fish_relwatch_needs_command" -l token -d 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)' -r
complete -c relwatch -n "__fish_relwatch_needs_command" -l concurrency -d 'Maximum number of concurrent probes and upstream lookups' -r
complete -c relwatch -n "__fish_relwatch_needs_command" -l timeout -d 'Per-target probe and HTTP timeout in seconds' -r
complete -c relwatch -n "__fish_relwatch_needs_command" -l cache-ttl -d 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)' -r
complete -c relwatch -n "__fish_relwatch_needs_command" -l outdated-only -d 'Show only targets that are outdated, floating, or errored'
complete -c relwatch -n "__fish_relwatch_needs_command" -l fail-on-outdated -d 'Exit with code 2 when outdated targets or floating compose tags are found'
complete -c relwatch -n "__fish_relwatch_needs_command" -l fail-on-error -d 'Exit with code 3 when any target probe or upstream lookup errors'
complete -c relwatch -n "__fish_relwatch_needs_command" -l include-prereleases -d 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
complete -c relwatch -n "__fish_relwatch_needs_command" -l no-cache -d 'Bypass and disable the local upstream metadata disk cache'
complete -c relwatch -n "__fish_relwatch_needs_command" -s h -l help -d 'Print help (see more with \'--help\')'
complete -c relwatch -n "__fish_relwatch_needs_command" -s V -l version -d 'Print version'
complete -c relwatch -n "__fish_relwatch_needs_command" -f -a "check" -d 'Check installed vs upstream versions for configured targets'
complete -c relwatch -n "__fish_relwatch_needs_command" -f -a "upgrade" -d 'Check targets and run configured upgrade_cmd for outdated targets'
complete -c relwatch -n "__fish_relwatch_needs_command" -f -a "notify" -d 'Fetch GitHub release notifications and compare against installed targets'
complete -c relwatch -n "__fish_relwatch_needs_command" -f -a "compose" -d 'Scan Docker Compose files for floating tags and check upstream OCI tags'
complete -c relwatch -n "__fish_relwatch_needs_command" -f -a "list" -d 'List configured targets without executing probes or network calls'
complete -c relwatch -n "__fish_relwatch_needs_command" -f -a "init" -d 'Write a starter .relwatch.toml in the current directory'
complete -c relwatch -n "__fish_relwatch_needs_command" -f -a "doctor" -d 'Check token resolution, config schema, and external probe dependencies'
complete -c relwatch -n "__fish_relwatch_needs_command" -f -a "completions" -d 'Generate shell completions to stdout'
complete -c relwatch -n "__fish_relwatch_needs_command" -f -a "man" -d 'Generate UNIX roff man page to stdout'
complete -c relwatch -n "__fish_relwatch_needs_command" -f -a "update" -d 'Self-update relwatch from GitHub Releases'
complete -c relwatch -n "__fish_relwatch_needs_command" -f -a "self-update" -d 'Self-update relwatch from GitHub Releases'
complete -c relwatch -n "__fish_relwatch_needs_command" -f -a "help" -d 'Print this message or the help of the given subcommand(s)'
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -s g -l group -d 'Filter targets by group name' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -l node -d 'Filter targets by Proxmox node name' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -s C -l config -d 'Path to explicit configuration file (overrides project-local and user global configs)' -r -F
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -s o -l output -d 'Output format' -r -f -a "table\t''
json\t''
markdown\t''
plain\t''"
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -l token -d 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -l concurrency -d 'Maximum number of concurrent probes and upstream lookups' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -l timeout -d 'Per-target probe and HTTP timeout in seconds' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -l cache-ttl -d 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -l outdated-only -d 'Show only targets that are outdated, floating, or errored'
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -l fail-on-outdated -d 'Exit with code 2 when outdated targets or floating compose tags are found'
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -l fail-on-error -d 'Exit with code 3 when any target probe or upstream lookup errors'
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -l include-prereleases -d 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -l no-cache -d 'Bypass and disable the local upstream metadata disk cache'
complete -c relwatch -n "__fish_relwatch_using_subcommand check" -s h -l help -d 'Print help'
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -s g -l group -d 'Filter targets by group name' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -l node -d 'Filter targets by Proxmox node name' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -s C -l config -d 'Path to explicit configuration file (overrides project-local and user global configs)' -r -F
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -s o -l output -d 'Output format' -r -f -a "table\t''
json\t''
markdown\t''
plain\t''"
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -l token -d 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -l concurrency -d 'Maximum number of concurrent probes and upstream lookups' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -l timeout -d 'Per-target probe and HTTP timeout in seconds' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -l cache-ttl -d 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -l dry-run -d 'Print upgrade commands that would run without executing them'
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -s y -l yes -d 'Skip interactive confirmation prompts before executing upgrade commands'
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -l verify -d 'Re-probe upgraded targets and verify installed version matches upstream'
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -l outdated-only -d 'Show only targets that are outdated, floating, or errored'
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -l fail-on-outdated -d 'Exit with code 2 when outdated targets or floating compose tags are found'
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -l fail-on-error -d 'Exit with code 3 when any target probe or upstream lookup errors'
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -l include-prereleases -d 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -l no-cache -d 'Bypass and disable the local upstream metadata disk cache'
complete -c relwatch -n "__fish_relwatch_using_subcommand upgrade" -s h -l help -d 'Print help'
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -s g -l group -d 'Filter matched targets by group name' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l scan-compose -d 'Additional Docker Compose paths to scan for matching GHCR release notifications' -r -F
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -s C -l config -d 'Path to explicit configuration file (overrides project-local and user global configs)' -r -F
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -s o -l output -d 'Output format' -r -f -a "table\t''
json\t''
markdown\t''
plain\t''"
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l token -d 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l concurrency -d 'Maximum number of concurrent probes and upstream lookups' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l timeout -d 'Per-target probe and HTTP timeout in seconds' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l cache-ttl -d 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -s a -l all -d 'Include already-read notifications instead of only unread notifications'
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l mark-read -d 'Mark matched GitHub notifications as read only when target is up-to-date or ahead'
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l mark-read-all -d 'Mark all matched GitHub notifications as read unconditionally (including outdated or errored)'
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l discover-local -d 'Discover and compare locally installed tools on $PATH or `uv tool list` matching release notifications'
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l upgrade -d 'Execute upgrade commands for outdated matched targets'
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l dry-run -d 'Print upgrade commands that would run without executing them (requires --upgrade)'
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -s y -l yes -d 'Skip interactive confirmation prompts before executing upgrade commands'
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l outdated-only -d 'Show only targets that are outdated, floating, or errored'
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l fail-on-outdated -d 'Exit with code 2 when outdated targets or floating compose tags are found'
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l fail-on-error -d 'Exit with code 3 when any target probe or upstream lookup errors'
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l include-prereleases -d 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -l no-cache -d 'Bypass and disable the local upstream metadata disk cache'
complete -c relwatch -n "__fish_relwatch_using_subcommand notify" -s h -l help -d 'Print help'
complete -c relwatch -n "__fish_relwatch_using_subcommand compose" -s C -l config -d 'Path to explicit configuration file (overrides project-local and user global configs)' -r -F
complete -c relwatch -n "__fish_relwatch_using_subcommand compose" -s o -l output -d 'Output format' -r -f -a "table\t''
json\t''
markdown\t''
plain\t''"
complete -c relwatch -n "__fish_relwatch_using_subcommand compose" -l token -d 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand compose" -l concurrency -d 'Maximum number of concurrent probes and upstream lookups' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand compose" -l timeout -d 'Per-target probe and HTTP timeout in seconds' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand compose" -l cache-ttl -d 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand compose" -l ignore-floating -d 'Do not flag floating tags as outdated/failing'
complete -c relwatch -n "__fish_relwatch_using_subcommand compose" -l outdated-only -d 'Show only targets that are outdated, floating, or errored'
complete -c relwatch -n "__fish_relwatch_using_subcommand compose" -l fail-on-outdated -d 'Exit with code 2 when outdated targets or floating compose tags are found'
complete -c relwatch -n "__fish_relwatch_using_subcommand compose" -l fail-on-error -d 'Exit with code 3 when any target probe or upstream lookup errors'
complete -c relwatch -n "__fish_relwatch_using_subcommand compose" -l include-prereleases -d 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
complete -c relwatch -n "__fish_relwatch_using_subcommand compose" -l no-cache -d 'Bypass and disable the local upstream metadata disk cache'
complete -c relwatch -n "__fish_relwatch_using_subcommand compose" -s h -l help -d 'Print help'
complete -c relwatch -n "__fish_relwatch_using_subcommand list" -s g -l group -d 'Filter targets by group name' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand list" -s C -l config -d 'Path to explicit configuration file (overrides project-local and user global configs)' -r -F
complete -c relwatch -n "__fish_relwatch_using_subcommand list" -s o -l output -d 'Output format' -r -f -a "table\t''
json\t''
markdown\t''
plain\t''"
complete -c relwatch -n "__fish_relwatch_using_subcommand list" -l token -d 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand list" -l concurrency -d 'Maximum number of concurrent probes and upstream lookups' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand list" -l timeout -d 'Per-target probe and HTTP timeout in seconds' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand list" -l cache-ttl -d 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand list" -l outdated-only -d 'Show only targets that are outdated, floating, or errored'
complete -c relwatch -n "__fish_relwatch_using_subcommand list" -l fail-on-outdated -d 'Exit with code 2 when outdated targets or floating compose tags are found'
complete -c relwatch -n "__fish_relwatch_using_subcommand list" -l fail-on-error -d 'Exit with code 3 when any target probe or upstream lookup errors'
complete -c relwatch -n "__fish_relwatch_using_subcommand list" -l include-prereleases -d 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
complete -c relwatch -n "__fish_relwatch_using_subcommand list" -l no-cache -d 'Bypass and disable the local upstream metadata disk cache'
complete -c relwatch -n "__fish_relwatch_using_subcommand list" -s h -l help -d 'Print help'
complete -c relwatch -n "__fish_relwatch_using_subcommand init" -s C -l config -d 'Path to explicit configuration file (overrides project-local and user global configs)' -r -F
complete -c relwatch -n "__fish_relwatch_using_subcommand init" -s o -l output -d 'Output format' -r -f -a "table\t''
json\t''
markdown\t''
plain\t''"
complete -c relwatch -n "__fish_relwatch_using_subcommand init" -l token -d 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand init" -l concurrency -d 'Maximum number of concurrent probes and upstream lookups' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand init" -l timeout -d 'Per-target probe and HTTP timeout in seconds' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand init" -l cache-ttl -d 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand init" -s f -l force -d 'Overwrite an existing .relwatch.toml file'
complete -c relwatch -n "__fish_relwatch_using_subcommand init" -l outdated-only -d 'Show only targets that are outdated, floating, or errored'
complete -c relwatch -n "__fish_relwatch_using_subcommand init" -l fail-on-outdated -d 'Exit with code 2 when outdated targets or floating compose tags are found'
complete -c relwatch -n "__fish_relwatch_using_subcommand init" -l fail-on-error -d 'Exit with code 3 when any target probe or upstream lookup errors'
complete -c relwatch -n "__fish_relwatch_using_subcommand init" -l include-prereleases -d 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
complete -c relwatch -n "__fish_relwatch_using_subcommand init" -l no-cache -d 'Bypass and disable the local upstream metadata disk cache'
complete -c relwatch -n "__fish_relwatch_using_subcommand init" -s h -l help -d 'Print help'
complete -c relwatch -n "__fish_relwatch_using_subcommand doctor" -s C -l config -d 'Path to explicit configuration file (overrides project-local and user global configs)' -r -F
complete -c relwatch -n "__fish_relwatch_using_subcommand doctor" -s o -l output -d 'Output format' -r -f -a "table\t''
json\t''
markdown\t''
plain\t''"
complete -c relwatch -n "__fish_relwatch_using_subcommand doctor" -l token -d 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand doctor" -l concurrency -d 'Maximum number of concurrent probes and upstream lookups' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand doctor" -l timeout -d 'Per-target probe and HTTP timeout in seconds' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand doctor" -l cache-ttl -d 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand doctor" -l outdated-only -d 'Show only targets that are outdated, floating, or errored'
complete -c relwatch -n "__fish_relwatch_using_subcommand doctor" -l fail-on-outdated -d 'Exit with code 2 when outdated targets or floating compose tags are found'
complete -c relwatch -n "__fish_relwatch_using_subcommand doctor" -l fail-on-error -d 'Exit with code 3 when any target probe or upstream lookup errors'
complete -c relwatch -n "__fish_relwatch_using_subcommand doctor" -l include-prereleases -d 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
complete -c relwatch -n "__fish_relwatch_using_subcommand doctor" -l no-cache -d 'Bypass and disable the local upstream metadata disk cache'
complete -c relwatch -n "__fish_relwatch_using_subcommand doctor" -s h -l help -d 'Print help'
complete -c relwatch -n "__fish_relwatch_using_subcommand completions" -s C -l config -d 'Path to explicit configuration file (overrides project-local and user global configs)' -r -F
complete -c relwatch -n "__fish_relwatch_using_subcommand completions" -s o -l output -d 'Output format' -r -f -a "table\t''
json\t''
markdown\t''
plain\t''"
complete -c relwatch -n "__fish_relwatch_using_subcommand completions" -l token -d 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand completions" -l concurrency -d 'Maximum number of concurrent probes and upstream lookups' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand completions" -l timeout -d 'Per-target probe and HTTP timeout in seconds' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand completions" -l cache-ttl -d 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand completions" -l outdated-only -d 'Show only targets that are outdated, floating, or errored'
complete -c relwatch -n "__fish_relwatch_using_subcommand completions" -l fail-on-outdated -d 'Exit with code 2 when outdated targets or floating compose tags are found'
complete -c relwatch -n "__fish_relwatch_using_subcommand completions" -l fail-on-error -d 'Exit with code 3 when any target probe or upstream lookup errors'
complete -c relwatch -n "__fish_relwatch_using_subcommand completions" -l include-prereleases -d 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
complete -c relwatch -n "__fish_relwatch_using_subcommand completions" -l no-cache -d 'Bypass and disable the local upstream metadata disk cache'
complete -c relwatch -n "__fish_relwatch_using_subcommand completions" -s h -l help -d 'Print help'
complete -c relwatch -n "__fish_relwatch_using_subcommand man" -s C -l config -d 'Path to explicit configuration file (overrides project-local and user global configs)' -r -F
complete -c relwatch -n "__fish_relwatch_using_subcommand man" -s o -l output -d 'Output format' -r -f -a "table\t''
json\t''
markdown\t''
plain\t''"
complete -c relwatch -n "__fish_relwatch_using_subcommand man" -l token -d 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand man" -l concurrency -d 'Maximum number of concurrent probes and upstream lookups' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand man" -l timeout -d 'Per-target probe and HTTP timeout in seconds' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand man" -l cache-ttl -d 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand man" -l outdated-only -d 'Show only targets that are outdated, floating, or errored'
complete -c relwatch -n "__fish_relwatch_using_subcommand man" -l fail-on-outdated -d 'Exit with code 2 when outdated targets or floating compose tags are found'
complete -c relwatch -n "__fish_relwatch_using_subcommand man" -l fail-on-error -d 'Exit with code 3 when any target probe or upstream lookup errors'
complete -c relwatch -n "__fish_relwatch_using_subcommand man" -l include-prereleases -d 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
complete -c relwatch -n "__fish_relwatch_using_subcommand man" -l no-cache -d 'Bypass and disable the local upstream metadata disk cache'
complete -c relwatch -n "__fish_relwatch_using_subcommand man" -s h -l help -d 'Print help'
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -l version -d 'Install a specific release version (e.g. 0.2.0)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -s C -l config -d 'Path to explicit configuration file (overrides project-local and user global configs)' -r -F
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -s o -l output -d 'Output format' -r -f -a "table\t''
json\t''
markdown\t''
plain\t''"
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -l token -d 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -l concurrency -d 'Maximum number of concurrent probes and upstream lookups' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -l timeout -d 'Per-target probe and HTTP timeout in seconds' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -l cache-ttl -d 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -l check -d 'Check if an update is available without installing it'
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -s y -l yes -d 'Skip confirmation prompt'
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -l outdated-only -d 'Show only targets that are outdated, floating, or errored'
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -l fail-on-outdated -d 'Exit with code 2 when outdated targets or floating compose tags are found'
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -l fail-on-error -d 'Exit with code 3 when any target probe or upstream lookup errors'
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -l include-prereleases -d 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -l no-cache -d 'Bypass and disable the local upstream metadata disk cache'
complete -c relwatch -n "__fish_relwatch_using_subcommand update" -s h -l help -d 'Print help'
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -l version -d 'Install a specific release version (e.g. 0.2.0)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -s C -l config -d 'Path to explicit configuration file (overrides project-local and user global configs)' -r -F
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -s o -l output -d 'Output format' -r -f -a "table\t''
json\t''
markdown\t''
plain\t''"
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -l token -d 'GitHub API token (fallback: GITHUB_TOKEN, GH_TOKEN env vars, then `gh auth token`)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -l concurrency -d 'Maximum number of concurrent probes and upstream lookups' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -l timeout -d 'Per-target probe and HTTP timeout in seconds' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -l cache-ttl -d 'Upstream metadata disk cache TTL (e.g. 300, 30s, 5m, 1h; 0 disables)' -r
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -l check -d 'Check if an update is available without installing it'
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -s y -l yes -d 'Skip confirmation prompt'
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -l outdated-only -d 'Show only targets that are outdated, floating, or errored'
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -l fail-on-outdated -d 'Exit with code 2 when outdated targets or floating compose tags are found'
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -l fail-on-error -d 'Exit with code 3 when any target probe or upstream lookup errors'
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -l include-prereleases -d 'Include pre-release tags and notifications (e.g. -alpha, -beta, -rc, nightly)'
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -l no-cache -d 'Bypass and disable the local upstream metadata disk cache'
complete -c relwatch -n "__fish_relwatch_using_subcommand self-update" -s h -l help -d 'Print help'
complete -c relwatch -n "__fish_relwatch_using_subcommand help; and not __fish_seen_subcommand_from check upgrade notify compose list init doctor completions man update help" -f -a "check" -d 'Check installed vs upstream versions for configured targets'
complete -c relwatch -n "__fish_relwatch_using_subcommand help; and not __fish_seen_subcommand_from check upgrade notify compose list init doctor completions man update help" -f -a "upgrade" -d 'Check targets and run configured upgrade_cmd for outdated targets'
complete -c relwatch -n "__fish_relwatch_using_subcommand help; and not __fish_seen_subcommand_from check upgrade notify compose list init doctor completions man update help" -f -a "notify" -d 'Fetch GitHub release notifications and compare against installed targets'
complete -c relwatch -n "__fish_relwatch_using_subcommand help; and not __fish_seen_subcommand_from check upgrade notify compose list init doctor completions man update help" -f -a "compose" -d 'Scan Docker Compose files for floating tags and check upstream OCI tags'
complete -c relwatch -n "__fish_relwatch_using_subcommand help; and not __fish_seen_subcommand_from check upgrade notify compose list init doctor completions man update help" -f -a "list" -d 'List configured targets without executing probes or network calls'
complete -c relwatch -n "__fish_relwatch_using_subcommand help; and not __fish_seen_subcommand_from check upgrade notify compose list init doctor completions man update help" -f -a "init" -d 'Write a starter .relwatch.toml in the current directory'
complete -c relwatch -n "__fish_relwatch_using_subcommand help; and not __fish_seen_subcommand_from check upgrade notify compose list init doctor completions man update help" -f -a "doctor" -d 'Check token resolution, config schema, and external probe dependencies'
complete -c relwatch -n "__fish_relwatch_using_subcommand help; and not __fish_seen_subcommand_from check upgrade notify compose list init doctor completions man update help" -f -a "completions" -d 'Generate shell completions to stdout'
complete -c relwatch -n "__fish_relwatch_using_subcommand help; and not __fish_seen_subcommand_from check upgrade notify compose list init doctor completions man update help" -f -a "man" -d 'Generate UNIX roff man page to stdout'
complete -c relwatch -n "__fish_relwatch_using_subcommand help; and not __fish_seen_subcommand_from check upgrade notify compose list init doctor completions man update help" -f -a "update" -d 'Self-update relwatch from GitHub Releases'
complete -c relwatch -n "__fish_relwatch_using_subcommand help; and not __fish_seen_subcommand_from check upgrade notify compose list init doctor completions man update help" -f -a "help" -d 'Print this message or the help of the given subcommand(s)'
